use std::fmt::Debug;
use std::io;
use std::sync::Arc;

use iroh::SecretKey;
use n0_future::boxed::BoxFuture;
use tokio::sync::mpsc;

use super::stream::ByteStream;

/// The ways to others besides the local network. The numbers are stored and sent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Way {
    Tor,
    Bluetooth,
}

impl Way {
    pub fn number(self) -> u8 {
        match self {
            Way::Tor => 1,
            Way::Bluetooth => 2,
        }
    }
}

/// Where somebody is reached on one of the ways. Whoever knows an address may be able to
/// see whether the device is there, so it stays out of messages about errors.
pub type Address = Vec<u8>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WayState {
    /// Percent of what has to happen before anybody can be reached.
    Starting(u8),
    Ready,
    /// Tried again after a while. Nothing goes another way because of it.
    Failed,
}

pub type CarrierStream = Box<dyn ByteStream>;

/// Opens streams to others and takes in those that others open: Tor, a Bluetooth radio, or
/// something in memory that stands in for them.
pub trait Carrier: Debug + Send + Sync + 'static {
    /// The address that others need to reach whoever has this identity.
    fn address(&self, identity: &SecretKey) -> Option<Address>;

    /// Takes in streams as long as the future is polled. Returns only with an error.
    fn host(
        self: Arc<Self>,
        identity: SecretKey,
        incoming: mpsc::Sender<CarrierStream>,
        states: mpsc::UnboundedSender<WayState>,
    ) -> BoxFuture<io::Error>;

    fn dial(self: Arc<Self>, to: Address) -> BoxFuture<io::Result<CarrierStream>>;
}
