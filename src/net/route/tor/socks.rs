use std::io;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

const VERSION: u8 = 5;
const BY_PASSWORD: u8 = 2;
const CONNECT: u8 = 1;
const HOST_NAME: u8 = 3;
const DONE: u8 = 0;

/// Asks a SOCKS5 proxy (RFC 1928 and 1929) for a stream to a host. Tor keeps streams with
/// different names of the user apart from each other.
pub(super) async fn connect(
    proxy: &mut (impl AsyncRead + AsyncWrite + Unpin),
    user: &str,
    host: &str,
    port: u16,
) -> io::Result<()> {
    let sized = |text: &str| -> io::Result<Vec<u8>> {
        let length = u8::try_from(text.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
        Ok([&[length], text.as_bytes()].concat())
    };
    proxy.write_all(&[VERSION, 1, BY_PASSWORD]).await?;
    expect(proxy, [VERSION, BY_PASSWORD]).await?;

    let login = [&[1][..], &sized(user)?, &sized("x")?].concat();
    proxy.write_all(&login).await?;
    expect(proxy, [1, DONE]).await?;

    let target = [&sized(host)?[..], &port.to_be_bytes()].concat();
    let request = [&[VERSION, CONNECT, 0, HOST_NAME][..], &target].concat();
    proxy.write_all(&request).await?;
    expect(proxy, [VERSION, DONE]).await?;
    // The rest of the answer is an address that says nothing here.
    let _reserved = proxy.read_u8().await?;
    let length = match proxy.read_u8().await? {
        1 => 4,
        4 => 16,
        HOST_NAME => usize::from(proxy.read_u8().await?),
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    let mut address = vec![0; length + 2];
    proxy.read_exact(&mut address).await?;
    Ok(())
}

async fn expect(proxy: &mut (impl AsyncRead + Unpin), wanted: [u8; 2]) -> io::Result<()> {
    let mut answer = [0; 2];
    proxy.read_exact(&mut answer).await?;
    if answer != wanted {
        return Err(io::ErrorKind::ConnectionRefused.into());
    }
    Ok(())
}
