use std::net::{Ipv4Addr, SocketAddr};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;
use std::{env, fs, io};

use iroh::SecretKey;
use n0_future::boxed::BoxFuture;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::time;
use windows_sys::Win32::System::Threading::CREATE_NO_WINDOW;

use super::control::Control;
use super::onion::{Onion, OnionKey};
use super::socks;
use crate::net::route::carrier::{Address, Carrier, CarrierStream, WayState};

/// The port of every BirdNest onion service. It is only visible inside Tor.
const PORT: u16 = 1;
/// For Tor to write its control port. A virus scanner may look at the program first.
const START: Duration = Duration::from_secs(30);
const LOOK_AGAIN: Duration = Duration::from_secs(1);
/// Finding somebody and building the circuits takes a while.
const DIAL: Duration = Duration::from_secs(90);

/// The Tor program as a child process.
#[derive(Debug)]
pub struct Tor {
    program: PathBuf,
    /// Only ours. Tor remembers here which relays it enters the network through.
    folder: PathBuf,
    /// Where it listens, once it is in the network.
    socks: watch::Sender<Option<SocketAddr>>,
}

/// Ends with whoever holds it.
struct Running(Mutex<Child>);

impl Drop for Running {
    fn drop(&mut self) {
        let mut child = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = child.kill();
        // The files are free only after this.
        let _ = child.wait();
    }
}

/// Nobody is dialed through a port that a Tor has left, however it ended.
struct Listening<'a>(&'a watch::Sender<Option<SocketAddr>>);

impl Drop for Listening<'_> {
    fn drop(&mut self) {
        self.0.send_replace(None);
    }
}

impl Running {
    fn has_ended(&self) -> bool {
        let mut child = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        !matches!(child.try_wait(), Ok(None))
    }
}

impl Tor {
    /// `None` without a Tor program beside BirdNest. Others on this computer are not used:
    /// nobody knows what they do.
    pub fn find(folder: PathBuf) -> Option<Tor> {
        let program = env::current_exe().ok()?.with_file_name("tor.exe");
        program.is_file().then(|| Tor {
            program,
            folder,
            socks: watch::Sender::new(None),
        })
    }

    fn start(&self, port_file: &Path) -> io::Result<Running> {
        fs::create_dir_all(&self.folder)?;
        match fs::remove_file(port_file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        }
        // Settings of another Tor on this computer must not apply.
        let missing = self.folder.join("none");
        let child = Command::new(&self.program)
            .arg("--ignore-missing-torrc")
            .arg("-f")
            .arg(&missing)
            .arg("--defaults-torrc")
            .arg(&missing)
            .arg("--DataDirectory")
            .arg(&self.folder)
            .args(["--SocksPort", "auto IsolateSOCKSAuth OnionTrafficOnly"])
            .args(["--ControlPort", "auto", "--ControlPortWriteToFile"])
            .arg(port_file)
            .args(["--CookieAuthentication", "1", "--ClientOnly", "1"])
            .args(["--AvoidDiskWrites", "1", "--__OwningControllerProcess"])
            .arg(std::process::id().to_string())
            .arg("--quiet")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()?;
        Ok(Running(Mutex::new(child)))
    }

    /// Returns when Tor has ended or does not answer.
    async fn run(
        &self,
        key: &OnionKey,
        incoming: &mpsc::Sender<CarrierStream>,
        states: &mpsc::UnboundedSender<WayState>,
    ) -> io::Result<()> {
        let port_file = self.folder.join("control");
        let _ = states.send(WayState::Starting(0));
        let running = self.start(&port_file)?;
        let control = time::timeout(START, control_port(&port_file, &running)).await??;
        let cookie = fs::read(self.folder.join("control_auth_cookie"))?;
        let stream = TcpStream::connect(control).await?;
        let mut control = Control::log_in(stream, &cookie).await?;
        loop {
            let progress = control.progress().await?;
            if progress >= 100 {
                break;
            }
            let _ = states.send(WayState::Starting(progress));
            time::sleep(LOOK_AGAIN).await;
        }
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        control.host(key, PORT, listener.local_addr()?).await?;
        self.socks.send_replace(Some(control.socks().await?));
        let _ = states.send(WayState::Ready);

        let mut was_live = true;
        let mut look = time::interval(LOOK_AGAIN);
        loop {
            tokio::select! {
                stream = listener.accept() => {
                    let (stream, _) = stream?;
                    let _ = stream.set_nodelay(true);
                    // Full means that nobody takes them in time; the caller tries again.
                    let _ = incoming.try_send(Box::new(stream));
                }
                _ = look.tick() => {
                    if running.has_ended() {
                        return Err(io::ErrorKind::BrokenPipe.into());
                    }
                    let is_live = control.is_live().await;
                    if is_live != was_live {
                        was_live = is_live;
                        let _ = states.send(match is_live {
                            true => WayState::Ready,
                            false => WayState::Failed,
                        });
                    }
                }
            }
        }
    }
}

async fn control_port(file: &Path, running: &Running) -> io::Result<SocketAddr> {
    loop {
        let text = fs::read_to_string(file).unwrap_or_default();
        let address = text.trim().strip_prefix("PORT=");
        if let Some(address) = address.and_then(|address| address.parse().ok()) {
            return Ok(address);
        }
        if running.has_ended() {
            return Err(io::ErrorKind::BrokenPipe.into());
        }
        time::sleep(Duration::from_millis(100)).await;
    }
}

impl Carrier for Tor {
    fn address(&self, identity: &SecretKey) -> Option<Address> {
        Some(OnionKey::of(identity).onion().as_bytes().to_vec())
    }

    fn host(
        self: Arc<Self>,
        identity: SecretKey,
        incoming: mpsc::Sender<CarrierStream>,
        states: mpsc::UnboundedSender<WayState>,
    ) -> BoxFuture<io::Error> {
        Box::pin(async move {
            let _listening = Listening(&self.socks);
            let ended = self.run(&OnionKey::of(&identity), &incoming, &states).await;
            ended.err().unwrap_or(io::ErrorKind::BrokenPipe.into())
        })
    }

    fn dial(self: Arc<Self>, to: Address) -> BoxFuture<io::Result<CarrierStream>> {
        let socks = *self.socks.borrow();
        Box::pin(async move {
            let socks = socks.ok_or(io::ErrorKind::NotConnected)?;
            let onion = <[u8; 32]>::try_from(to).map_err(|_| io::ErrorKind::InvalidInput)?;
            let host = Onion::from_bytes(onion).host();
            let dial = async {
                let mut stream = TcpStream::connect(socks).await?;
                stream.set_nodelay(true)?;
                // Tor gives each contact circuits of their own, so relays cannot link them.
                socks::connect(&mut stream, &host[..16], &host, PORT).await?;
                io::Result::Ok(stream)
            };
            Ok(Box::new(time::timeout(DIAL, dial).await??) as CarrierStream)
        })
    }
}
