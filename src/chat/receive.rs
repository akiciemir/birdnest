use anyhow::{Context, Result};
use iroh::EndpointId;
use rusqlite::{OptionalExtension, params};
use vodozemac::olm::OlmMessage;

use super::cipher::{decrypt, pack};
use super::{Frame, MessageId, State};
use crate::keys::Key;
use crate::store::Account;

impl Account {
    /// Returns the acknowledgement to send back. `None` is a frame that needs none, was
    /// ignored, or has to come again once our DeleteChat is confirmed. An error means
    /// nothing was stored, so the sender has to try again.
    pub fn receive(&mut self, from: &EndpointId, frame: Frame) -> Result<Option<Frame>> {
        let removed: bool = self
            .db
            .query_row(
                "SELECT removed FROM contact WHERE id = ?1",
                [from.as_bytes()],
                |r| r.get(0),
            )
            .optional()?
            .context("unknown sender")?;
        let done = match frame {
            Frame::Ack { id } => {
                self.acknowledged(from, &id, removed)?;
                None
            }
            // The record ends once our own request is confirmed.
            Frame::DeleteChat { id } if removed => Some(id),
            _ if removed => None,
            Frame::Message {
                id,
                session,
                kind,
                body,
            } => self
                .take_message(from, &id, &session, kind, &body)?
                .then_some(id),
            Frame::Delete { id, target } => {
                let transaction = self.db.unchecked_transaction()?;
                self.erase(from, &target)?;
                transaction.commit()?;
                Some(id)
            }
            Frame::DeleteChat { id } => {
                self.chat_deleted(from, &id)?;
                Some(id)
            }
            Frame::Hello { .. } => None,
        };
        Ok(done.map(|id| Frame::Ack { id }))
    }

    /// Whether the message may be acknowledged.
    fn take_message(
        &self,
        from: &EndpointId,
        id: &MessageId,
        session: &str,
        kind: u8,
        body: &[u8],
    ) -> Result<bool> {
        if self.is_buried(from, id)? {
            self.ask_to_delete_again(from, id)?;
            return Ok(true);
        }
        if !self.is_stored(from, id)? && !self.store_message(from, id, session, kind, body)? {
            return Ok(false);
        }
        // Our DeleteChat removes what the peer shows as delivered. It has to arrive before
        // this acknowledgement, or the peer would lose a message that we keep.
        let deleting = |frame: &Frame| matches!(frame, Frame::DeleteChat { .. });
        Ok(!self.queued(from)?.iter().any(deleting))
    }

    /// `false` if it cannot be read.
    fn store_message(
        &self,
        from: &EndpointId,
        id: &MessageId,
        session: &str,
        kind: u8,
        body: &[u8],
    ) -> Result<bool> {
        // Pairing again makes the peer encrypt it for the session we have.
        if session != self.session_id(from)? {
            return Ok(false);
        }
        if self.is_locked(from) {
            if OlmMessage::from_parts(kind.into(), body).is_err() {
                return Ok(false);
            }
            self.db.execute(
                "INSERT INTO inbox (contact, id, kind, body) VALUES (?1, ?2, ?3, ?4)",
                params![from.as_bytes(), id, kind, body],
            )?;
            return Ok(true);
        }
        let mut session = self.session(from)?;
        let Some(plain) = decrypt(&mut session, kind, body) else {
            return Ok(false);
        };
        let transaction = self.db.unchecked_transaction()?;
        self.save_session(from, &session)?;
        self.add_message(from, id, State::Received, &plain, self.storage_key(from)?)?;
        transaction.commit()?;
        Ok(true)
    }

    /// For a message that was deleted here and arrives once more. The acknowledgement
    /// makes the peer show it as delivered, so the peer has to delete it too.
    fn ask_to_delete_again(&self, from: &EndpointId, id: &MessageId) -> Result<()> {
        let asked = |frame: &Frame| matches!(frame, Frame::Delete { target, .. } if target == id);
        if !self.queued(from)?.iter().any(asked) {
            self.queue_delete(from, id)?;
        }
        Ok(())
    }

    /// Our messages that wait to be sent stay: the peer did not see them when it
    /// deleted the chat. So does our own request to delete the chat, because the peer
    /// may have received a message from us after making this one.
    fn chat_deleted(&self, by: &EndpointId, id: &MessageId) -> Result<()> {
        // A repeated request must not take newer messages along.
        if self.is_buried(by, id)? {
            return Ok(());
        }
        let transaction = self.db.unchecked_transaction()?;
        self.db.execute(
            "DELETE FROM message WHERE contact = ?1 AND state != ?2",
            params![by.as_bytes(), State::Waiting as u8],
        )?;
        self.db
            .execute("DELETE FROM inbox WHERE contact = ?1", [by.as_bytes()])?;
        self.bury(by, id)?;
        transaction.commit()?;
        Ok(())
    }

    fn acknowledged(&mut self, by: &EndpointId, id: &MessageId, removed: bool) -> Result<()> {
        let queued: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM outbox WHERE contact = ?1 AND id = ?2)",
            params![by.as_bytes(), id],
            |r| r.get(0),
        )?;
        if !queued {
            return Ok(());
        }
        // The DeleteChat is all that a removed contact has left to acknowledge.
        if removed {
            return self.forget(by);
        }
        let transaction = self.db.unchecked_transaction()?;
        self.db.execute(
            "DELETE FROM outbox WHERE contact = ?1 AND id = ?2",
            params![by.as_bytes(), id],
        )?;
        self.db.execute(
            "UPDATE message SET state = ?3 WHERE contact = ?1 AND id = ?2 AND state = ?4",
            params![
                by.as_bytes(),
                id,
                State::Delivered as u8,
                State::Waiting as u8
            ],
        )?;
        transaction.commit()?;
        Ok(())
    }

    /// Decrypts what arrived while the chat was locked, in one transaction.
    pub(crate) fn read_inbox(&self, contact: &EndpointId, chat_key: &Key) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        let waiting = self
            .db
            .prepare("SELECT id, kind, body FROM inbox WHERE contact = ?1 ORDER BY seq")?
            .query_map([contact.as_bytes()], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, Vec<u8>>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        if waiting.is_empty() {
            return Ok(());
        }
        let key = Some(chat_key);
        let mut session = self.read_session(contact, key)?;
        for (id, kind, body) in waiting {
            // It may have been acknowledged, and then the peer will not send it again.
            let (state, plain) = match decrypt(&mut session, kind, &body) {
                Some(plain) => (State::Received, plain),
                None => (State::Unreadable, pack(0, false, "")?),
            };
            self.add_message(contact, &id, state, &plain, key)?;
        }
        self.db
            .execute("DELETE FROM inbox WHERE contact = ?1", [contact.as_bytes()])?;
        self.write_session(contact, &session, key)?;
        transaction.commit()?;
        Ok(())
    }
}
