mod code;
mod far;
mod handshake;
mod line;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, HashSet};
use std::future::pending;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use handshake::{Call, answer, called, calling, finish};
use iroh::endpoint::{Connection, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use line::{Line, soon};
use serde::{Deserialize, Serialize};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinSet};
use vodozemac::olm::{Account as OlmAccount, Session};
use zeroize::Zeroizing;

use crate::net::{DUPLICATE, Far, NetEvent, PATIENCE, Shared};

pub use code::{ContactCode, NotACode};
pub use handshake::commitment;

/// Offered only while the "add contact" screen is open.
pub const PAIR_ALPN: &[u8] = b"birdnest-pair/1";
/// How often the devices nearby are asked for their names.
pub(crate) const LOOK_AGAIN: Duration = Duration::from_secs(2);
pub(crate) const MAX_NAME: usize = 40;
/// Connections being asked for a name, and connections asking for ours.
const MAX_LOOKS: usize = 32;
/// Somebody else is being added right now.
pub const BUSY: VarInt = VarInt::from_u32(7);
/// The user has not entered the code of whoever calls over Tor.
pub const NOT_EXPECTED: VarInt = VarInt::from_u32(8);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Nearby {
    pub id: EndpointId,
    /// Chosen by the other device. Only the number proves who it is.
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PairEvent {
    /// Everybody whose "add contact" screen is open, by name.
    Nearby(Vec<Nearby>),
    /// Both screens show the same number unless somebody is in between.
    Number {
        with: Nearby,
        number: [u16; 3],
    },
    Done(EndpointId),
    Failed,
}

/// What two devices send each other to become contacts. The caller speaks first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    /// Asks only for the name.
    Look,
    Start {
        name: String,
    },
    /// Answers `Look` and `Start`.
    Name(String),
    /// Fixes the key of the called side before it has seen the one of the caller.
    Commit([u8; 32]),
    Key([u8; 32]),
    /// The user of the calling side has compared the numbers.
    Confirm,
    /// The user of the called side has too. The Olm keys to start a session with.
    OlmKeys {
        identity: [u8; 32],
        one_time: [u8; 32],
    },
    /// The first Olm message of the caller.
    Opening {
        identity: [u8; 32],
        body: Vec<u8>,
    },
    /// The first Olm message of the called side. By then it has stored the contact.
    Reply(Vec<u8>),
}

