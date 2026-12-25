mod cipher;
mod delete;
mod outbox;
mod receive;
#[cfg(test)]
mod tests;

use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, anyhow, ensure};
use cipher::{encrypt, pack, unpack};
use iroh::EndpointId;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::keys::Key;
use crate::store::{Account, Mode, protect, reveal};

pub type MessageId = [u8; 16];
pub const MAX_CHARS: usize = 16_000;

/// What two devices send each other.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Frame {
    Hello {
        version: u8,
        /// The sender keeps its presence to itself.
        hidden: bool,
        /// Where else the sender is reached: numbers of ways and an address on each.
        reach: Vec<(u8, Vec<u8>)>,
    },
    /// Id of the Olm session, Olm message type and encrypted body.
    Message {
        id: MessageId,
        session: String,
        kind: u8,
        body: Vec<u8>,
    },
    Delete {
        id: MessageId,
        target: MessageId,
    },
    DeleteChat {
        id: MessageId,
    },
    Ack {
        id: MessageId,
    },
}

/// The numbers are stored.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Received = 0,
    Waiting = 1,
    Delivered = 2,
    /// Arrived in a locked chat and could not be decrypted later.
    /// The text is empty and the time is 0.
    Unreadable = 3,
}

pub struct Message {
    pub id: MessageId,
    /// Empty for a received `once` message, see `Account::reveal`.
    pub text: String,
    /// Milliseconds since the Unix epoch, from the sender's clock.
    pub at: u64,
    pub state: State,
    /// Deleted on both sides when it is read.
    pub once: bool,
}

impl Account {
    pub fn send(&mut self, to: &EndpointId, text: &str) -> Result<MessageId> {
        ensure!(!text.trim().is_empty(), "the message is empty");
        ensure!(text.chars().count() <= MAX_CHARS, "the message is too long");
        ensure!(self.is_known(to)?, "no such contact");
        let mut session = self.session(to)?;
        let id = new_id()?;
        let plain = pack(now(), self.profile().mode == Mode::Secret, text)?;
        let frame = encrypt(&mut session, id, &plain)?;

        let transaction = self.db.unchecked_transaction()?;
        self.save_session(to, &session)?;
        self.add_message(to, &id, State::Waiting, &plain, self.storage_key(to)?)?;
        self.queue(to, &id, &frame)?;
        transaction.commit()?;
        Ok(id)
    }

    /// In the order they were written here or arrived. A locked chat is an error.
    pub fn messages(&self, with: &EndpointId) -> Result<Vec<Message>> {
        self.newest_messages(with, u32::MAX)
    }

    /// The last ones of `messages`, at most `count`.
    pub fn newest_messages(&self, with: &EndpointId, count: u32) -> Result<Vec<Message>> {
        let key = self.storage_key(with)?;
        let secret = self.profile().mode == Mode::Secret;
        let mut query = self.db.prepare(
            "SELECT id, state, body FROM (
                 SELECT seq, id, state, body FROM message
                 WHERE contact = ?1 ORDER BY seq DESC LIMIT ?2)
             ORDER BY seq",
        )?;
        let rows = query.query_map(params![with.as_bytes(), count], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2).map(Zeroizing::new)?))
        })?;
        rows.map(|row| {
            let (id, state, stored) = row?;
            let plain = reveal(key, stored)?;
            let (at, once, text) = unpack(&plain)?;
            let state = State::from_number(state)?;
            let received = state == State::Received;
            let once = once || (secret && received);
            let text = if once && received { "" } else { text };
            Ok(Message {
                id,
                text: text.to_owned(),
                at,
                state,
                once,
            })
        })
        .collect()
    }

    /// The text of a received `once` message, which is deleted on both sides with it.
    /// Nothing is returned if the deletion cannot be stored.
    pub fn reveal(&mut self, with: &EndpointId, id: MessageId) -> Result<Zeroizing<String>> {
        let stored = self
            .db
            .query_row(
                "SELECT body FROM message WHERE contact = ?1 AND id = ?2 AND state = ?3",
                params![with.as_bytes(), id, State::Received as u8],
                |r| r.get(0).map(Zeroizing::new),
            )
            .context("no such secret message")?;
        let plain = reveal(self.storage_key(with)?, stored)?;
        let (_, once, text) = unpack(&plain)?;
        ensure!(
            once || self.profile().mode == Mode::Secret,
            "no such secret message"
        );
        let text = Zeroizing::new(text.to_owned());
        self.delete_message(with, id)?;
        Ok(text)
    }

    /// Everyone to connect to: the contacts, and removed ones that still have to
    /// confirm the deletion.
    pub fn peers(&self) -> Result<Vec<EndpointId>> {
        let mut query = self.db.prepare("SELECT id FROM contact")?;
        let ids = query.query_map([], |r| r.get::<_, [u8; 32]>(0))?;
        ids.map(|id| EndpointId::from_bytes(&id?).map_err(|_| anyhow!("damaged contact")))
            .collect()
    }

    /// Messages still waiting in a locked chat stay unread.
    pub fn mark_read(&mut self, with: &EndpointId) -> Result<()> {
        self.db.execute(
            "UPDATE message SET unread = 0 WHERE contact = ?1 AND unread",
            [with.as_bytes()],
        )?;
        Ok(())
    }

    fn is_stored(&self, contact: &EndpointId, id: &MessageId) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (
                 SELECT 1 FROM message WHERE contact = ?1 AND id = ?2
                 UNION ALL SELECT 1 FROM inbox WHERE contact = ?1 AND id = ?2)",
            params![contact.as_bytes(), id],
            |r| r.get(0),
        )?)
    }

    fn add_message(
        &self,
        contact: &EndpointId,
        id: &MessageId,
        state: State,
        plain: &[u8],
        key: Option<&Key>,
    ) -> Result<()> {
        self.db.execute(
            "INSERT INTO message (contact, id, state, unread, body) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                contact.as_bytes(),
                id,
                state as u8,
                state != State::Waiting,
                *protect(key, plain)?
            ],
        )?;
        Ok(())
    }
}

impl State {
    fn from_number(number: u8) -> Result<State> {
        [
            State::Received,
            State::Waiting,
            State::Delivered,
            State::Unreadable,
        ]
        .into_iter()
        .find(|&state| state as u8 == number)
        .context("damaged message")
    }
}

fn new_id() -> Result<MessageId> {
    let mut id = MessageId::default();
    getrandom::fill(&mut id).map_err(|_| anyhow!("no random numbers"))?;
    Ok(id)
}

/// 0 if the clock is set before 1970.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.unwrap_or_default().as_millis() as u64
}
