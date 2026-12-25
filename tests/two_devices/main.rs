#[path = "../common/cloud.rs"]
mod cloud;
mod connections;
mod delivery;
mod far;
mod pairing;
mod tor;

use std::cell::RefCell;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::{
    Connection, ConnectionError, PortmapperConfig, RecvStream, SendStream, VarInt, presets,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tempfile::{TempDir, tempdir};
use tokio::runtime::{Builder, Runtime};
use tokio::time::timeout;
use vodozemac::olm::{Account as OlmAccount, OlmMessage, Session, SessionConfig};

use birdnest::chat::{Frame, MessageId, State};
use birdnest::keys::{KdfParams, Key};
use birdnest::net::{ALPN, Net, NetEvent, NetOptions};
use birdnest::pair::{Nearby, PAIR_ALPN, PairEvent};
use birdnest::store::{Account, Mode, Profile};

const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

const RETRY: Duration = Duration::from_millis(200);
const PATIENCE: Duration = Duration::from_secs(120);
const HELLO: Frame = Frame::Hello {
    version: 1,
    hidden: false,
    reach: Vec::new(),
};
/// So many of the longest messages, 1.3 MB, are more than the flow control lets through
/// while nobody reads.
const LARGE_BATCH: usize = 21;

struct Device {
    net: Option<Net>,
    account: Arc<Mutex<Account>>,
    id: EndpointId,
    /// Where this device finds the others.
    known: MemoryLookup,
    events: Receiver<NetEvent>,
    seen: RefCell<Vec<NetEvent>>,
    wakes: Arc<AtomicUsize>,
    dir: TempDir,
}

impl Device {
    fn new() -> Device {
        Device::with_secret(&SecretKey::generate())
    }

    fn with_secret(secret: &SecretKey) -> Device {
        Device::with_profile(secret, "Deniz", Mode::Normal)
    }

    fn named(name: &str) -> Device {
        Device::with_profile(&SecretKey::generate(), name, Mode::Normal)
    }

    fn with_profile(secret: &SecretKey, name: &str, mode: Mode) -> Device {
        let dir = tempdir().unwrap();
        let profile = Profile {
            name: name.into(),
            mode,
        };
        let key = Key::new([1; 32]);
        let account = Account::create(dir.path(), 0, &key, secret, profile, FAST).unwrap();
        Device {
            net: None,
            account: Arc::new(Mutex::new(account)),
            id: secret.public(),
            known: MemoryLookup::new(),
            events: channel().1,
            seen: RefCell::default(),
            wakes: Arc::default(),
            dir,
        }
    }

    fn add(&self, id: EndpointId, session: Session) {
        let mode = self.account().profile().mode;
        let password = mode.has_chat_passwords().then_some("chat password one");
        self.account()
            .put_contact(id, "Ali", session, password)
            .unwrap();
    }

    fn start(&mut self) {
        self.start_with(NetOptions {
            mdns: false,
            known: Some(self.known.clone()),
            retry: RETRY,
            ..NetOptions::default()
        });
    }

    fn start_with(&mut self, options: NetOptions) {
        let (sender, events) = channel();
        self.events = events;
        let wakes = self.wakes.clone();
        let wake = move || {
            wakes.fetch_add(1, Ordering::SeqCst);
        };
        self.net = Some(Net::start(self.account.clone(), options, sender, wake).unwrap());
    }

    fn stop(&mut self) {
        self.net.take().unwrap().stop();
    }

    fn net(&self) -> &Net {
        self.net.as_ref().unwrap()
    }

    fn addr(&self) -> EndpointAddr {
        self.net().addr().unwrap()
    }

    fn finds(&self, other: &Device) {
        self.known.set_endpoint_info(other.addr());
    }

    fn account(&self) -> MutexGuard<'_, Account> {
        self.account.lock().unwrap()
    }

    fn send(&self, to: EndpointId, text: &str) -> MessageId {
        let id = self.account().send(&to, text).unwrap();
        self.flush(to);
        id
    }

    fn flush(&self, to: EndpointId) {
        if let Some(net) = &self.net {
            net.flush(to);
        }
    }

    fn messages(&self, with: &Device) -> Vec<(String, State)> {
        messages(&self.account(), with.id)
    }

    /// Looks again after every event, and now and then without one.
    fn wait(&self, what: &str, done: impl Fn(&Account) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(&self.account()) {
            assert!(Instant::now() < end, "timed out: {what}");
            let event = self.events.recv_timeout(Duration::from_millis(20));
            self.seen.borrow_mut().extend(event);
        }
    }

    fn wait_for_messages(&self, with: &Device, expected: &[(&str, State)]) {
        self.wait("messages", |account| {
            let messages = messages(account, with.id);
            messages
                .iter()
                .map(|(t, s)| (t.as_str(), *s))
                .eq(expected.iter().copied())
        });
    }

    fn wait_for(&self, event: NetEvent) {
        let end = Instant::now() + PATIENCE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let next = self.events.recv_timeout(left).expect("timed out");
            self.seen.borrow_mut().push(next.clone());
            if next == event {
                return;
            }
        }
    }

    fn pair_event(&self, wanted: impl Fn(&PairEvent) -> bool) -> PairEvent {
        let end = Instant::now() + PATIENCE;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            match self.events.recv_timeout(left).expect("timed out") {
                NetEvent::Pair(event) if wanted(&event) => return event,
                _ => {}
            }
        }
    }

    /// The next one that is not about the list of devices nearby.
    fn progress(&self) -> PairEvent {
        self.pair_event(|event| !matches!(event, PairEvent::Nearby(_)))
    }

    fn number(&self, with: &Device) -> [u16; 3] {
        match self.progress() {
            PairEvent::Number { with: peer, number } if peer.id == with.id => number,
            other => panic!("no number: {other:?}"),
        }
    }

    fn sees(&self, id: EndpointId, name: &str) {
        let name = name.into();
        let peer = Nearby { id, name };
        self.pair_event(|event| matches!(event, PairEvent::Nearby(all) if all.contains(&peer)));
    }

    fn contacts(&self) -> Vec<(EndpointId, String)> {
        let contacts = self.account().contacts().unwrap();
        contacts.into_iter().map(|c| (c.id, c.name)).collect()
    }

    /// All events so far. Complete once the device has been stopped.
    fn seen(&self) -> Vec<NetEvent> {
        self.seen.borrow_mut().extend(self.events.try_iter());
        self.seen.borrow().clone()
    }
}

