mod frames;
mod link;
mod network;
mod route;

use std::collections::{HashMap, VecDeque};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use anyhow::{Result, anyhow};
use iroh::address_lookup::memory::MemoryLookup;
use iroh::endpoint::{Connection, ConnectionError, VarInt};
use iroh::{Endpoint, EndpointAddr, EndpointId};
use network::{MAX_GREETINGS, Network};
use route::Routes;
use tokio::runtime;
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use zeroize::Zeroizing;

use crate::pair::{ContactCode, PairEvent};
use crate::store::{Account, Mode};

pub(crate) use frames::{encode, next_frame};
pub use route::{Address, Bluetooth, ByteStream, Carrier, CarrierStream, Tor, Way, WayState};
pub(crate) use route::{Caller, FAR_PATIENCE, Far};

pub const ALPN: &[u8] = b"birdnest/1";
/// For connecting, and for the Hello that has to follow.
pub(crate) const PATIENCE: Duration = Duration::from_secs(5);
// What a closed connection tells the peer.
const DONE: VarInt = VarInt::from_u32(0);
pub const UNKNOWN_CONTACT: VarInt = VarInt::from_u32(1);
pub const WRONG_VERSION: VarInt = VarInt::from_u32(2);
pub const BAD_FRAME: VarInt = VarInt::from_u32(3);
/// Another connection between the same two devices stays.
pub const DUPLICATE: VarInt = VarInt::from_u32(4);
/// The account could not be read or written. The peer has to send it again.
pub const FAILED: VarInt = VarInt::from_u32(5);
/// The peer keeps sending without taking our answers.
pub const NOT_READING: VarInt = VarInt::from_u32(6);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetEvent {
    Online(EndpointId),
    Offline(EndpointId),
    Changed(EndpointId),
    Pair(PairEvent),
    /// How far one of the ways besides the local network is.
    Way(Way, WayState),
}

#[derive(Clone)]
pub struct NetOptions {
    /// Whether the local network is used at all. A Secret account never does.
    pub lan: bool,
    /// Finds the contacts on the local network. Without it only `known` is used, and
    /// nothing leaves this computer.
    pub mdns: bool,
    pub known: Option<MemoryLookup>,
    pub retry: Duration,
    /// The other ways. A Secret account uses only Tor.
    pub far: Vec<(Way, Arc<dyn Carrier>)>,
}

impl Default for NetOptions {
    fn default() -> Self {
        NetOptions {
            lan: true,
            mdns: true,
            known: None,
            retry: Duration::from_secs(10),
            far: Vec::new(),
        }
    }
}

enum Command {
    Flush(EndpointId),
    Pairing(bool),
    PairWith(EndpointId),
    PairFar(ContactCode),
    PairConfirm(EndpointId, Option<Zeroizing<String>>),
    PairCancel,
    Stop,
}

