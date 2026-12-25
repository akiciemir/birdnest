use n0_future::boxed::BoxFuture;
use tokio::io::duplex;
use tokio::runtime::Builder;

use super::*;
use crate::net::CarrierStream;

#[derive(Debug)]
struct Nowhere;

impl Carrier for Nowhere {
    fn address(&self, _: &SecretKey) -> Option<Address> {
        None
    }

    fn host(
        self: Arc<Self>,
        _: SecretKey,
        _: mpsc::Sender<CarrierStream>,
        _: mpsc::UnboundedSender<WayState>,
    ) -> BoxFuture<io::Error> {
        Box::pin(std::future::pending())
    }

    fn dial(self: Arc<Self>, _: Address) -> BoxFuture<io::Result<CarrierStream>> {
        Box::pin(async { Err(io::ErrorKind::HostUnreachable.into()) })
    }
}

/// Every address leads to the same device.
#[derive(Debug)]
struct OnlyTo(Streams);

impl Carrier for OnlyTo {
    fn address(&self, _: &SecretKey) -> Option<Address> {
        None
    }

    fn host(
        self: Arc<Self>,
        _: SecretKey,
        _: mpsc::Sender<CarrierStream>,
        _: mpsc::UnboundedSender<WayState>,
    ) -> BoxFuture<io::Error> {
        Box::pin(std::future::pending())
    }

    fn dial(self: Arc<Self>, _: Address) -> BoxFuture<io::Result<CarrierStream>> {
        let (near, far) = duplex(64 * 1024);
        self.0.accept(far);
        Box::pin(async { Ok(Box::new(near) as CarrierStream) })
    }
}

/// A contact can claim the address of another, and a device can refuse one connection
/// while it holds another.
#[test]
fn failed_connections_leave_the_others_alone() {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let bind = |carrier| Far::bind(Way::Tor, SecretKey::generate(), carrier);
        let b = bind(Arc::new(Nowhere)).await.unwrap();
        let a = bind(Arc::new(OnlyTo(b.streams.clone()))).await.unwrap();
        let (id, to) = (b.endpoint.id(), vec![1; 32]);
        tokio::spawn(async move {
            let mut held = Vec::new();
            while let Some(incoming) = b.endpoint.accept().await {
                held.push(incoming.await);
            }
        });
        let connection = a.connect(id, &to, ALPN).await.unwrap();
        let liar = SecretKey::generate().public();
        for (peer, alpn) in [(liar, ALPN), (id, &b"other"[..])] {
            let failed = a.connect(peer, &to, alpn).await.unwrap_err();
            assert_eq!(failed.kind(), io::ErrorKind::ConnectionRefused);
        }
        let line = |peer: EndpointId| a.streams.address(peer.as_bytes(), &to);
        assert!(a.streams.is_open(&line(id)));
        assert!(!a.streams.is_open(&line(liar)));
        assert!(connection.close_reason().is_none());
    });
}

/// iroh tells the peer every IP address it knows of itself, so it must know none.
#[test]
fn far_endpoint_has_no_ip_address() {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async {
        let secret = SecretKey::generate();
        let far = Far::bind(Way::Tor, secret, Arc::new(Nowhere))
            .await
            .unwrap();
        assert!(far.endpoint.bound_sockets().is_empty());
        assert_eq!(far.endpoint.addr().ip_addrs().count(), 0);
        let peer = SecretKey::generate().public();
        assert!(far.connect(peer, &vec![1; 32], ALPN).await.is_err());
    });
}