fn messages(account: &Account, with: EndpointId) -> Vec<(String, State)> {
    let messages = account.messages(&with).unwrap().into_iter();
    messages.map(|m| (m.text, m.state)).collect()
}

fn sessions() -> (Session, Session) {
    let (a, mut b) = (OlmAccount::new(), OlmAccount::new());
    b.generate_one_time_keys(1);
    let one_time = *b.one_time_keys().values().next().unwrap();
    let config = SessionConfig::version_1();
    let mut outbound = a
        .create_outbound_session(config, b.curve25519_key(), one_time)
        .unwrap();
    let OlmMessage::PreKey(first) = outbound.encrypt("").unwrap() else {
        panic!("a new session starts with a pre-key message");
    };
    let inbound = b
        .create_inbound_session(config, a.curve25519_key(), &first)
        .unwrap();
    (outbound, inbound.session)
}

fn paired() -> (Device, Device) {
    let (a, b) = (Device::new(), Device::new());
    let (outbound, inbound) = sessions();
    a.add(b.id, outbound);
    b.add(a.id, inbound);
    (a, b)
}

/// Both running and connected, dialed by the first.
fn connected() -> (Device, Device) {
    let (mut a, mut b) = paired();
    a.start();
    b.start();
    a.finds(&b);
    a.wait_for(NetEvent::Online(b.id));
    b.wait_for(NetEvent::Online(a.id));
    (a, b)
}

fn runtime() -> Runtime {
    Builder::new_current_thread().enable_all().build().unwrap()
}

/// Runs the other side of a connection by hand.
fn by_hand<T>(work: impl Future<Output = T>) -> T {
    let limited = async { timeout(PATIENCE, work).await };
    runtime().block_on(limited).expect("timed out")
}

async fn endpoint(secret: &SecretKey) -> Endpoint {
    Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .secret_key(secret.clone())
        .alpns(vec![ALPN.to_vec(), PAIR_ALPN.to_vec()])
        .clear_ip_transports()
        .bind_addr("127.0.0.1:0")
        .unwrap()
        .bind()
        .await
        .unwrap()
}

/// Opens the stream with these bytes.
async fn dial(
    from: &Endpoint,
    to: &EndpointAddr,
    first: &[u8],
) -> (Connection, SendStream, RecvStream) {
    let connection = from.connect(to.clone(), ALPN).await.unwrap();
    let (mut send, recv) = connection.open_bi().await.unwrap();
    send.write_all(first).await.unwrap();
    (connection, send, recv)
}

/// Takes a dial and reads its Hello. The answer is up to the caller.
async fn accept(at: &Endpoint) -> (Connection, SendStream, RecvStream) {
    let connection = at.accept().await.unwrap().await.unwrap();
    let (send, mut recv) = connection.accept_bi().await.unwrap();
    assert_eq!(read(&mut recv).await, HELLO);
    (connection, send, recv)
}

fn encoded<T: Serialize>(frames: &[T]) -> Vec<u8> {
    let mut bytes = Vec::new();
    for frame in frames {
        let body = postcard::to_allocvec(frame).unwrap();
        bytes.extend((body.len() as u32).to_le_bytes());
        bytes.extend(body);
    }
    bytes
}

async fn read(recv: &mut RecvStream) -> Frame {
    read_as(recv).await
}

async fn read_as<T: DeserializeOwned>(recv: &mut RecvStream) -> T {
    let mut length = [0; 4];
    recv.read_exact(&mut length).await.unwrap();
    let mut body = vec![0; u32::from_le_bytes(length) as usize];
    recv.read_exact(&mut body).await.unwrap();
    postcard::from_bytes(&body).unwrap()
}

async fn message_id(recv: &mut RecvStream) -> MessageId {
    match read(recv).await {
        Frame::Message { id, .. } => id,
        other => panic!("not a message: {other:?}"),
    }
}

async fn close_code(connection: &Connection) -> VarInt {
    match connection.closed().await {
        ConnectionError::ApplicationClosed(reason) => reason.error_code,
        other => panic!("closed differently: {other}"),
    }
}
