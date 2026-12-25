use std::sync::Once;
use std::{io, ptr};

use windows_sys::Win32::Devices::Bluetooth::{AF_BTH, BTHPROTO_RFCOMM, NS_BTH, SOCKADDR_BTH};
use windows_sys::Win32::Networking::WinSock::{
    CSADDR_INFO, FIONBIO, INVALID_SOCKET, RNRSERVICE_REGISTER, SD_BOTH, SOCK_STREAM, SOCKADDR,
    SOCKET, SOCKET_ADDRESS, WSADATA, WSAGetLastError, WSAQUERYSETW, WSASetServiceW, WSAStartup,
    accept, bind, closesocket, connect, getsockname, ioctlsocket, listen, recv, send, shutdown,
    socket,
};
use windows_sys::core::GUID;
use windows_sys::w;

/// How devices find BirdNest among the services of another device.
const SERVICE: GUID = GUID::from_u128(0x7d3c1f0a_5b1e_4f6a_9b1d_2e8c4a6f0b51);
/// Windows chooses one; others ask for the service instead.
const ANY_PORT: u32 = u32::MAX;
const SIZE: i32 = size_of::<SOCKADDR_BTH>() as i32;
const WAITING: i32 = 4;

/// An RFCOMM socket. Reading and writing may happen on two threads at once.
#[derive(Debug)]
pub(super) struct Socket(SOCKET);

impl Drop for Socket {
    fn drop(&mut self) {
        // SAFETY: the handle is ours and nobody uses it any more.
        unsafe { closesocket(self.0) };
    }
}

fn checked(result: i32) -> io::Result<i32> {
    if result < 0 {
        Err(last_error())
    } else {
        Ok(result)
    }
}

fn last_error() -> io::Error {
    // SAFETY: only reads the error of this thread.
    io::Error::from_raw_os_error(unsafe { WSAGetLastError() })
}

impl Socket {
    pub(super) fn new() -> io::Result<Socket> {
        static STARTED: Once = Once::new();
        // SAFETY: the structure is only filled; the socket is checked below.
        let handle = unsafe {
            STARTED.call_once(|| {
                WSAStartup(0x202, &mut WSADATA::default());
            });
            socket(i32::from(AF_BTH), SOCK_STREAM, BTHPROTO_RFCOMM as i32)
        };
        if handle == INVALID_SOCKET {
            return Err(last_error());
        }
        Ok(Socket(handle))
    }

    /// Returns the address of the radio.
    pub(super) fn bind(&self) -> io::Result<u64> {
        let any = SOCKADDR_BTH {
            addressFamily: AF_BTH,
            port: ANY_PORT,
            ..Default::default()
        };
        // SAFETY: the size is that of the structure.
        checked(unsafe { bind(self.0, ptr::from_ref(&any).cast(), SIZE) })?;
        Ok(self.own()?.btAddr)
    }

    fn own(&self) -> io::Result<SOCKADDR_BTH> {
        let (mut own, mut size) = (SOCKADDR_BTH::default(), SIZE);
        // SAFETY: Windows writes at most `size` bytes into the structure.
        checked(unsafe { getsockname(self.0, ptr::from_mut(&mut own).cast(), &mut size) })?;
        Ok(own)
    }

    /// From now on others find the service. It ends with the socket.
    pub(super) fn listen(&self) -> io::Result<()> {
        // SAFETY: a plain call on our own socket.
        checked(unsafe { listen(self.0, WAITING) })?;
        self.set_waiting(false)?;
        let mut own = self.own()?;
        let mut service = SERVICE;
        let mut place = CSADDR_INFO {
            LocalAddr: SOCKET_ADDRESS {
                lpSockaddr: ptr::from_mut(&mut own).cast::<SOCKADDR>(),
                iSockaddrLength: SIZE,
            },
            iSocketType: SOCK_STREAM,
            iProtocol: BTHPROTO_RFCOMM as i32,
            ..Default::default()
        };
        let entry = WSAQUERYSETW {
            dwSize: size_of::<WSAQUERYSETW>() as u32,
            lpszServiceInstanceName: w!("BirdNest").cast_mut(),
            lpServiceClassId: &mut service,
            dwNameSpace: NS_BTH,
            dwNumberOfCsAddrs: 1,
            lpcsaBuffer: &mut place,
            ..Default::default()
        };
        // SAFETY: everything the entry points to lives until the call returns, and Windows
        // only reads the name.
        checked(unsafe { WSASetServiceW(&entry, RNRSERVICE_REGISTER, 0) }).map(drop)
    }

    /// Does not wait: `WouldBlock` if nobody is there.
    pub(super) fn accept(&self) -> io::Result<Socket> {
        // SAFETY: without a place for it, Windows does not return the address.
        let handle = unsafe { accept(self.0, ptr::null_mut(), ptr::null_mut()) };
        if handle == INVALID_SOCKET {
            return Err(last_error());
        }
        let socket = Socket(handle);
        // It takes this over from the listener.
        socket.set_waiting(true)?;
        Ok(socket)
    }

    /// Waits until the other radio has answered or Windows gives up.
    pub(super) fn connect(&self, to: u64) -> io::Result<()> {
        let to = SOCKADDR_BTH {
            addressFamily: AF_BTH,
            btAddr: to,
            serviceClassId: SERVICE,
            port: 0,
        };
        // SAFETY: the size is that of the structure.
        checked(unsafe { connect(self.0, ptr::from_ref(&to).cast(), SIZE) }).map(drop)
    }

    fn set_waiting(&self, waits: bool) -> io::Result<()> {
        let mut off = u32::from(!waits);
        // SAFETY: Windows reads one number.
        checked(unsafe { ioctlsocket(self.0, FIONBIO, &mut off) }).map(drop)
    }

    pub(super) fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        // SAFETY: Windows writes at most as many bytes as the slice has.
        let count = unsafe { recv(self.0, into.as_mut_ptr(), into.len() as i32, 0) };
        checked(count).map(|count| count as usize)
    }

    pub(super) fn write_all(&self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            // SAFETY: Windows reads at most as many bytes as the slice has.
            let count = checked(unsafe { send(self.0, bytes.as_ptr(), bytes.len() as i32, 0) })?;
            bytes = &bytes[count as usize..];
        }
        Ok(())
    }

    /// Whoever waits in `read` returns.
    pub(super) fn shut_down(&self) {
        // SAFETY: a plain call on our own socket.
        unsafe { shutdown(self.0, SD_BOTH) };
    }
}
