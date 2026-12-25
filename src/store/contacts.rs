use anyhow::{Context, Result, anyhow, ensure};
use iroh::EndpointId;
use rusqlite::params;
use vodozemac::olm::Session;

use super::{Account, Contact, Mode};
use crate::chat::State;
use crate::keys::{Key, derive, long_enough, long_enough_secret, seal};

/// Salt and sealed chat key.
type SealedKey = ([u8; 16], Vec<u8>);

impl Account {
    /// Sorted by name, without the removed ones.
    pub fn contacts(&self) -> Result<Vec<Contact>> {
        // What waits in the inbox has not been read either.
        let mut query = self.db.prepare(
            "SELECT id, name,
                 (SELECT count(*) FROM message WHERE message.contact = contact.id AND unread)
                 + (SELECT count(*) FROM inbox WHERE inbox.contact = contact.id),
                 (SELECT count(*) FROM outbox
                     JOIN message ON message.contact = outbox.contact AND message.id = outbox.id
                     WHERE outbox.contact = contact.id AND message.state = ?1),
                 (SELECT coalesce(max(seq), 0) FROM message WHERE message.contact = contact.id),
                 hidden
             FROM contact WHERE removed = 0 ORDER BY name",
        )?;
        let rows = query.query_map([State::Waiting as u8], |r| {
            let id = r.get::<_, [u8; 32]>(0)?;
            Ok((id, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?))
        })?;
        rows.map(|row| {
            let (id, name, unread, waiting, newest, hidden) = row?;
            let id = EndpointId::from_bytes(&id).map_err(|_| anyhow!("damaged contact"))?;
            Ok(Contact {
                id,
                name,
                locked: self.is_locked(&id),
                hidden,
                unread,
                waiting,
                newest,
            })
        })
        .collect()
    }

    pub(crate) fn set_hidden(&mut self, id: &EndpointId, hidden: bool) -> Result<()> {
        self.db.execute(
            "UPDATE contact SET hidden = ?2 WHERE id = ?1 AND hidden != ?2",
            params![id.as_bytes(), hidden],
        )?;
        Ok(())
    }