/// Exchanges messages with the contacts in its own thread. Dropping it is the same as `stop`.
pub struct Net {
    /// On the local network.
    addr: Option<Endpoint>,
    code: Option<ContactCode>,
    commands: mpsc::UnboundedSender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Net {
    /// `wake` is called after each event.
    ///
    /// # Panics
    /// Inside a tokio runtime.
    pub fn start(
        account: Arc<Mutex<Account>>,
        mut options: NetOptions,
        events: Sender<NetEvent>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Result<Net> {
        let (secret, mode) = {
            let account = account.lock();
            let account = account.map_err(|_| anyhow!("the account is unusable"))?;
            (account.secret_key(), account.profile().mode)
        };
        if mode == Mode::Secret {
            options.lan = false;
            options.far.retain(|(way, _)| *way == Way::Tor);
        }
        let reach = options.far.iter().filter_map(|(way, carrier)| {
            let address = carrier.address(&secret)?;
            Some((*way, address))
        });
        let reach: Vec<_> = reach.collect();
        let code = ContactCode::new(secret.public(), &reach);
        let retry = options.retry;
        let runtime = runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let own = secret.public();
        let (routes, discoveries) = runtime.block_on(Routes::bind(secret, options))?;
        let addr = routes.lan.clone();
        let network = Network {
            own,
            routes,
            shared: Arc::new(Shared {
                account,
                events,
                wake: Box::new(wake),
                reach: reach.into_iter().map(|(w, to)| (w.number(), to)).collect(),
            }),
            dialing: HashMap::new(),
            greetings: Arc::new(Semaphore::new(MAX_GREETINGS)),
            live: HashMap::new(),
            tasks: JoinSet::new(),
            discoveries,
            found: VecDeque::new(),
            pairing: None,
        };
        let (commands, inbox) = mpsc::unbounded_channel();
        let thread = thread::Builder::new()
            .name("net".into())
            .spawn(move || runtime.block_on(network.run(inbox, retry)))?;
        Ok(Net {
            addr,
            code,
            commands,
            thread: Some(thread),
        })
    }

    /// Where others on the local network reach this device.
    pub fn addr(&self) -> Option<EndpointAddr> {
        self.addr.as_ref().map(Endpoint::addr)
    }

    /// What somebody far away needs to add this account. `None` without Tor.
    pub fn code(&self) -> Option<&ContactCode> {
        self.code.as_ref()
    }

    /// There is something new to send.
    pub fn flush(&self, to: EndpointId) {
        self.command(Command::Flush(to));
    }

    /// Whether the "add contact" screen is open. Only then do others see this device and
    /// its name. Closing it cancels what is not finished.
    pub fn pairing(&self, on: bool) {
        self.command(Command::Pairing(on));
    }

    pub fn pair_with(&self, id: EndpointId) {
        self.command(Command::PairWith(id));
    }

    /// Calls somebody over Tor until they answer. They have to do the same: a call of
    /// somebody whose code was not entered is refused.
    pub fn pair_far(&self, code: ContactCode) {
        self.command(Command::PairFar(code));
    }

    /// The user has found the same number on the device of `with`. A Safe account needs
    /// the password of the chat: a new one, or the current one of a contact it has.
    pub fn pair_confirm(&self, with: EndpointId, chat_password: Option<String>) {
        let chat_password = chat_password.map(Zeroizing::new);
        self.command(Command::PairConfirm(with, chat_password));
    }

    /// Only the other side gets `PairEvent::Failed`.
    pub fn pair_cancel(&self) {
        self.command(Command::PairCancel);
    }

    fn command(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    /// Closes the connections and waits for the thread. The account must not be locked
    /// by the caller.
    pub fn stop(self) {
        drop(self);
    }
}

impl Drop for Net {
    fn drop(&mut self) {
        self.command(Command::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What all tasks need.
pub(crate) struct Shared {
    account: Arc<Mutex<Account>>,
    events: Sender<NetEvent>,
    wake: Box<dyn Fn() + Send + Sync>,
    /// Where this device is reached besides the local network. Contacts are told.
    reach: Vec<(u8, Address)>,
}

impl Shared {
    pub(crate) fn account(&self) -> Result<MutexGuard<'_, Account>, VarInt> {
        self.account.lock().map_err(|_| FAILED)
    }

    fn peers(&self) -> Result<Vec<EndpointId>, VarInt> {
        self.account()?.peers().map_err(|_| FAILED)
    }

    pub(crate) fn tell(&self, event: NetEvent) {
        let _ = self.events.send(event);
        (self.wake)();
    }

    /// Also heeds a refusal: a peer that does not know us cannot confirm anything any
    /// more, so a removed contact ends here. The connection has proven who says so.
    fn close(&self, connection: &Connection, code: VarInt) {
        // Closing replaces the reason the peer gave.
        if let Some(ConnectionError::ApplicationClosed(reason)) = connection.close_reason()
            && reason.error_code == UNKNOWN_CONTACT
            && let Ok(mut account) = self.account()
        {
            // After an error the next refusal does it.
            let _ = account.forget(&connection.remote_id());
        }
        connection.close(code, b"");
    }
}
