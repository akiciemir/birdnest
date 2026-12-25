use std::io;
use std::net::SocketAddr;

use data_encoding::{BASE64, HEXUPPER};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use zeroize::Zeroizing;

use super::onion::OnionKey;

/// Nothing that is asked for here has a longer answer.
const MAX_ANSWER: u64 = 64 * 1024;

/// The control connection of a Tor process (control-spec).
pub(super) struct Control<S> {
    stream: BufReader<S>,
}

impl<S: AsyncRead + AsyncWrite + Unpin> Control<S> {
    pub(super) async fn log_in(stream: S, cookie: &[u8]) -> io::Result<Control<S>> {
        let mut control = Control {
            stream: BufReader::new(stream),
        };
        let cookie = HEXUPPER.encode(cookie);
        control.ask(&format!("AUTHENTICATE {cookie}")).await?;
        // Tor ends when this connection does.
        control.ask("TAKEOWNERSHIP").await?;
        Ok(control)
    }

    /// Percent of the way into the Tor network.
    pub(super) async fn progress(&mut self) -> io::Result<u8> {
        let answer = self.ask("GETINFO status/bootstrap-phase").await?;
        let number = answer.split_once("PROGRESS=").map(|(_, rest)| {
            let digits = rest.split(|c: char| !c.is_ascii_digit()).next();
            digits.and_then(|digits| digits.parse().ok())
        });
        number
            .flatten()
            .ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    /// Whether Tor gets through to its network now. One that does not say so counts as live.
    pub(super) async fn is_live(&mut self) -> bool {
        let answer = self.ask("GETINFO network-liveness").await;
        !answer.is_ok_and(|answer| answer.contains("network-liveness=down"))
    }

    /// Where Tor listens for SOCKS.
    pub(super) async fn socks(&mut self) -> io::Result<SocketAddr> {
        let answer = self.ask("GETINFO net/listeners/socks").await?;
        let address = answer.split('"').nth(1).and_then(|text| text.parse().ok());
        address.ok_or_else(|| io::ErrorKind::InvalidData.into())
    }

    /// Hands streams for the address of the key to `to`. Tor does not store the key, and
    /// the service ends with this connection.
    pub(super) async fn host(
        &mut self,
        key: &OnionKey,
        port: u16,
        to: SocketAddr,
    ) -> io::Result<()> {
        let key = Zeroizing::new(BASE64.encode(key.expanded().as_slice()));
        let command = format!("ADD_ONION ED25519-V3:{} Port={port},{to}", *key);
        self.ask(&Zeroizing::new(command)).await.map(drop)
    }

    /// Returns the lines of the answer without their codes.
    async fn ask(&mut self, command: &str) -> io::Result<String> {
        let line = Zeroizing::new(format!("{command}\r\n"));
        self.stream.write_all(line.as_bytes()).await?;
        self.stream.flush().await?;
        let mut answer = String::new();
        let mut limited = (&mut self.stream).take(MAX_ANSWER);
        loop {
            let mut line = String::new();
            if limited.read_line(&mut line).await? == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            // "250-more" and "250 last"; anything else is a refusal.
            let Some(text) = line.trim_end().strip_prefix("250") else {
                return Err(io::ErrorKind::PermissionDenied.into());
            };
            answer.push_str(text.get(1..).unwrap_or_default());
            answer.push('\n');
            if !text.starts_with(['-', '+']) {
                return Ok(answer);
            }
        }
    }
}
