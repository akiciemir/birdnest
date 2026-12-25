mod contacts;
mod file;
mod locks;
mod session;
#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::path::Path;

use anyhow::{Context, Result, ensure};
use file::{SCHEMA, VERSION, connect, database, is_empty, remove_database};
use iroh::{EndpointId, SecretKey};
use rusqlite::{Connection, params};
use vodozemac::olm::{Account as OlmAccount, AccountPickle};
use zeroize::Zeroizing;

use crate::keys::{KdfParams, Key, checked};

pub use file::{free_index, has_accounts};
pub(crate) use locks::{protect, reveal};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal = 0,
    Safe = 1,
    Secret = 2,
}

impl Mode {
    pub fn has_chat_passwords(self) -> bool {
        self != Mode::Normal
    }

    fn from_number(number: u8) -> Result<Mode> {
        [Mode::Normal, Mode::Safe, Mode::Secret]
            .into_iter()
            .find(|&mode| mode as u8 == number)
            .context("unknown account mode")
    }
}

pub struct Profile {
    pub name: String,
    pub mode: Mode,
}

pub struct Contact {
    pub id: EndpointId,
    pub name: String,
    pub locked: bool,
    /// The contact says it keeps its presence to itself.
    pub hidden: bool,
    pub unread: u32,
    /// Messages of ours that have not been delivered yet.
    pub waiting: u32,
    /// Grows with every message of any chat. 0 without messages.
    pub newest: i64,
}

pub struct Account {
    pub(crate) db: Connection,
    profile: Profile,
    secret: SecretKey,
    olm: OlmAccount,
    /// The account key, reused for the pickle format.
    pickle_key: Key,
    /// Cost of the chat passwords.
    params: KdfParams,
    /// Boxed, so that no copy of a key stays behind in the table.
    chat_keys: HashMap<EndpointId, Box<Key>>,
}

impl Account {
    /// # Panics
    /// If `index` is above 3.
    pub fn create(
        dir: &Path,
        index: u8,
        key: &Key,
        secret: &SecretKey,
        profile: Profile,
        params: KdfParams,
    ) -> Result<Account> {
        let path = database(dir, index);
        checked(params)?;
        fs::create_dir_all(dir)?;
        // Claims the name, so an existing account is never written over.
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .context("cannot create the database")?;
        let account = Account::fill(&path, key, secret, profile, params);
        if account.is_err() {
            let _ = remove_database(&path);
        }
        account
    }

    fn fill(
        path: &Path,
        key: &Key,
        secret: &SecretKey,
        profile: Profile,
        params: KdfParams,
    ) -> Result<Account> {
        let db = connect(path, key)?;
        let olm = OlmAccount::new();
        let transaction = db.unchecked_transaction()?;
        transaction.execute_batch(SCHEMA)?;
        transaction.execute(
            "INSERT INTO profile VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                profile.name,
                profile.mode as u8,
                Zeroizing::new(secret.to_bytes()).as_slice(),
                olm.pickle().encrypt(key),
                params.m_kib,
                params.t,
                params.p,
            ],
        )?;
        transaction.commit()?;
        Ok(Account {
            db,
            profile,
            secret: secret.clone(),
            olm,
            pickle_key: key.clone(),
            params,
            chat_keys: HashMap::new(),
        })
    }

    /// `None` means there is no such account file. One whose creation never finished
    /// is removed first and counts as missing.
    ///
    /// # Panics
    /// If `index` is above 3.
    pub fn open(dir: &Path, index: u8, key: &Key) -> Result<Option<Account>> {
        let path = database(dir, index);
        if !path.try_exists()? {
            return Ok(None);
        }
        let db = connect(&path, key)?;
        let version: i64 = db
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .context("wrong key or damaged database")?;
        if version == 0 && is_empty(&db)? {
            drop(db);
            remove_database(&path)?;
            return Ok(None);
        }
        ensure!(version == VERSION, "unknown database version");
        let (name, mode, secret, olm, params) = db.query_row(
            "SELECT name, mode, secret, olm, m_kib, t, p FROM profile",
            [],
            |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, u8>(1)?,
                    Zeroizing::new(r.get::<_, [u8; 32]>(2)?),
                    r.get::<_, String>(3)?,
                    KdfParams {
                        m_kib: r.get(4)?,
                        t: r.get(5)?,
                        p: r.get(6)?,
                    },
                ))
            },
        )?;
        checked(params)?;
        Ok(Some(Account {
            db,
            profile: Profile {
                name,
                mode: Mode::from_number(mode)?,
            },
            secret: SecretKey::from_bytes(&secret),
            olm: OlmAccount::from_pickle(AccountPickle::from_encrypted(&olm, key)?),
            pickle_key: key.clone(),
            params,
            chat_keys: HashMap::new(),
        }))
    }

    pub fn profile(&self) -> &Profile {
        &self.profile
    }

    pub fn secret_key(&self) -> SecretKey {
        self.secret.clone()
    }

    pub(crate) fn olm(&self) -> &OlmAccount {
        &self.olm
    }

    /// To make a one-time key that is kept only if the pairing succeeds.
    pub(crate) fn olm_copy(&self) -> OlmAccount {
        OlmAccount::from_pickle(self.olm.pickle())
    }

    /// Takes a copy back after its one-time key was used. `put_contact` stores it.
    pub(crate) fn replace_olm(&mut self, olm: OlmAccount) {
        self.olm = olm;
    }
}
