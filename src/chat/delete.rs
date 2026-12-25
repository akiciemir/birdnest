use anyhow::{Result, ensure};
use iroh::EndpointId;
use rusqlite::params;

use super::MessageId;
use crate::store::Account;

impl Account {
    /// Deletes a message on both sides. The peer is not told about one that was never
    /// handed over for sending.
    pub fn delete_message(&mut self, with: &EndpointId, id: MessageId) -> Result<()> {
        ensure!(self.is_known(with)?, "no such contact");
        let unsent: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM outbox WHERE contact = ?1 AND id = ?2 AND tried = 0)",
            params![with.as_bytes(), id],
            |r| r.get(0),
        )?;
        let transaction = self.db.unchecked_transaction()?;
        if !self.erase(with, &id)? {
            // The peer was faster.
            return Ok(());
        }
        if !unsent {
            self.queue_delete(with, &id)?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Deletes the whole conversation on both sides and keeps the contact.
    pub fn delete_chat(&mut self, with: &EndpointId) -> Result<()> {
        ensure!(self.is_known(with)?, "no such contact");
        let transaction = self.db.unchecked_transaction()?;
        // Copies whose acknowledgement got lost can still arrive.
        self.db.execute(
            "INSERT OR IGNORE INTO tombstone (contact, id)
             SELECT contact, id FROM message WHERE contact = ?1
             UNION SELECT contact, id FROM inbox WHERE contact = ?1",
            [with.as_bytes()],
        )?;
        self.clear_chat(with)?;
        self.queue_delete_chat(with)?;
        transaction.commit()?;
        Ok(())
    }

    /// Deletes the conversation and the contact. A blank record stays until the peer
    /// has confirmed the deletion.
    pub fn remove_contact(&mut self, id: &EndpointId) -> Result<()> {
        ensure!(self.is_known(id)?, "no such contact");
        let transaction = self.db.unchecked_transaction()?;
        self.clear_chat(id)?;
        self.queue_delete_chat(id)?;
        for sql in [
            "DELETE FROM session WHERE contact = ?1",
            "DELETE FROM tombstone WHERE contact = ?1",
            "UPDATE contact SET removed = 1, name = '', chat_salt = NULL, chat_key = NULL
             WHERE id = ?1",
        ] {
            self.db.execute(sql, [id.as_bytes()])?;
        }
        transaction.commit()?;
        self.lock_chat(id);
        Ok(())
    }

    /// Ends the record of a removed contact. Any other contact stays as it is.
    pub(crate) fn forget(&mut self, id: &EndpointId) -> Result<()> {
        let ended = self.db.execute(
            "DELETE FROM contact WHERE id = ?1 AND removed = 1",
            [id.as_bytes()],
        )?;
        if ended > 0 {
            self.lock_chat(id);
        }
        Ok(())
    }

    pub(super) fn is_buried(&self, contact: &EndpointId, id: &MessageId) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM tombstone WHERE contact = ?1 AND id = ?2)",
            params![contact.as_bytes(), id],
            |r| r.get(0),
        )?)
    }

    /// Removes a message wherever it is and remembers its id. `false` if it was nowhere.
    pub(super) fn erase(&self, contact: &EndpointId, id: &MessageId) -> Result<bool> {
        let mut found = 0;
        for sql in [
            "DELETE FROM message WHERE contact = ?1 AND id = ?2",
            "DELETE FROM inbox WHERE contact = ?1 AND id = ?2",
            "DELETE FROM outbox WHERE contact = ?1 AND id = ?2",
        ] {
            found += self.db.execute(sql, params![contact.as_bytes(), id])?;
        }
        self.bury(contact, id)?;
        Ok(found > 0)
    }

    /// Remembers an id, so nothing that carries it is taken again.
    pub(super) fn bury(&self, contact: &EndpointId, id: &MessageId) -> Result<()> {
        self.db.execute(
            "INSERT OR IGNORE INTO tombstone (contact, id) VALUES (?1, ?2)",
            params![contact.as_bytes(), id],
        )?;
        Ok(())
    }

    fn clear_chat(&self, contact: &EndpointId) -> Result<()> {
        for sql in [
            "DELETE FROM message WHERE contact = ?1",
            "DELETE FROM inbox WHERE contact = ?1",
            "DELETE FROM outbox WHERE contact = ?1",
        ] {
            self.db.execute(sql, [contact.as_bytes()])?;
        }
        Ok(())
    }
}