    /// Adds or replaces the addresses of a contact on these ways. Others stay.
    pub fn set_reach(&mut self, id: &EndpointId, reach: &[(u8, Vec<u8>)]) -> Result<()> {
        let transaction = self.db.unchecked_transaction()?;
        for (way, address) in reach {
            transaction.execute(
                "INSERT OR REPLACE INTO reach (contact, way, address) VALUES (?1, ?2, ?3)",
                params![id.as_bytes(), way, address],
            )?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Where a contact is reached on a way, also one that was removed: it still has to
    /// learn of the deletion.
    pub(crate) fn reach(&self, id: &EndpointId, way: u8) -> Result<Option<Vec<u8>>> {
        let mut query = self
            .db
            .prepare("SELECT address FROM reach WHERE contact = ?1 AND way = ?2")?;
        let mut rows = query.query(params![id.as_bytes(), way])?;
        Ok(rows.next()?.map(|row| row.get(0)).transpose()?)
    }

    /// Adds a contact, or pairs again with one and keeps its messages.
    /// A new chat with a password takes its password here; an existing one needs the current
    /// password unless it is already unlocked. A removed contact of such an account starts over
    /// with a new password and loses what was sealed with the old one.
    /// Messages that were not delivered yet are encrypted again for the new session.
    pub fn put_contact(
        &mut self,
        id: EndpointId,
        name: &str,
        mut session: Session,
        chat_password: Option<&str>,
    ) -> Result<()> {
        let known = self.check_chat_password(&id, chat_password)?;
        if known {
            self.ensure_nothing_waiting(&id)?;
        }
        let (chat_key, sealed) = self.chat_key_for(&id, known, chat_password)?;

        let (salt, wrapped) = sealed.unzip();
        let transaction = self.db.unchecked_transaction()?;
        // A new chat key only comes for a new contact or a removed one.
        if wrapped.is_some() {
            for sql in [
                "DELETE FROM message WHERE contact = ?1",
                "DELETE FROM inbox WHERE contact = ?1",
            ] {
                transaction.execute(sql, [id.as_bytes()])?;
            }
        }
        transaction.execute(
            "INSERT INTO contact (id, name, chat_salt, chat_key) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET
                 name = excluded.name,
                 removed = 0,
                 chat_salt = coalesce(excluded.chat_salt, chat_salt),
                 chat_key = coalesce(excluded.chat_key, chat_key)",
            params![id.as_bytes(), name, salt, wrapped],
        )?;
        self.renew_outbox(&id, &mut session, chat_key.as_ref())?;
        self.write_session(&id, &session, chat_key.as_ref())?;
        transaction.execute(
            "UPDATE profile SET olm = ?1",
            [self.olm.pickle().encrypt(&self.pickle_key)],
        )?;
        transaction.commit()?;
        if let Some(chat_key) = chat_key {
            self.chat_keys.insert(id, Box::new(chat_key));
        }
        Ok(())
    }

    /// Fails if `put_contact` would not take this password. The right one unlocks the chat
    /// of a contact, so what waits for the old session can be read. Returns `is_known`.
    pub(crate) fn check_chat_password(
        &mut self,
        id: &EndpointId,
        password: Option<&str>,
    ) -> Result<bool> {
        ensure!(
            self.profile.mode.has_chat_passwords() || password.is_none(),
            "this account has no chat passwords"
        );
        let known = self.is_known(id)?;
        match password {
            Some(password) if known => {
                ensure!(self.unlock_chat(id, password)?, "wrong chat password");
            }
            Some(password) => self.check_new_chat_password(password)?,
            None => ensure!(!self.is_locked(id), "a chat password is needed"),
        }
        Ok(known)
    }

    fn check_new_chat_password(&self, password: &str) -> Result<()> {
        match self.profile.mode {
            Mode::Secret => long_enough_secret(password)?,
            Mode::Normal | Mode::Safe => long_enough(password)?,
        }
        Ok(())
    }

    /// Whether there is a contact that has not been removed.
    pub(crate) fn is_known(&self, id: &EndpointId) -> Result<bool> {
        Ok(self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM contact WHERE id = ?1 AND removed = 0)",
            [id.as_bytes()],
            |r| r.get(0),
        )?)
    }

    /// Messages still encrypted for the current session would be lost with it.
    fn ensure_nothing_waiting(&self, id: &EndpointId) -> Result<()> {
        let waiting: bool = self.db.query_row(
            "SELECT EXISTS (SELECT 1 FROM inbox WHERE contact = ?1)",
            [id.as_bytes()],
            |r| r.get(0),
        )?;
        ensure!(!waiting, "messages are still waiting for this chat");
        Ok(())
    }

    /// The chat key to use in `put_contact`, plus what to store for a new locked chat.
    fn chat_key_for(
        &self,
        id: &EndpointId,
        known: bool,
        password: Option<&str>,
    ) -> Result<(Option<Key>, Option<SealedKey>)> {
        let new_password = match password {
            Some(password) if !known => password,
            _ if !self.profile.mode.has_chat_passwords() => return Ok((None, None)),
            _ => {
                let open = self.chat_key(id).filter(|_| known);
                return Ok((
                    Some(open.context("a chat password is needed")?.clone()),
                    None,
                ));
            }
        };
        self.check_new_chat_password(new_password)?;
        let mut salt = [0; 16];
        let mut chat_key = Key::default();
        getrandom::fill(&mut salt).map_err(|_| anyhow!("no random numbers"))?;
        getrandom::fill(chat_key.as_mut_slice()).map_err(|_| anyhow!("no random numbers"))?;
        let kek = derive(new_password, &salt, self.params)?;
        let sealed = seal(&kek, chat_key.as_slice())?;
        Ok((Some(chat_key), Some((salt, sealed))))
    }
}
