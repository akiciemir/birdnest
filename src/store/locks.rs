use anyhow::{Context, Result, ensure};
use iroh::EndpointId;
use zeroize::Zeroizing;

use super::Account;
use crate::keys::{Key, derive, seal, unseal};

impl Account {
    /// `false` is a wrong password. After an error the chat is as locked as before.
    pub fn unlock_chat(&mut self, id: &EndpointId, password: &str) -> Result<bool> {
        let Some(chat_key) = self.open_chat_key(id, password)? else {
            return Ok(false);
        };
        self.read_inbox(id, &chat_key)?;
        self.chat_keys.insert(*id, Box::new(chat_key));
        Ok(true)
    }

    pub fn lock_chat(&mut self, id: &EndpointId) {
        self.chat_keys.remove(id);
    }

    /// The key of an unlocked chat with a password.
    pub(crate) fn chat_key(&self, id: &EndpointId) -> Option<&Key> {
        self.chat_keys.get(id).map(Box::as_ref)
    }

    pub(crate) fn is_locked(&self, id: &EndpointId) -> bool {
        self.profile.mode.has_chat_passwords() && self.chat_key(id).is_none()
    }

    /// What protects a chat inside the database: nothing more in a Normal account,
    /// the chat key in the others. A locked chat is an error.
    pub(crate) fn storage_key(&self, id: &EndpointId) -> Result<Option<&Key>> {
        ensure!(!self.is_locked(id), "the chat is locked");
        Ok(self.chat_key(id))
    }

    /// `None` is a wrong password.
    fn open_chat_key(&self, id: &EndpointId, password: &str) -> Result<Option<Key>> {
        let (salt, sealed): (Vec<u8>, Vec<u8>) = self
            .db
            .query_row(
                "SELECT chat_salt, chat_key FROM contact WHERE id = ?1",
                [id.as_bytes()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .context("no such locked chat")?;
        let kek = derive(password, &salt, self.params)?;
        let Some(plain) = unseal(&kek, &sealed) else {
            return Ok(None);
        };
        let mut chat_key = Key::default();
        ensure!(plain.len() == chat_key.len(), "damaged chat key");
        chat_key.copy_from_slice(&plain);
        Ok(Some(chat_key))
    }
}

/// Prepares a record of a chat for the database. `None` is only for Normal accounts.
pub(crate) fn protect(chat_key: Option<&Key>, plain: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    Ok(Zeroizing::new(match chat_key {
        Some(key) => seal(key, plain)?,
        None => plain.to_vec(),
    }))
}

/// Undoes `protect`.
pub(crate) fn reveal(
    chat_key: Option<&Key>,
    stored: Zeroizing<Vec<u8>>,
) -> Result<Zeroizing<Vec<u8>>> {
    match chat_key {
        Some(key) => unseal(key, &stored).context("damaged record"),
        None => Ok(stored),
    }
}
