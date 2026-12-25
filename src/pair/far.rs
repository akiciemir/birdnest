use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use iroh::EndpointId;
use iroh::endpoint::{Connection, VarInt};
use tokio::time;

use super::handshake::{calling, finish};
use super::line::Line;
use super::{ContactCode, Current, NOT_EXPECTED, PAIR_ALPN, PairEvent, Pairing, Step};
use crate::net::{BAD_FRAME, Caller, FAR_PATIENCE, Far};

const CALL_AGAIN: Duration = Duration::from_secs(5);
/// Both sides call. When both get through at once, the call of the smaller id stays, so
/// it goes first.
const HEAD_START: Duration = Duration::from_secs(3);

impl Pairing {
    /// Where Tor finds somebody whose code was entered.
    pub(crate) fn onion_of(&self, peer: &EndpointId) -> Option<[u8; 32]> {
        let code = self.expected.as_ref()?;
        (code.id == *peer).then_some(code.onion)
    }

    /// Anybody can come over Tor, so whoever is not expected does not even learn the name.
    pub(crate) fn answer_far(&mut self, connection: Connection, caller: &Caller) {
        if self.onion_of(&connection.remote_id()).is_none() {
            return connection.close(NOT_EXPECTED, b"");
        }
        caller.keep(connection.remote_id());
        self.listen(connection, FAR_PATIENCE);
    }

    /// Calls until the other side answers or the user gives up.
    pub(crate) fn call_far(&mut self, code: ContactCode) {
        self.expected = Some(code.clone());
        self.ring(code, Duration::ZERO);
    }

    fn ring(&mut self, code: ContactCode, wait: Duration) {
        let Some(tor) = self.tor.clone().filter(|_| code.id != self.own) else {
            self.cancel();
            return self.tell(PairEvent::Failed);
        };
        let wait = match self.own < code.id {
            true => wait,
            false => wait + HEAD_START,
        };
        let (own, shared, first) = (self.own, self.shared.clone(), self.start());
        let reached = Arc::new(AtomicBool::new(false));
        self.begin(code.id, Some(reached.clone()), |confirmed| async move {
            time::sleep(wait).await;
            let (line, name) = loop {
                if let Ok(answered) = reach(&tor, &code, &first).await {
                    break answered;
                }
                time::sleep(CALL_AGAIN).await;
            };
            reached.store(true, Ordering::Relaxed);
            let connection = line.connection.clone();
            let agreed = calling(line, name, own, &shared, confirmed).await;
            finish(agreed, &connection, FAR_PATIENCE).await
        });
    }

    /// Before a number was shown the user has done nothing wrong, so a far call goes on.
    pub(super) fn failed(&mut self, current: &Current) {
        let expected = self.expected.take_if(|code| code.id == current.peer);
        match expected {
            Some(code) if !current.shown.load(Ordering::Relaxed) => {
                self.expected = Some(code.clone());
                self.ring(code, CALL_AGAIN);
            }
            _ => self.tell(PairEvent::Failed),
        }
    }
}

/// Returns when the other side has answered with its name.
async fn reach(tor: &Far, code: &ContactCode, first: &Step) -> Result<(Line, String), VarInt> {
    let connection = tor.connect(code.id, &code.onion.to_vec(), PAIR_ALPN).await;
    let connection = connection.map_err(|_| BAD_FRAME)?;
    let mut line = Line::open(connection, first, FAR_PATIENCE).await?;
    let name = line.hear_name().await?;
    Ok((line, name))
}
