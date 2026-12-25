use anyhow::Result;
use iroh::EndpointId;
use rusqlite::params;
use vodozemac::olm::{Session, SessionPickle};
use zeroize::Zeroizing;

use super::Account;
use super::locks::{protect, reveal};
use crate::keys::Key;

impl Account {
    pub(crate) fn session(&self, id: &EndpointId) -> Result<Session> {
        self.read_session(id, self.storage_key(id)?)
    }

    /// Readable while the chat is locked.
    pub(crate) fn session_id(&self, contact: &EndpointId) -> Result<String> {
        Ok(self.db.query_row(
            "SELECT id FROM session WHERE contact = ?1",
            [contact.as_bytes()],
            |r| r.get(0),
        )?)
    }

    pub(crate) fn save_session(&self, id: &EndpointId, session: &Session) -> Result<()> {
        self.write_session(id, session, self.storage_key(id)?)
    }

    pub(crate) fn read_session(&self, id: &EndpointId, chat_key: Option<&Key>) -> Result<Session> {
        let stored = self.db.query_row(
            "SELECT pickle FROM session WHERE contact = ?1",
            [id.as_bytes()],
            |r| r.get(0).map(Zeroizing::new),
        )?;
        let plain = reveal(chat_key, stored)?;
        let pickle = SessionPickle::from_encrypted(std::str::from_utf8(&plain)?, &self.pickle_key)?;
        Ok(Session::from_pickle(pickle))
    }

    pub(crate) fn write_session(
        &self,
        id: &EndpointId,
        session: &Session,
        chat_key: Option<&Key>,
    ) -> Result<()> {
        // This pickle opens without the chat password.
        let pickle = Zeroizing::new(session.pickle().encrypt(&self.pickle_key));
        self.db.execute(
            "INSERT OR REPLACE INTO session (contact, id, pickle) VALUES (?1, ?2, ?3)",
            params![
                id.as_bytes(),
                session.session_id(),
                *protect(chat_key, pickle.as_bytes())?
            ],
        )?;
        Ok(())
    }
}
