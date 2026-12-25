use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::task::{Context, Poll};
use std::time::Duration;

use iroh::endpoint::transports::{
    CustomEndpoint, CustomSender, CustomTransport, RecvInfo, Transmit,
};
use iroh_base::CustomAddr;
use n0_watcher::Watchable;
use noq_udp::RecvMeta;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio::time;

const MAX_PACKET: usize = 1500;
/// Packets for a slow stream. QUIC sends lost ones again; a long row only adds delay.
const MAX_WAITING: usize = 32;
const MAX_RECEIVED: usize = 256;
/// Streams of others that carry no welcome connection yet.
const MAX_STRANGE: usize = 32;
const MAX_OPEN: usize = 256;
/// Streams that one contact has opened. More than one only while it comes back.
const MAX_OF_ONE: usize = 2;
/// Connections over one stream that are between their first packet and their Hello.
const MAX_GREETINGS: usize = 2;
/// A connection in use sends something every few seconds.
const QUIET: Duration = Duration::from_secs(60);

pub trait ByteStream: AsyncRead + AsyncWrite + Send + Unpin + 'static {}
impl<S: AsyncRead + AsyncWrite + Send + Unpin + 'static> ByteStream for S {}

type Packet = (CustomAddr, Vec<u8>);

/// Carries the packets of iroh over byte streams, for routes that know nothing else. It
/// never opens a stream by itself: without one, packets for an address are dropped.
#[derive(Clone, Debug)]
pub(super) struct Streams(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    /// Tells the addresses of this route from those of another.
    kind: u64,
    open: Mutex<HashMap<CustomAddr, Line>>,
    received: mpsc::Sender<Packet>,
    /// Until iroh takes it.
    inbox: Mutex<Option<mpsc::Receiver<Packet>>>,
    opened: AtomicU64,
    addresses: Watchable<Vec<CustomAddr>>,
}

#[derive(Debug)]
struct Line {
    number: u64,
    packets: mpsc::Sender<Vec<u8>>,
    task: AbortHandle,
    whose: Whose,
    greetings: Vec<AbortHandle>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    /// Opened by this device.
    Ours,
    /// Has carried a connection of somebody who is welcome.
    Of([u8; 32]),
    Strange,
}

impl Line {
    fn is_greeting(&self) -> bool {
        self.greetings
            .iter()
            .any(|greeting| !greeting.is_finished())
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        self.task.abort();
        for greeting in &self.greetings {
            greeting.abort();
        }
    }
}

impl Streams {
    pub(super) fn new(kind: u64) -> Streams {
        let (received, inbox) = mpsc::channel(MAX_RECEIVED);
        Streams(Arc::new(Inner {
            kind,
            open: Mutex::default(),
            received,
            inbox: Mutex::new(Some(inbox)),
            opened: AtomicU64::new(0),
            addresses: Watchable::new(Vec::new()),
        }))
    }

    /// The address of somebody whom this device can reach by itself. Anybody can claim to
    /// be reached at `to`, so nobody shares a stream with another `peer`.
    pub(super) fn address(&self, peer: &[u8; 32], to: &[u8]) -> CustomAddr {
        CustomAddr::from_parts(self.0.kind, &[b"to ", &peer[..], to].concat())
    }

    pub(super) fn is_open(&self, address: &CustomAddr) -> bool {
        self.0.open().contains_key(address)
    }

    pub(super) fn close(&self, address: &CustomAddr) {
        self.0.open().remove(address);
    }

    /// Has to be called inside the runtime. An earlier stream to the address ends.
    pub(super) fn carry(&self, address: CustomAddr, stream: impl ByteStream) {
        self.add(self.0.next(), address, stream, Whose::Ours);
    }

    /// For a stream that somebody else has opened. Who it is shows only in the connection
    /// that iroh makes over it, so it is known by a number. The oldest strange one makes
    /// room, first of those that nobody is greeted on, so nobody can take all places and
    /// keep them.
    pub(super) fn accept(&self, stream: impl ByteStream) {
        {
            let mut open = self.0.open();
            if open.len() >= MAX_OPEN {
                return;
            }
            let strange = |line: &Line| line.whose == Whose::Strange;
            limit(&mut open, MAX_STRANGE - 1, strange);
        }
        let number = self.0.next();
        let name = [&b"from "[..], &number.to_be_bytes()].concat();
        let address = CustomAddr::from_parts(self.0.kind, &name);
        self.add(number, address, stream, Whose::Strange);
    }

    /// The stream carries a connection of `peer`, who is welcome, so no stranger takes its
    /// place.
    pub(super) fn keep(&self, address: &CustomAddr, peer: [u8; 32]) {
        let mut open = self.0.open();
        if let Some(line) = open.get_mut(address)
            && line.whose != Whose::Ours
        {
            line.whose = Whose::Of(peer);
            limit(&mut open, MAX_OF_ONE, |line| line.whose == Whose::Of(peer));
        }
    }

    /// Whether another connection over the stream may be greeted.
    pub(super) fn has_room(&self, address: &CustomAddr) -> bool {
        self.0.open().get_mut(address).is_some_and(|line| {
            line.greetings.retain(|greeting| !greeting.is_finished());
            line.greetings.len() < MAX_GREETINGS
        })
    }

    /// The greeting ends with the stream.
    pub(super) fn add_greeting(&self, address: &CustomAddr, greeting: AbortHandle) {
        match self.0.open().get_mut(address) {
            Some(line) => line.greetings.push(greeting),
            None => greeting.abort(),
        }
    }

