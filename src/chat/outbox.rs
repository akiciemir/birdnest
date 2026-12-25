use anyhow::Result;
use iroh::EndpointId;
use rusqlite::params;
use vodozemac::olm::Session;
use zeroize::Zeroizing;

use super::cipher::encrypt;
use super::{Frame, MessageId, State, new_id};
use crate::keys::Key;
use crate::store::{Account, reveal};

impl Account {
    /// Everything to send, oldest first. The peer may have these frames from now on.
    pub fn pending(&self, to: &EndpointId) -> Result<Vec<Frame>> {
        self.db.execute(
            "UPDATE outbox SET tried = 1 WHERE contact = ?1 AND tried = 0",
            [to.as_bytes()],
        )?;
        self.queued(to)
    }

    pub(super) fn queue(&self, to: &EndpointId, id: &MessageId, frame: &Frame) -> Result<()> {
        self.db.execute(
            "INSERT INTO outbox (contact, id, frame) VALUES (?1, ?2, ?3)",
            params![to.as_bytes(), id, postcard::to_allocvec(frame)?],
        )?;
        Ok(())
    }

    /// What waits to be sent, oldest first.
    pub(super) fn queued(&self, to: &EndpointId) -> Result<Vec<Frame>> {
        let mut query = self
            .db
            .prepare("SELECT frame FROM outbox WHERE contact = ?1 ORDER BY seq")?;
        let frames = query.query_map([to.as_bytes()], |r| r.get::<_, Vec<u8>>(0))?;
        frames
            .map(|frame| Ok(postcard::from_bytes(&frame?)?))
            .collect()
    }

    pub(super) fn queue_delete(&self, to: &EndpointId, target: &MessageId) -> Result<()> {
        let id = new_id()?;
        let target = *target;
        self.queue(to, &id, &Frame::Delete { id, target })
    }

    pub(super) fn queue_delete_chat(&self, to: &EndpointId) -> Result<()> {
        let id = new_id()?;
        self.queue(to, &id, &Frame::DeleteChat { id })
    }

    /// Encrypts the undelivered messages again for a new session, in place.
    /// The caller stores the session in the same transaction.
    pub(crate) fn renew_outbox(
        &self,
        contact: &EndpointId,
        session: &mut Session,
        chat_key: Option<&Key>,
    ) -> Result<()> {
        let waiting = self
            .db
            .prepare(
                "SELECT outbox.seq, message.id, message.body FROM outbox
                 JOIN message ON message.contact = outbox.contact AND message.id = outbox.id
                 WHERE outbox.contact = ?1 AND message.state = ?2 ORDER BY outbox.seq",
            )?
            .query_map(params![contact.as_bytes(), State::Waiting as u8], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get(1)?,
                    r.get(2).map(Zeroizing::new)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (seq, id, stored) in waiting {
            let frame = encrypt(session, id, &reveal(chat_key, stored)?)?;
            self.db.execute(
                "UPDATE outbox SET frame = ?1 WHERE seq = ?2",
                params![postcard::to_allocvec(&frame)?, seq],
            )?;
        }
        Ok(())
    }
}
