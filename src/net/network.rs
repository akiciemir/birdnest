use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use iroh::EndpointId;
use iroh::endpoint::{Connection, Incoming};
use iroh_mdns_address_lookup::DiscoveryEvent;
use n0_future::StreamExt;
use n0_future::boxed::BoxStream;
use tokio::sync::{Notify, Semaphore, mpsc};
use tokio::task::{self, AbortHandle, JoinSet};
use tokio::time::{self, MissedTickBehavior};

use super::link::{Link, dial, dial_far, greet, talk};
use super::route::{Caller, Routes};
use super::{
    ALPN, Command, DONE, DUPLICATE, FAILED, FAR_PATIENCE, NetEvent, Shared, Way, WayState,
};
use crate::pair::{Agreed, LOOK_AGAIN, PAIR_ALPN, PairEvent, Pairing};

/// Connections from the local network that may be between their first packet and their
/// Hello. On the other ways each stream has a limit of its own.
pub(super) const MAX_GREETINGS: usize = 32;
/// For telling the peers that we are leaving.
const GOODBYE: Duration = Duration::from_secs(1);
/// Devices remembered for the "add contact" screen.
const MAX_FOUND: usize = 256;
/// Dialing costs more there, for others too.
const FAR_LESS_OFTEN: u32 = 6;

/// The connection in use with a peer.
pub(super) struct Live {
    connection: Connection,
    preferred: bool,
    /// Its coming and going is not told.
    quiet: bool,
    flush: Arc<Notify>,
    task: AbortHandle,
    /// Starts once `task` has stopped.
    next: Option<Link>,
}

/// An incoming connection, or a dialed one, that got through its opening.
pub(super) enum Opened {
    Talk(Link),
    /// With its stream, if it did not come on the local network.
    Pair(Connection, Option<Caller>),
}

pub(super) struct Network {
    pub(super) own: EndpointId,
    pub(super) routes: Routes,
    pub(super) shared: Arc<Shared>,
    /// Each way by itself, `None` being the local network.
    pub(super) dialing: HashMap<(EndpointId, Option<Way>), task::Id>,
    pub(super) greetings: Arc<Semaphore>,
    pub(super) live: HashMap<EndpointId, Live>,
    /// Dialing and greeting may return a connection, the others return nothing.
    pub(super) tasks: JoinSet<Option<Opened>>,
    pub(super) discoveries: BoxStream<DiscoveryEvent>,
    /// Devices that run BirdNest, newest last. Nothing is taken out when mDNS loses one:
    /// it does not report the return of a device that is being looked up.
    pub(super) found: VecDeque<EndpointId>,
    /// While the "add contact" screen is open.
    pub(super) pairing: Option<Pairing>,
}

impl Network {
    pub(super) async fn run(
        mut self,
        mut commands: mpsc::UnboundedReceiver<Command>,
        retry: Duration,
    ) {
        let mut tick = time::interval(retry);
        tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut look = time::interval(retry.min(LOOK_AGAIN));
        look.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut far_tick = time::interval(retry * FAR_LESS_OFTEN);
        far_tick.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let ready = Arc::new(Notify::new());
        // Not among the tasks: they carry our goodbye.
        let mut hosts = JoinSet::new();
        for far in self.routes.far.clone() {
            let (shared, ready) = (self.shared.clone(), ready.clone());
            hosts.spawn(far.host(move |way, state| {
                if state == WayState::Ready {
                    ready.notify_one();
                }
                shared.tell(NetEvent::Way(way, state));
            }));
        }
        // Whoever panicked with the account may have left it half changed.
        while !self.shared.account.is_poisoned() {
            tokio::select! {
                biased;
                command = commands.recv() => match command {
                    Some(Command::Flush(to)) => match self.live.get(&to) {
                        Some(live) => live.flush.notify_one(),
                        None => self.dial_far(to),
                    },
                    Some(Command::Pairing(on)) => self.set_pairing(on),
                    Some(command) if !matches!(command, Command::Stop) => self.pair(command),
                    _ => break,
                },
                // Before the rest, so that a flood of strangers cannot hold it back.
                _ = tick.tick() => self.dial_missing(Network::dial),
                _ = far_tick.tick() => self.dial_missing(Network::dial_far),
                () = ready.notified() => self.dial_missing(Network::dial_far),
                _ = look.tick(), if self.pairing.is_some() => self.look_around(),
                Some(done) = self.tasks.join_next_with_id() => {
                    let (task, opened) = done.unwrap_or_else(|stopped| (stopped.id(), None));
                    self.dialing.retain(|_, dial| *dial != task);
                    match opened {
                        Some(Opened::Talk(link)) => self.take(link),
                        Some(Opened::Pair(connection, caller)) => self.answer(connection, caller),
                        None => self.ended(task),
                    }
                }
                Some(agreed) = next_agreed(&mut self.pairing) => self.store(agreed),
                Some(event) = self.discoveries.next() => {
                    if let DiscoveryEvent::Discovered { endpoint_info, .. } = event {
                        self.remember(endpoint_info.endpoint_id);
                    }
                }
                (incoming, caller) = self.routes.accept() => self.greet(incoming, caller),
            }
        }
        self.pairing = None;
        self.tasks.shutdown().await;
        // An unanswered dial would take three seconds to close.
        let _ = time::timeout(GOODBYE, self.routes.close()).await;
        hosts.shutdown().await;
        for (peer, live) in self.live {
            self.shared.tell(gone(peer, live.quiet));
        }
    }

