use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use iroh::endpoint::{Connection, Incoming, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use tokio::sync::Notify;
use tokio::{task, time};

use super::frames::{MAX_FRAME, Outgoing, next_frame};
use super::network::Opened;
use super::{
    ALPN, Address, BAD_FRAME, Caller, FAILED, FAR_PATIENCE, Far, NetEvent, PATIENCE, Shared,
    UNKNOWN_CONTACT, WRONG_VERSION,
};
use crate::chat::Frame;
use crate::pair::PAIR_ALPN;
use crate::store::Mode;

const VERSION: u8 = 1;
/// More ways than there are, and more than any address needs.
const MAX_WAYS: usize = 8;
const MAX_ADDRESS: usize = 64;

/// A connection after its Hello.
pub(super) struct Link {
    pub(super) connection: Connection,
    send: SendStream,
    recv: RecvStream,
    /// What has arrived but was not decoded yet.
    inbox: Vec<u8>,
    /// Dialed by the smaller id. When both sides dial at once, both keep this one.
    pub(super) preferred: bool,
    /// Its coming and going is not told.
    pub(super) quiet: bool,
}

pub(super) async fn dial(
    endpoint: Endpoint,
    peer: EndpointId,
    shared: Arc<Shared>,
) -> Option<Opened> {
    let connecting = endpoint.connect(peer, ALPN);
    let connection = time::timeout(PATIENCE, connecting).await.ok()?.ok()?;
    let link = introduce(connection, endpoint.id(), true, PATIENCE, &shared).await?;
    Some(Opened::Talk(link))
}

pub(super) async fn dial_far(
    far: Far,
    peer: EndpointId,
    to: Address,
    shared: Arc<Shared>,
) -> Option<Opened> {
    let connection = far.connect(peer, &to, ALPN).await.ok()?;
    let own = far.endpoint.id();
    let link = introduce(connection, own, true, FAR_PATIENCE, &shared).await?;
    Some(Opened::Talk(link))
}

/// `caller` is `None` on the local network.
pub(super) async fn greet(
    incoming: Incoming,
    caller: Option<Caller>,
    own: EndpointId,
    shared: Arc<Shared>,
) -> Option<Opened> {
    let patience = caller.as_ref().map_or(PATIENCE, |_| FAR_PATIENCE);
    let connection = time::timeout(patience, incoming).await.ok()?.ok()?;
    if connection.alpn() == PAIR_ALPN {
        return Some(Opened::Pair(connection, caller));
    }
    let link = introduce(connection, own, false, patience, &shared).await?;
    if let Some(caller) = caller {
        caller.keep(link.connection.remote_id());
    }
    Some(Opened::Talk(link))
}

async fn introduce(
    connection: Connection,
    own: EndpointId,
    dialed: bool,
    patience: Duration,
    shared: &Shared,
) -> Option<Link> {
    let hellos = time::timeout(patience, exchange_hellos(&connection, dialed, shared)).await;
    match hellos.unwrap_or(Err(BAD_FRAME)) {
        Ok((send, recv, inbox, quiet)) => Some(Link {
            quiet,
            preferred: dialed == (own < connection.remote_id()),
            connection,
            send,
            recv,
            inbox,
        }),
        Err(code) => {
            shared.close(&connection, code);
            None
        }
    }
}

/// The dialer speaks first. Its Hello is answered only if we know it, so whoever has read
/// the answer has been accepted.
async fn exchange_hellos(
    connection: &Connection,
    dialed: bool,
    shared: &Shared,
) -> Result<(SendStream, RecvStream, Vec<u8>, bool), VarInt> {
    let hidden = shared.account()?.profile().mode == Mode::Secret;
    let mut hello = Outgoing::default();
    hello.put(&Frame::Hello {
        version: VERSION,
        hidden,
        reach: shared.reach.clone(),
    })?;
    let hello = hello.bytes.make_contiguous();
    let mut inbox = Vec::new();
    if dialed {
        let (mut send, mut recv) = connection.open_bi().await.map_err(|_| BAD_FRAME)?;
        send.write_all(hello).await.map_err(|_| BAD_FRAME)?;
        let theirs = read_hello(&mut recv, &mut inbox).await?;
        let quiet = note(shared, &connection.remote_id(), theirs)?;
        return Ok((send, recv, inbox, quiet || hidden));
    }
    if !shared.peers()?.contains(&connection.remote_id()) {
        return Err(UNKNOWN_CONTACT);
    }
    let (mut send, mut recv) = connection.accept_bi().await.map_err(|_| BAD_FRAME)?;
    let theirs = read_hello(&mut recv, &mut inbox).await?;
    let quiet = note(shared, &connection.remote_id(), theirs)?;
    send.write_all(hello).await.map_err(|_| BAD_FRAME)?;
    Ok((send, recv, inbox, quiet || hidden))
}

/// Whether the peer is hidden, and where else it is reached.
type Theirs = (bool, Vec<(u8, Address)>);

/// Stores what the peer says about itself. Returns whether it is hidden.
fn note(shared: &Shared, peer: &EndpointId, theirs: Theirs) -> Result<bool, VarInt> {
    let (hidden, reach) = theirs;
    let mut account = shared.account()?;
    account.set_hidden(peer, hidden).map_err(|_| FAILED)?;
    account.set_reach(peer, &reach).map_err(|_| FAILED)?;
    Ok(hidden)
}

async fn read_hello(recv: &mut RecvStream, inbox: &mut Vec<u8>) -> Result<Theirs, VarInt> {
    match next_frame(recv, inbox, MAX_FRAME).await? {
        Frame::Hello {
            version: VERSION,
            hidden,
            reach,
        } => {
            let fits = reach
                .iter()
                .all(|(_, address)| address.len() <= MAX_ADDRESS);
            if reach.len() > MAX_WAYS || !fits {
                return Err(BAD_FRAME);
            }
            Ok((hidden, reach))
        }
        Frame::Hello { .. } => Err(WRONG_VERSION),
        _ => Err(BAD_FRAME),
    }
}

/// Reads, answers and writes in one task, so stopping it stops all of that at once.
pub(super) async fn talk(
    mut link: Link,
    shared: Arc<Shared>,
    flush: Arc<Notify>,
) -> Option<Opened> {
    let Err(code) = converse(&mut link, &shared, &flush).await;
    shared.close(&link.connection, code);
    None
}

/// Returns the code to close with. It has no effect on a connection that is already lost.
async fn converse(link: &mut Link, shared: &Shared, flush: &Notify) -> Result<Infallible, VarInt> {
    let peer = link.connection.remote_id();
    let mut out = Outgoing {
        stale: true,
        ..Outgoing::default()
    };
    loop {
        if out.stale && out.bytes.is_empty() {
            out.put_pending(&*shared.account()?, &peer)?;
        }
        tokio::select! {
            frame = next_frame(&mut link.recv, &mut link.inbox, MAX_FRAME) => {
                handle(frame?, &peer, shared, &mut out)?;
                // A long row of frames must not hold up the other tasks.
                task::yield_now().await;
            }
            sent = link.send.write(out.bytes.as_slices().0), if !out.bytes.is_empty() => {
                out.sent(sent.map_err(|_| BAD_FRAME)?);
            }
            () = flush.notified() => out.stale = true,
        }
    }
}

fn handle(
    frame: Frame,
    peer: &EndpointId,
    shared: &Shared,
    out: &mut Outgoing,
) -> Result<(), VarInt> {
    if let Frame::Hello { .. } = frame {
        return Ok(());
    }
    let chat_deleted = matches!(frame, Frame::DeleteChat { .. });
    // An acknowledgement never adds anything to send.
    out.stale |= !matches!(frame, Frame::Ack { .. });
    let still_known = {
        let mut account = shared.account()?;
        if let Some(ack) = account.receive(peer, frame).map_err(|_| FAILED)? {
            out.answer(&ack)?;
        }
        if chat_deleted {
            // Until this acknowledgement the peer held back its own, so all has to come again.
            out.written.clear();
        }
        account.peers().map_err(|_| FAILED)?.contains(peer)
    };
    shared.tell(NetEvent::Changed(*peer));
    // The acknowledgement we just got may have ended a removed contact.
    if still_known {
        Ok(())
    } else {
        Err(UNKNOWN_CONTACT)
    }
}

#[cfg(test)]
mod tests;