/// Removes what could garble a line of text. `None` if nothing is left.
pub(crate) fn clean(name: &str) -> Option<String> {
    let turns_text = |c| matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let visible = name
        .chars()
        .filter(|c| !c.is_control() && !turns_text(*c))
        .take(MAX_NAME)
        .collect::<String>();
    let name = visible.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

/// Both users have confirmed and the session works. Nothing is stored yet.
pub(crate) struct Agreed {
    pub(crate) with: Nearby,
    pub(crate) session: Session,
    pub(crate) chat_password: Option<Zeroizing<String>>,
    pub(crate) connection: Connection,
    /// Only on the called side.
    pub(crate) answer: Option<Answer>,
}

pub(crate) struct Answer {
    /// Without the one-time key that the session has used up.
    pub(crate) olm: OlmAccount,
    pub(crate) send: SendStream,
    pub(crate) reply: Vec<u8>,
}

enum Outcome {
    Looked(EndpointId, Option<String>),
    Called(Option<Call>),
    Ended(Option<Box<Agreed>>),
}

struct Confirmation {
    /// Set when the number goes to the screen.
    shown: Arc<AtomicBool>,
    answer: oneshot::Receiver<Option<Zeroizing<String>>>,
}

struct Current {
    peer: EndpointId,
    /// For a call of ours: whether the peer has answered it.
    calling: Option<Arc<AtomicBool>>,
    shown: Arc<AtomicBool>,
    confirm: Option<oneshot::Sender<Option<Zeroizing<String>>>>,
    task: AbortHandle,
}

/// Exists while the "add contact" screen is open. Dropping it ends everything it does.
pub(crate) struct Pairing {
    own: EndpointId,
    lan: Option<Endpoint>,
    tor: Option<Far>,
    /// Whose code the user has entered. Nobody else can call over Tor.
    expected: Option<ContactCode>,
    shared: Arc<Shared>,
    own_name: String,
    nearby: BTreeMap<EndpointId, String>,
    looking: HashSet<EndpointId>,
    answering: usize,
    current: Option<Current>,
    tasks: JoinSet<Outcome>,
}

impl Pairing {
    pub(crate) fn new(
        own: EndpointId,
        lan: Option<Endpoint>,
        tor: Option<Far>,
        shared: Arc<Shared>,
    ) -> Option<Pairing> {
        let own_name = clean(&shared.account().ok()?.profile().name)?;
        Some(Pairing {
            own,
            lan,
            tor,
            expected: None,
            shared,
            own_name,
            nearby: BTreeMap::new(),
            looking: HashSet::new(),
            answering: 0,
            current: None,
            tasks: JoinSet::new(),
        })
    }

    /// Asks everybody on the local network for their name who is not being asked already.
    pub(crate) fn look(&mut self, candidates: impl IntoIterator<Item = EndpointId>) {
        let Some(lan) = self.lan.clone() else {
            return;
        };
        for peer in candidates {
            if self.looking.len() >= MAX_LOOKS {
                break;
            }
            if peer == self.own || !self.looking.insert(peer) {
                continue;
            }
            let endpoint = lan.clone();
            self.tasks.spawn(async move {
                let name = soon(PATIENCE, async {
                    let mut line = Line::call(&endpoint, peer, &Step::Look).await?;
                    line.hear_name().await
                });
                Outcome::Looked(peer, name.await.ok())
            });
        }
    }

    /// Somebody on the local network has connected to look or to call.
    pub(crate) fn answer(&mut self, connection: Connection) {
        self.listen(connection, PATIENCE);
    }

    fn listen(&mut self, connection: Connection, patience: Duration) {
        if self.answering >= MAX_LOOKS {
            return connection.close(BUSY, b"");
        }
        self.answering += 1;
        let answer = answer(connection, self.own_name.clone(), patience);
        self.tasks.spawn(async { Outcome::Called(answer.await) });
    }

    /// The choice of the user replaces a call from somebody else.
    pub(crate) fn call(&mut self, peer: EndpointId) {
        if self.current.as_ref().is_some_and(|c| c.peer == peer) || peer == self.own {
            return;
        }
        let Some(endpoint) = self.lan.clone() else {
            return;
        };
        let (own, shared, first) = (self.own, self.shared.clone(), self.start());
        self.expected = None;
        let reached = Arc::new(AtomicBool::new(true));
        self.begin(peer, Some(reached), |confirmed| async move {
            let call = Line::call(&endpoint, peer, &first);
            let mut line = soon(PATIENCE, call).await.ok()?;
            let connection = line.connection.clone();
            let agreed = match line.hear_name().await {
                Ok(name) => calling(line, name, own, &shared, confirmed).await,
                Err(code) => Err(code),
            };
            finish(agreed, &connection, PATIENCE).await
        });
    }

    fn start(&self) -> Step {
        Step::Start {
            name: self.own_name.clone(),
        }
    }

    fn take_call(&mut self, call: Call) {
        let (own, peer) = (self.own, call.line.connection.remote_id());
        let was_reached = |current: &Current| {
            let reached = current.calling.as_ref();
            reached.is_some_and(|reached| reached.load(Ordering::Relaxed))
        };
        // When both users select each other at once, both sides keep the call of the
        // smaller id. Whoever calls again has lost the call before.
        let refusal = match &self.current {
            None => None,
            Some(current) if current.peer != peer => Some(BUSY),
            Some(current) if was_reached(current) && own < peer => Some(DUPLICATE),
            Some(_) => None,
        };
        if let Some(code) = refusal {
            return call.line.connection.close(code, b"");
        }
        let shared = self.shared.clone();
        self.begin(peer, None, |confirmed| async move {
            let connection = call.line.connection.clone();
            let patience = call.line.patience;
            let agreed = called(call, own, &shared, confirmed).await;
            finish(agreed, &connection, patience).await
        });
    }

    fn begin<F>(
        &mut self,
        peer: EndpointId,
        calling: Option<Arc<AtomicBool>>,
        work: impl FnOnce(Confirmation) -> F,
    ) where
        F: Future<Output = Option<Agreed>> + Send + 'static,
    {
        self.stop_current();
        let (confirm, answer) = oneshot::channel();
        let shown = Arc::new(AtomicBool::new(false));
        let work = work(Confirmation {
            shown: shown.clone(),
            answer,
        });
        self.current = Some(Current {
            peer,
            calling,
            shown,
            confirm: Some(confirm),
            task: self
                .tasks
                .spawn(async { Outcome::Ended(work.await.map(Box::new)) }),
        });
    }

    /// Only for the peer whose number the user has compared: by now it may be another one.
    pub(crate) fn confirm(&mut self, peer: EndpointId, password: Option<Zeroizing<String>>) {
        if let Some(current) = self.current.as_mut().filter(|c| c.peer == peer)
            && let Some(confirm) = current.confirm.take()
        {
            let _ = confirm.send(password);
        }
    }

    pub(crate) fn cancel(&mut self) {
        self.expected = None;
        self.stop_current();
    }

    fn stop_current(&mut self) {
        if let Some(current) = self.current.take() {
            current.task.abort();
        }
    }

    /// Returns when a contact can be stored. Can be cancelled.
    pub(crate) async fn next(&mut self) -> Agreed {
        loop {
            let Some(done) = self.tasks.join_next_with_id().await else {
                return pending().await;
            };
            let (task, outcome) = match done {
                Ok(done) => done,
                Err(stopped) => (stopped.id(), Outcome::Ended(None)),
            };
            match outcome {
                Outcome::Looked(peer, name) => self.looked(peer, name),
                Outcome::Called(call) => {
                    self.answering -= 1;
                    if let Some(call) = call {
                        self.take_call(call);
                    }
                }
                // Anything else was cancelled or replaced.
                Outcome::Ended(agreed) => {
                    if let Some(current) = self.current.take_if(|c| c.task.id() == task) {
                        match agreed {
                            Some(agreed) => return *agreed,
                            None => self.failed(&current),
                        }
                    }
                }
            }
        }
    }

    fn looked(&mut self, peer: EndpointId, name: Option<String>) {
        self.looking.remove(&peer);
        let before = match &name {
            Some(name) => self.nearby.insert(peer, name.clone()),
            None => self.nearby.remove(&peer),
        };
        if before != name {
            let nearby = self.nearby.iter().map(|(&id, name)| Nearby {
                id,
                name: name.clone(),
            });
            let mut nearby: Vec<_> = nearby.collect();
            nearby.sort_by(|a, b| a.name.cmp(&b.name));
            self.tell(PairEvent::Nearby(nearby));
        }
    }

    fn tell(&self, event: PairEvent) {
        self.shared.tell(NetEvent::Pair(event));
    }
}