    fn dial_missing(&mut self, dial: impl Fn(&mut Network, EndpointId)) {
        for peer in self.shared.peers().unwrap_or_default() {
            if !self.live.contains_key(&peer) {
                dial(self, peer);
            }
        }
    }

    /// On the local network.
    fn dial(&mut self, peer: EndpointId) {
        if let Some(lan) = &self.routes.lan
            && !self.dialing.contains_key(&(peer, None))
        {
            let dial = dial(lan.clone(), peer, self.shared.clone());
            self.dialing
                .insert((peer, None), self.tasks.spawn(dial).id());
        }
    }

    /// On every other way on which the peer has an address.
    fn dial_far(&mut self, peer: EndpointId) {
        for far in &self.routes.far {
            let way = Some(far.way);
            if self.dialing.contains_key(&(peer, way)) {
                continue;
            }
            let address = self.shared.account().ok();
            let address = address.and_then(|a| a.reach(&peer, far.way.number()).ok().flatten());
            if let Some(address) = address {
                let dial = dial_far(far.clone(), peer, address, self.shared.clone());
                self.dialing
                    .insert((peer, way), self.tasks.spawn(dial).id());
            }
        }
    }

    fn set_pairing(&mut self, on: bool) {
        if on == self.pairing.is_some() {
            return;
        }
        let mut alpns = vec![ALPN.to_vec()];
        self.pairing = None;
        if on {
            let (lan, tor) = (self.routes.lan.clone(), self.routes.far(Way::Tor).cloned());
            self.pairing = Pairing::new(self.own, lan, tor, self.shared.clone());
        }
        if self.pairing.is_some() {
            alpns.push(PAIR_ALPN.to_vec());
        }
        for endpoint in self.routes.endpoints() {
            endpoint.set_alpns(alpns.clone());
        }
    }

    fn pair(&mut self, command: Command) {
        let Some(pairing) = &mut self.pairing else {
            return;
        };
        match command {
            Command::PairWith(peer) => pairing.call(peer),
            Command::PairFar(code) => pairing.call_far(code),
            Command::PairConfirm(peer, chat_password) => pairing.confirm(peer, chat_password),
            Command::PairCancel => pairing.cancel(),
            Command::Flush(_) | Command::Pairing(_) | Command::Stop => {}
        }
    }

    /// Contacts are asked too: one who has lost the account is added again.
    fn look_around(&mut self) {
        if let Some(pairing) = &mut self.pairing {
            let contacts = self.shared.peers().unwrap_or_default();
            pairing.look(self.found.iter().rev().copied().chain(contacts));
        }
    }

    fn answer(&mut self, connection: Connection, caller: Option<Caller>) {
        if let Some(pairing) = &mut self.pairing {
            if let Some(caller) = caller {
                return pairing.answer_far(connection, &caller);
            }
            let peer = connection.remote_id();
            pairing.answer(connection);
            self.remember(peer);
        }
    }

    fn remember(&mut self, peer: EndpointId) {
        if !self.found.contains(&peer) {
            self.found.push_back(peer);
        }
        if self.found.len() > MAX_FOUND {
            self.found.pop_front();
        }
    }

