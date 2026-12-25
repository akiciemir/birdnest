use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use birdnest::net::{Address, Carrier, CarrierStream, WayState};
use iroh::SecretKey;
use n0_future::boxed::BoxFuture;
use tokio::io::duplex;
use tokio::sync::mpsc;

/// Stands in for the Tor network: whoever hosts here is found by the address.
#[derive(Clone, Debug, Default)]
pub struct Cloud(Arc<Inner>);

#[derive(Debug, Default)]
struct Inner {
    hosts: Mutex<HashMap<Address, mpsc::Sender<CarrierStream>>>,
    is_down: AtomicBool,
}

impl Cloud {
    pub fn carrier(&self) -> Arc<dyn Carrier> {
        Arc::new(self.clone())
    }

    /// Nobody is reached while it is down. Open streams stay.
    #[allow(dead_code, reason = "not every test file needs it")]
    pub fn set_down(&self, down: bool) {
        self.0.is_down.store(down, Ordering::SeqCst);
    }
}

struct Hosting(Cloud, Address);

impl Drop for Hosting {
    fn drop(&mut self) {
        self.0.0.hosts.lock().unwrap().remove(&self.1);
    }
}

impl Carrier for Cloud {
    fn address(&self, identity: &SecretKey) -> Option<Address> {
        let public = *identity.public().as_bytes();
        Some(public.iter().map(|byte| byte ^ 0x55).collect())
    }

    fn host(
        self: Arc<Self>,
        identity: SecretKey,
        incoming: mpsc::Sender<CarrierStream>,
        states: mpsc::UnboundedSender<WayState>,
    ) -> BoxFuture<io::Error> {
        Box::pin(async move {
            let address = self.address(&identity).unwrap();
            let _hosting = Hosting((*self).clone(), address.clone());
            self.0.hosts.lock().unwrap().insert(address, incoming);
            let _ = states.send(WayState::Starting(50));
            let _ = states.send(WayState::Ready);
            std::future::pending().await
        })
    }

    fn dial(self: Arc<Self>, to: Address) -> BoxFuture<io::Result<CarrierStream>> {
        Box::pin(async move {
            if self.0.is_down.load(Ordering::SeqCst) {
                return Err(io::ErrorKind::NetworkUnreachable.into());
            }
            let host = self.0.hosts.lock().unwrap().get(&to).cloned();
            let host = host.ok_or(io::ErrorKind::HostUnreachable)?;
            let (near, far) = duplex(64 * 1024);
            let sent = host.try_send(Box::new(far));
            sent.map_err(|_| io::ErrorKind::ConnectionRefused)?;
            Ok(Box::new(near) as CarrierStream)
        })
    }
}
