use std::time::Duration;

use iroh::endpoint::{Connection, RecvStream, SendStream, VarInt};
use iroh::{Endpoint, EndpointId};
use tokio::time;

use super::{PAIR_ALPN, Step, clean};
use crate::net::{BAD_FRAME, PATIENCE, encode, next_frame};

const MAX_STEP: usize = 1024;

/// One connection for pairing. Dropping it closes it.
pub(super) struct Line {
    pub(super) connection: Connection,
    pub(super) send: SendStream,
    pub(super) recv: RecvStream,
    pub(super) inbox: Vec<u8>,
    /// For answers that need no user.
    pub(super) patience: Duration,
}

impl Line {
    pub(super) async fn call(
        endpoint: &Endpoint,
        peer: EndpointId,
        first: &Step,
    ) -> Result<Line, VarInt> {
        let connection = endpoint.connect(peer, PAIR_ALPN).await;
        Line::open(connection.map_err(|_| BAD_FRAME)?, first, PATIENCE).await
    }

    pub(super) async fn open(
        connection: Connection,
        first: &Step,
        patience: Duration,
    ) -> Result<Line, VarInt> {
        let (send, recv) = connection.open_bi().await.map_err(|_| BAD_FRAME)?;
        let mut line = Line {
            connection,
            send,
            recv,
            inbox: Vec::new(),
            patience,
        };
        line.say(first).await?;
        Ok(line)
    }

    pub(super) async fn say(&mut self, step: &Step) -> Result<(), VarInt> {
        let bytes = encode(step)?;
        self.send.write_all(&bytes).await.map_err(|_| BAD_FRAME)
    }

    /// Waits as long as the connection lives.
    pub(super) async fn hear(&mut self) -> Result<Step, VarInt> {
        next_frame(&mut self.recv, &mut self.inbox, MAX_STEP).await
    }

    pub(super) async fn hear_soon(&mut self) -> Result<Step, VarInt> {
        soon(self.patience, self.hear()).await
    }

    pub(super) async fn hear_name(&mut self) -> Result<String, VarInt> {
        match self.hear_soon().await? {
            Step::Name(name) => clean(&name).ok_or(BAD_FRAME),
            _ => Err(BAD_FRAME),
        }
    }

    pub(super) async fn hear_key(&mut self) -> Result<[u8; 32], VarInt> {
        match self.hear_soon().await? {
            Step::Key(key) => Ok(key),
            _ => Err(BAD_FRAME),
        }
    }
}

pub(super) async fn soon<T>(
    patience: Duration,
    work: impl Future<Output = Result<T, VarInt>>,
) -> Result<T, VarInt> {
    time::timeout(patience, work)
        .await
        .unwrap_or(Err(BAD_FRAME))
}
