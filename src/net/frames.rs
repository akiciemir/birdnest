use std::collections::{HashSet, VecDeque};

use anyhow::Result;
use iroh::EndpointId;
use iroh::endpoint::{RecvStream, VarInt};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::{BAD_FRAME, FAILED, NOT_READING};
use crate::chat::{Frame, MessageId};
use crate::store::Account;

pub(super) const MAX_FRAME: usize = 256 * 1024;
/// Unsent answers, about 23,000 acknowledgements.
pub(super) const MAX_ANSWERS: usize = 512 * 1024;

/// Everything goes out in the order it was put here.
#[derive(Default)]
pub(super) struct Outgoing {
    pub(super) bytes: VecDeque<u8>,
    /// How many of the last bytes are answers.
    pub(super) answers: usize,
    /// Ids of the pending frames this connection already carries.
    pub(super) written: HashSet<MessageId>,
    /// There may be pending frames it does not carry yet.
    pub(super) stale: bool,
}

impl Outgoing {
    pub(super) fn put(&mut self, frame: &Frame) -> Result<(), VarInt> {
        self.bytes.extend(encode(frame)?);
        Ok(())
    }

    /// Reading goes on while the peer takes nothing, so this needs a limit.
    pub(super) fn answer(&mut self, frame: &Frame) -> Result<(), VarInt> {
        let before = self.bytes.len();
        self.put(frame)?;
        self.answers += self.bytes.len() - before;
        if self.answers > MAX_ANSWERS {
            return Err(NOT_READING);
        }
        Ok(())
    }

    pub(super) fn sent(&mut self, count: usize) {
        self.bytes.drain(..count);
        self.answers = self.answers.min(self.bytes.len());
    }

    /// Only for when everything else has been sent. However often the peer asks for all of
    /// it, there is never more than one copy here.
    pub(super) fn put_pending(&mut self, account: &Account, to: &EndpointId) -> Result<(), VarInt> {
        self.stale = false;
        for frame in account.pending(to).map_err(|_| FAILED)? {
            if let Frame::Message { id, .. } | Frame::Delete { id, .. } | Frame::DeleteChat { id } =
                &frame
                && self.written.insert(*id)
            {
                self.put(&frame)?;
            }
        }
        Ok(())
    }
}

pub(crate) fn encode(frame: &impl Serialize) -> Result<Vec<u8>, VarInt> {
    let body = postcard::to_allocvec(frame).map_err(|_| FAILED)?;
    Ok([&(body.len() as u32).to_le_bytes(), &body[..]].concat())
}

/// Can be cancelled: what has arrived stays in `inbox`.
pub(crate) async fn next_frame<T: DeserializeOwned>(
    recv: &mut RecvStream,
    inbox: &mut Vec<u8>,
    limit: usize,
) -> Result<T, VarInt> {
    loop {
        if let Some(frame) = take_frame(inbox, limit)? {
            return Ok(frame);
        }
        match recv.read_chunk(limit).await {
            Ok(Some(bytes)) => inbox.extend_from_slice(&bytes),
            _ => return Err(BAD_FRAME),
        }
    }
}

/// `None` if the first frame is not complete.
fn take_frame<T: DeserializeOwned>(inbox: &mut Vec<u8>, limit: usize) -> Result<Option<T>, VarInt> {
    let Some((length, rest)) = inbox.split_first_chunk() else {
        return Ok(None);
    };
    let length = u32::from_le_bytes(*length) as usize;
    if length > limit {
        return Err(BAD_FRAME);
    }
    let Some(body) = rest.get(..length) else {
        return Ok(None);
    };
    let frame = postcard::from_bytes(body).map_err(|_| BAD_FRAME)?;
    inbox.drain(..4 + length);
    Ok(Some(frame))
}

#[cfg(test)]
mod tests;