    /// Runs between two tasks, so a pairing is either cancelled or stored. The called side
    /// comes first; if the reply gets lost, only pairing again helps the caller.
    fn store(&mut self, agreed: Agreed) {
        let (peer, connection) = (agreed.with.id, agreed.connection);
        let (olm, reply) = agreed.answer.map(|a| (a.olm, (a.send, a.reply))).unzip();
        // Whoever was added from afar is known only there until the first Hello.
        let onion = self.pairing.as_ref().and_then(|p| p.onion_of(&peer));
        let reach: Vec<_> = onion
            .map(|o| (Way::Tor.number(), o.to_vec()))
            .into_iter()
            .collect();
        let stored = self.shared.account().and_then(|mut account| {
            if let Some(olm) = olm {
                account.replace_olm(olm);
            }
            let password = agreed.chat_password.as_ref().map(|p| p.as_str());
            let stored = account.put_contact(peer, &agreed.with.name, agreed.session, password);
            let stored = stored.and_then(|()| account.set_reach(&peer, &reach));
            stored.map_err(|_| FAILED)
        });
        if let Err(code) = stored {
            connection.close(code, b"");
            return self.shared.tell(NetEvent::Pair(PairEvent::Failed));
        }
        self.shared.tell(NetEvent::Pair(PairEvent::Done(peer)));

        // An open connection has carried frames of the old session and would not send
        // them again.
        if let Some(live) = self.live.get_mut(&peer) {
            live.connection.close(DONE, b"");
            live.preferred = false;
        }
        if let Some((mut send, reply)) = reply {
            self.tasks.spawn(async move {
                let farewell = async {
                    let _ = send.write_all(&reply).await;
                    // The caller closes once it has read the reply.
                    connection.closed().await;
                };
                let _ = time::timeout(FAR_PATIENCE, farewell).await;
                None
            });
        } else {
            connection.close(DONE, b"");
            self.dial(peer);
            self.dial_far(peer);
        }
    }

    fn greet(&mut self, incoming: Incoming, caller: Option<Caller>) {
        if let Some(caller) = caller {
            if !caller.has_room() {
                return incoming.refuse();
            }
            let greeting = greet(
                incoming,
                Some(caller.clone()),
                self.own,
                self.shared.clone(),
            );
            return caller.add_greeting(self.tasks.spawn(greeting));
        }
        let Ok(permit) = self.greetings.clone().try_acquire_owned() else {
            return incoming.refuse();
        };
        let greeting = greet(incoming, None, self.own, self.shared.clone());
        self.tasks.spawn(async {
            let _permit = permit;
            greeting.await
        });
    }

    /// Of two connections the one dialed by the smaller id stays. If one side dials
    /// twice, it has lost the first one, so the newer stays.
    pub(super) fn take(&mut self, link: Link) {
        let peer = link.connection.remote_id();
        match self.live.get_mut(&peer) {
            None => {
                self.shared.tell(came(peer, link.quiet));
                self.talk(peer, link);
            }
            Some(live) if live.preferred && !link.preferred => {
                link.connection.close(DUPLICATE, b"");
            }
            Some(live) => {
                live.connection.close(DUPLICATE, b"");
                live.task.abort();
                live.preferred = link.preferred;
                if live.quiet != link.quiet {
                    live.quiet = link.quiet;
                    self.shared.tell(came(peer, link.quiet));
                }
                if let Some(skipped) = live.next.replace(link) {
                    skipped.connection.close(DUPLICATE, b"");
                }
            }
        }
    }

    fn talk(&mut self, peer: EndpointId, link: Link) {
        let flush = Arc::new(Notify::new());
        let live = Live {
            connection: link.connection.clone(),
            preferred: link.preferred,
            quiet: link.quiet,
            flush: flush.clone(),
            task: self.tasks.spawn(talk(link, self.shared.clone(), flush)),
            next: None,
        };
        self.live.insert(peer, live);
    }

    fn ended(&mut self, task: task::Id) {
        let Some((&peer, _)) = self.live.iter().find(|(_, live)| live.task.id() == task) else {
            return;
        };
        let Some(live) = self.live.remove(&peer) else {
            return;
        };
        match live.next {
            Some(link) => self.talk(peer, link),
            None => self.shared.tell(gone(peer, live.quiet)),
        }
    }
}

/// A quiet peer only makes the list look again.
fn came(peer: EndpointId, quiet: bool) -> NetEvent {
    match quiet {
        true => NetEvent::Changed(peer),
        false => NetEvent::Online(peer),
    }
}

fn gone(peer: EndpointId, quiet: bool) -> NetEvent {
    match quiet {
        true => NetEvent::Changed(peer),
        false => NetEvent::Offline(peer),
    }
}

/// Without a screen to add contacts this never returns `Some`.
async fn next_agreed(pairing: &mut Option<Pairing>) -> Option<Agreed> {
    Some(pairing.as_mut()?.next().await)
}
