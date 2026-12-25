mod bluetooth;
mod carrier;
mod far;
mod local;
mod stream;
mod tor;

use std::future::pending;
use std::time::Duration;

use anyhow::Result;
use iroh::endpoint::{Incoming, PortmapperConfig, QuicTransportConfig, VarInt, presets};
use iroh::{Endpoint, RelayMode, SecretKey};
use iroh_mdns_address_lookup::{DiscoveryEvent, MdnsAddressLookup};
use local::LocalOnly;
use n0_future::boxed::{BoxFuture, BoxStream};
use n0_future::{FuturesUnordered, StreamExt};

use super::{ALPN, NetOptions};

pub use bluetooth::Bluetooth;
pub use carrier::{Address, Carrier, CarrierStream, Way, WayState};
pub(crate) use far::{Caller, FAR_PATIENCE, Far};
pub use stream::ByteStream;
pub use tor::Tor;

const IDLE: Duration = Duration::from_secs(15);
const KEEP_ALIVE: Duration = Duration::from_secs(5);

/// The endpoints through which others reach this device. This is the only place that
/// knows which way a packet goes.
pub(super) struct Routes {
    /// `None` in an account that stays off the local network.
    pub(super) lan: Option<Endpoint>,
    pub(super) far: Vec<Far>,
}

impl Routes {
    /// Also returns what mDNS finds.
    pub(super) async fn bind(
        secret: SecretKey,
        options: NetOptions,
    ) -> Result<(Routes, BoxStream<DiscoveryEvent>)> {
        let mut far = Vec::new();
        for (way, carrier) in options.far.clone() {
            far.push(Far::bind(way, secret.clone(), carrier).await?);
        }
        let mut discoveries = n0_future::stream::pending().boxed();
        let mut lan = None;
        if options.lan {
            let (endpoint, found) = bind_lan(secret, options).await?;
            lan = Some(endpoint);
            discoveries = found;
        }
        Ok((Routes { lan, far }, discoveries))
    }

    pub(super) fn endpoints(&self) -> impl Iterator<Item = &Endpoint> {
        self.lan
            .iter()
            .chain(self.far.iter().map(|far| &far.endpoint))
    }

    pub(super) fn far(&self, way: Way) -> Option<&Far> {
        self.far.iter().find(|far| far.way == way)
    }

    /// The next connection from outside, with its stream if it does not come on the local
    /// network. Can be cancelled.
    pub(super) async fn accept(&self) -> (Incoming, Option<Caller>) {
        let lan = self.lan.iter().map(|endpoint| (endpoint, None));
        let far = self.far.iter().map(|far| (&far.endpoint, Some(far)));
        let mut all: FuturesUnordered<BoxFuture<_>> = FuturesUnordered::new();
        for (endpoint, far) in lan.chain(far) {
            let (endpoint, far) = (endpoint.clone(), far.cloned());
            all.push(Box::pin(async move {
                let incoming = endpoint.accept().await;
                incoming.map(|incoming| (incoming, far))
            }));
        }
        loop {
            match all.next().await {
                Some(Some((incoming, None))) => return (incoming, None),
                Some(Some((incoming, Some(far)))) => match far.caller(&incoming) {
                    Some(caller) => return (incoming, Some(caller)),
                    None => incoming.refuse(),
                },
                // That one is closed.
                Some(None) => {}
                None => return pending().await,
            }
        }
    }

    pub(super) async fn close(&self) {
        let closing = self.endpoints().map(|endpoint| endpoint.close());
        n0_future::join_all(closing).await;
    }
}

async fn bind_lan(
    secret: SecretKey,
    options: NetOptions,
) -> Result<(Endpoint, BoxStream<DiscoveryEvent>)> {
    let transport = QuicTransportConfig::builder()
        .max_idle_timeout(Some(IDLE.try_into()?))
        .keep_alive_interval(KEEP_ALIVE)
        .max_concurrent_bidi_streams(VarInt::from_u32(1))
        .max_concurrent_uni_streams(VarInt::from_u32(0))
        .build();
    let id = secret.public();
    let mut builder = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .portmapper_config(PortmapperConfig::Disabled)
        .secret_key(secret)
        .alpns(vec![ALPN.to_vec()])
        .transport_config(transport)
        // Without IPv6: peers are told all addresses, and those of IPv6 hold everywhere.
        .clear_ip_transports();
    let mut discoveries = n0_future::stream::pending().boxed();
    if options.mdns {
        let mdns = MdnsAddressLookup::builder().service_name("birdnest");
        let mdns = mdns.build(id)?;
        discoveries = mdns.subscribe().await.boxed();
        builder = builder.address_lookup(LocalOnly(mdns));
        builder = builder.bind_addr("0.0.0.0:0")?;
    } else {
        builder = builder.bind_addr("127.0.0.1:0")?;
        if let Some(known) = options.known {
            builder = builder.address_lookup(known);
        }
    }
    Ok((builder.bind().await?, discoveries))
}