    fn add(&self, number: u64, address: CustomAddr, stream: impl ByteStream, whose: Whose) {
        let (packets, waiting) = mpsc::channel(MAX_WAITING);
        let (inner, received) = (Arc::downgrade(&self.0), self.0.received.clone());
        let own = address.clone();
        // Held until the line is entered, so the task cannot end before that.
        let mut open = self.0.open();
        let task = tokio::spawn(async move {
            let _ = exchange(stream, &own, waiting, received).await;
            Inner::ended(&inner, &own, number);
        });
        let line = Line {
            number,
            packets,
            task: task.abort_handle(),
            whose,
            greetings: Vec::new(),
        };
        open.insert(address, line);
    }
}

/// Closes the oldest of those lines until only `most` are left.
fn limit(open: &mut HashMap<CustomAddr, Line>, most: usize, which: impl Fn(&Line) -> bool) {
    while open.values().filter(|line| which(line)).count() > most {
        let all = open.iter().filter(|(_, line)| which(line));
        let first = all.min_by_key(|(_, line)| (line.is_greeting(), line.number));
        if let Some(address) = first.map(|(address, _)| address.clone()) {
            open.remove(&address);
        }
    }
}

impl Inner {
    fn open(&self) -> MutexGuard<'_, HashMap<CustomAddr, Line>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn next(&self) -> u64 {
        self.opened.fetch_add(1, Ordering::Relaxed)
    }

    fn ended(inner: &Weak<Inner>, address: &CustomAddr, number: u64) {
        if let Some(inner) = inner.upgrade() {
            let mut open = inner.open();
            // Another stream may have taken its place.
            if open.get(address).is_some_and(|line| line.number == number) {
                open.remove(address);
            }
        }
    }
}

/// Each packet follows its length. Returns when the stream has ended or breaks the rules.
async fn exchange(
    stream: impl ByteStream,
    from: &CustomAddr,
    mut waiting: mpsc::Receiver<Vec<u8>>,
    received: mpsc::Sender<Packet>,
) -> io::Result<()> {
    let (mut read, mut write) = tokio::io::split(stream);
    let reading = async {
        loop {
            let length = time::timeout(QUIET, read.read_u16()).await??;
            let length = usize::from(length);
            if !(1..=MAX_PACKET).contains(&length) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut packet = vec![0; length];
            time::timeout(QUIET, read.read_exact(&mut packet)).await??;
            let packet = (from.clone(), packet);
            if received.send(packet).await.is_err() {
                return Ok(());
            }
        }
    };
    let writing = async {
        while let Some(packet) = waiting.recv().await {
            let length = (packet.len() as u16).to_be_bytes();
            write.write_all(&[&length[..], &packet].concat()).await?;
            write.flush().await?;
        }
        Ok(())
    };
    tokio::select! {
        ended = reading => ended,
        ended = writing => ended,
    }
}

impl CustomTransport for Streams {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let mut inbox = self.0.inbox.lock().unwrap_or_else(PoisonError::into_inner);
        let inbox = inbox.take().ok_or(io::ErrorKind::AddrInUse)?;
        Ok(Box::new(Bound {
            streams: self.clone(),
            inbox,
        }))
    }
}

#[derive(Debug)]
struct Bound {
    streams: Streams,
    inbox: mpsc::Receiver<Packet>,
}

impl CustomEndpoint for Bound {
    /// None: what is listed here could be told to the peer.
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.streams.0.addresses.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(self.streams.clone())
    }

    fn poll_recv(
        &mut self,
        cx: &mut Context<'_>,
        bufs: &mut [io::IoSliceMut<'_>],
        metas: &mut [RecvMeta],
        infos: &mut [RecvInfo],
    ) -> Poll<io::Result<usize>> {
        let mut count = 0;
        while count < bufs.len() {
            let (from, packet) = match self.inbox.poll_recv(cx) {
                Poll::Ready(Some(packet)) => packet,
                Poll::Ready(None) => return Poll::Ready(Err(io::ErrorKind::BrokenPipe.into())),
                Poll::Pending => break,
            };
            let Some(place) = bufs[count].get_mut(..packet.len()) else {
                continue;
            };
            place.copy_from_slice(&packet);
            metas[count].len = packet.len();
            metas[count].stride = packet.len();
            infos[count] = RecvInfo::new(from, None);
            count += 1;
        }
        if count == 0 && !bufs.is_empty() {
            return Poll::Pending;
        }
        Poll::Ready(Ok(count))
    }
}

impl CustomSender for Streams {
    fn is_valid_send_addr(&self, address: &CustomAddr) -> bool {
        address.id() == self.0.kind
    }

    /// What does not get through counts as lost on the way, as with any other network.
    fn poll_send(
        &self,
        _: &mut Context<'_>,
        to: &CustomAddr,
        _: Option<&CustomAddr>,
        transmit: &Transmit<'_>,
    ) -> Poll<io::Result<()>> {
        if let Some(line) = self.0.open().get(to) {
            let size = transmit.segment_size.unwrap_or(MAX_PACKET).max(1);
            for packet in transmit.contents.chunks(size) {
                let _ = line.packets.try_send(packet.to_vec());
            }
        }
        Poll::Ready(Ok(()))
    }
}

#[cfg(test)]
mod tests;
