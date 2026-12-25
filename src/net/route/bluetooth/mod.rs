mod socket;

use std::io;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use iroh::SecretKey;
use n0_future::boxed::BoxFuture;
use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex, split};
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};
use tokio::time;

use super::carrier::{Address, Carrier, CarrierStream, WayState};
use socket::Socket;

const BUFFER: usize = 16 * 1024;
const LOOK_AGAIN: Duration = Duration::from_millis(500);
/// A Bluetooth address has 48 bits.
const ADDRESS: usize = 6;

/// The radio of this computer. Devices need not be paired in Windows: iroh proves who is
/// there and encrypts. Nobody is searched for either, contacts tell each other their
/// address when they meet on another way.
#[derive(Debug)]
pub struct Bluetooth {
    address: u64,
}

impl Bluetooth {
    /// `None` without a radio that is switched on.
    pub fn find() -> Option<Bluetooth> {
        let address = Socket::new().ok()?.bind().ok()?;
        (address != 0).then_some(Bluetooth { address })
    }
}

impl Carrier for Bluetooth {
    fn address(&self, _: &SecretKey) -> Option<Address> {
        Some(self.address.to_be_bytes()[8 - ADDRESS..].to_vec())
    }

    fn host(
        self: Arc<Self>,
        _: SecretKey,
        incoming: mpsc::Sender<CarrierStream>,
        states: mpsc::UnboundedSender<WayState>,
    ) -> BoxFuture<io::Error> {
        Box::pin(async move {
            let listen = async {
                let listener = Socket::new()?;
                listener.bind()?;
                listener.listen()?;
                let _ = states.send(WayState::Ready);
                loop {
                    match listener.accept() {
                        // Full means that nobody takes them in time; the caller tries again.
                        Ok(socket) => drop(incoming.try_send(bridge(socket))),
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                            time::sleep(LOOK_AGAIN).await;
                        }
                        Err(e) => return Err::<(), _>(e),
                    }
                }
            };
            listen
                .await
                .err()
                .unwrap_or(io::ErrorKind::BrokenPipe.into())
        })
    }

    fn dial(self: Arc<Self>, to: Address) -> BoxFuture<io::Result<CarrierStream>> {
        Box::pin(async move {
            let to = <[u8; ADDRESS]>::try_from(to).map_err(|_| io::ErrorKind::InvalidInput)?;
            let to = to.iter().fold(0, |sum, &byte| sum << 8 | u64::from(byte));
            let (done, connected) = oneshot::channel();
            // Not on a thread of the runtime: that would wait for it when it ends.
            thread::spawn(move || {
                let socket = Socket::new().and_then(|s| s.connect(to).map(|()| s));
                let _ = done.send(socket);
            });
            let socket = connected.await.map_err(|_| io::ErrorKind::BrokenPipe)??;
            Ok(bridge(socket))
        })
    }
}

/// Windows offers no waiting on Bluetooth sockets that tokio could use, so two threads
/// carry the bytes. Both end when either side does.
fn bridge(socket: Socket) -> CarrierStream {
    let (near, far) = duplex(BUFFER);
    let (mut from_near, mut to_near) = split(far);
    let (socket, runtime) = (Arc::new(socket), Handle::current());
    let (reading, waiting) = (socket.clone(), runtime.clone());
    thread::spawn(move || {
        let mut bytes = vec![0; BUFFER];
        while let Ok(count @ 1..) = reading.read(&mut bytes) {
            if waiting
                .block_on(to_near.write_all(&bytes[..count]))
                .is_err()
            {
                break;
            }
        }
        let _ = waiting.block_on(to_near.shutdown());
    });
    thread::spawn(move || {
        let mut bytes = vec![0; BUFFER];
        while let Ok(count @ 1..) = runtime.block_on(from_near.read(&mut bytes)) {
            if socket.write_all(&bytes[..count]).is_err() {
                break;
            }
        }
        socket.shut_down();
    });
    Box::new(near)
}
