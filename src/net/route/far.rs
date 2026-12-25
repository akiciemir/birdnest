use std::io;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use iroh::endpoint::{
    Connection, Incoming, IncomingAddr, PortmapperConfig, QuicTransportConfig, VarInt, presets,
};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, TransportAddr};
use iroh_base::CustomAddr;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use tokio::time;

use super::carrier::{Address, Carrier, Way, WayState};
use super::stream::Streams;
use crate::net::ALPN;

/// These ways are slow: a packet may take seconds, and more after a pause.
pub(crate) const FAR_PATIENCE: Duration = Duration::from_secs(30);
const FIRST_GUESS: Duration = Duration::from_secs(2);
const IDLE: Duration = Duration::from_secs(60);
const KEEP_ALIVE: Duration = Duration::from_secs(5);
/// Every packet fits on every way.
const PACKET: u16 = 1200;
const WAITING_STREAMS: usize = 8;
const START_AGAIN: Duration = Duration::from_secs(30);

/// A way with an endpoint of its own. It must never share one with the local network:
/// iroh tells every peer all IP addresses that its endpoint knows.
#[derive(Clone, Debug)]
pub(crate) struct Far {
    pub(crate) way: Way,
    pub(crate) endpoint: Endpoint,
    streams: Streams,
    carrier: Arc<dyn Carrier>,
}

/// The stream on which a connection comes in.
#[derive(Clone, Debug)]
pub(crate) struct Caller {
    streams: Streams,
    address: CustomAddr,
}

impl Caller {
    /// Whether one more of its connections may be greeted.
    pub(crate) fn has_room(&self) -> bool {
        self.streams.has_room(&self.address)
    }

    pub(crate) fn add_greeting(&self, greeting: AbortHandle) {
        self.streams.add_greeting(&self.address, greeting);
    }

    /// The user knows `peer`, whose connection this is.
    pub(crate) fn keep(&self, peer: EndpointId) {
        self.streams.keep(&self.address, *peer.as_bytes());
    }
}

impl Far {
    pub(crate) async fn bind(
        way: Way,
        secret: SecretKey,
        carrier: Arc<dyn Carrier>,
    ) -> Result<Far> {
        let streams = Streams::new(way.number().into());
        let transport = QuicTransportConfig::builder()
            .initial_rtt(FIRST_GUESS)
            .initial_mtu(PACKET)
            .mtu_discovery_config(None)
            .max_idle_timeout(Some(IDLE.try_into()?))
            .keep_alive_interval(KEEP_ALIVE)
            .max_concurrent_bidi_streams(VarInt::from_u32(1))
            .max_concurrent_uni_streams(VarInt::from_u32(0))
            .build();
        let endpoint = Endpoint::builder(presets::Minimal)
            .relay_mode(RelayMode::Disabled)
            .portmapper_config(PortmapperConfig::Disabled)
            .clear_ip_transports()
            .clear_address_lookup()
            .add_custom_transport(Arc::new(streams.clone()))
            .secret_key(secret)
            .alpns(vec![ALPN.to_vec()])
            .transport_config(transport);
        Ok(Far {
            way,
            endpoint: endpoint.bind().await?,
            streams,
            carrier,
        })
    }

    pub(crate) async fn connect(
        &self,
        peer: EndpointId,
        to: &Address,
        alpn: &[u8],
    ) -> io::Result<Connection> {
        let address = self.streams.address(peer.as_bytes(), to);
        let mut is_ours = false;
        if !self.streams.is_open(&address) {
            let stream = self.carrier.clone().dial(to.clone()).await?;
            // Another dial may have been faster.
            is_ours = !self.streams.is_open(&address);
            if is_ours {
                self.streams.carry(address.clone(), stream);
            }
        }
        let peer = EndpointAddr::from_parts(peer, [TransportAddr::Custom(address.clone())]);
        let connecting = time::timeout(FAR_PATIENCE, self.endpoint.connect(peer, alpn));
        let error = match connecting.await {
            Ok(Ok(connection)) => return Ok(connection),
            Ok(Err(_)) => io::ErrorKind::ConnectionRefused,
            Err(_) => io::ErrorKind::TimedOut,
        };
        // Another connection may be using a stream that was there before. But one without
        // any answer may be dead without showing it.
        if is_ours || error == io::ErrorKind::TimedOut {
            self.streams.close(&address);
        }
        Err(error.into())
    }

    /// `None` for a connection that did not come over a stream.
    pub(super) fn caller(&self, incoming: &Incoming) -> Option<Caller> {
        let IncomingAddr::Custom(address) = incoming.remote_addr() else {
            return None;
        };
        Some(Caller {
            streams: self.streams.clone(),
            address,
        })
    }

    /// Takes in the streams of others, and starts again after a failure. Never returns.
    pub(crate) async fn host(self, tell: impl Fn(Way, WayState)) {
        let identity = self.endpoint.secret_key().clone();
        loop {
            let (incoming, mut streams) = mpsc::channel(WAITING_STREAMS);
            let (states, mut changes) = mpsc::unbounded_channel();
            let mut hosting = self
                .carrier
                .clone()
                .host(identity.clone(), incoming, states);
            loop {
                tokio::select! {
                    _ = &mut hosting => break,
                    Some(stream) = streams.recv() => self.streams.accept(stream),
                    Some(state) = changes.recv() => tell(self.way, state),
                }
            }
            tell(self.way, WayState::Failed);
            time::sleep(START_AGAIN).await;
        }
    }
}

#[cfg(test)]
mod tests;
