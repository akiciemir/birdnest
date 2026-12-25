use std::fs;
use std::io::{self, Write};
use std::path::Path;

use super::password::{checked, derive, long_enough};
use super::seal::{NONCE, fill, random_key, seal_with, unseal_with};
use super::{ACCOUNTS, DATABASES, DOOMED, KEY_FILE, KdfParams, Key, KeyError, TEMP};

const MAGIC: &[u8; 4] = b"BNST";
const FORMAT: u8 = 1;
/// magic, version, m, t, p, salt
const HEADER: usize = 4 + 1 + 12 + 16;
/// nonce, 32-byte key, tag
const SLOT: usize = NONCE + 32 + 16;
const WIPE: u8 = ACCOUNTS;
const SLOTS: usize = ACCOUNTS as usize + 1;

pub enum Opened {
    Account { index: u8, key: Key },
    Wipe,
}

pub struct KeyFile {
    params: KdfParams,
    salt: [u8; 16],
    slots: [[u8; SLOT]; SLOTS],
}

impl KeyFile {
    pub fn new(params: KdfParams) -> Result<KeyFile, KeyError> {
        let mut slots = [[0; SLOT]; SLOTS];
        for slot in &mut slots {
            fill(slot)?;
        }
        let mut salt = [0; 16];
        fill(&mut salt)?;
        Ok(KeyFile {
            params: checked(params)?,
            salt,
            slots,
        })
    }

    /// `None` on a first run or after a wipe.
    pub fn load(dir: &Path) -> Result<Option<KeyFile>, KeyError> {
        let bytes = match fs::read(dir.join(KEY_FILE)) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                if !dir.join(DOOMED).try_exists()? {
                    for name in DATABASES {
                        if dir.join(name).try_exists()? {
                            return Err(KeyError::Missing);
                        }
                    }
                }
                return Ok(None);
            }
            Err(e) => return Err(e.into()),
        };
        if bytes.len() != HEADER + SLOTS * SLOT || &bytes[..4] != MAGIC || bytes[4] != FORMAT {
            return Err(KeyError::Damaged);
        }
        let number = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let params = checked(KdfParams {
            m_kib: number(5),
            t: number(9),
            p: number(13),
        })?;
        let mut slots = [[0; SLOT]; SLOTS];
        slots.copy_from_slice(bytes[HEADER..].as_chunks::<SLOT>().0);
        Ok(Some(KeyFile {
            params,
            salt: bytes[17..HEADER].try_into().unwrap(),
            slots,
        }))
    }

    pub fn save(&self, dir: &Path) -> Result<(), KeyError> {
        let mut bytes = self.header().to_vec();
        bytes.extend_from_slice(self.slots.as_flattened());
        fs::create_dir_all(dir)?;
        Ok(write_file(dir, KEY_FILE, &bytes)?)
    }

    /// `Ok(None)` is a wrong password; an error means it could not be checked.
    pub fn open(&self, password: &str) -> Result<Option<Opened>, KeyError> {
        let kek = derive(password, &self.salt, self.params)?;
        Ok(self.find(&kek))
    }

    /// Creates a fresh account key in the slot.
    ///
    /// # Panics
    /// If `index` is above 3.
    pub fn set_account(&mut self, index: u8, password: &str) -> Result<Key, KeyError> {
        assert!(index < ACCOUNTS, "account index must be 0..=3");
        let key = random_key()?;
        self.put(index, &key, password)?;
        Ok(key)
    }

    /// Seals an existing account key under a new password.
    ///
    /// # Panics
    /// If `index` is above 3.
    pub fn change_account(&mut self, index: u8, key: &Key, password: &str) -> Result<(), KeyError> {
        assert!(index < ACCOUNTS, "account index must be 0..=3");
        self.put(index, key, password)
    }

    pub fn set_wipe(&mut self, password: &str) -> Result<(), KeyError> {
        let filler = random_key()?;
        self.put(WIPE, &filler, password)
    }

    fn put(&mut self, index: u8, key: &Key, password: &str) -> Result<(), KeyError> {
        long_enough(password)?;
        let kek = derive(password, &self.salt, self.params)?;
        if self.find(&kek).is_some() {
            return Err(KeyError::Taken);
        }
        let sealed = seal_with(&kek, key.as_slice(), &self.aad(index))?;
        self.slots[usize::from(index)].copy_from_slice(&sealed);
        Ok(())
    }

    /// Tries every slot, so the time taken does not tell which one matched.
    fn find(&self, kek: &Key) -> Option<Opened> {
        let mut found = None;
        for (index, slot) in (0..).zip(&self.slots) {
            let Some(plain) = unseal_with(kek, slot, &self.aad(index)) else {
                continue;
            };
            found = if index == WIPE {
                Some(Opened::Wipe)
            } else {
                let mut key = Key::default();
                key.copy_from_slice(&plain);
                Some(Opened::Account { index, key })
            };
        }
        found
    }

    fn header(&self) -> [u8; HEADER] {
        let mut header = [0; HEADER];
        header[..4].copy_from_slice(MAGIC);
        header[4] = FORMAT;
        header[5..9].copy_from_slice(&self.params.m_kib.to_le_bytes());
        header[9..13].copy_from_slice(&self.params.t.to_le_bytes());
        header[13..17].copy_from_slice(&self.params.p.to_le_bytes());
        header[17..].copy_from_slice(&self.salt);
        header
    }

    /// Binds a slot to the header and its position, so slots cannot be swapped.
    fn aad(&self, index: u8) -> [u8; HEADER + 1] {
        let mut aad = [index; HEADER + 1];
        aad[..HEADER].copy_from_slice(&self.header());
        aad
    }
}

/// Either the old content stays or the new one is there, whatever happens in between.
pub(super) fn write_file(dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    let temp = dir.join(TEMP);
    let mut file = fs::File::create(&temp)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temp, dir.join(name))
}
