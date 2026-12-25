mod file;
pub mod hello;
mod password;
mod seal;
#[cfg(test)]
mod tests;
mod wipe;
mod words;

use std::{fmt, io};

use zeroize::Zeroizing;

pub use file::{KeyFile, Opened};
pub(crate) use password::{checked, long_enough, long_enough_secret, same};
pub use password::{derive, too_similar};
pub use seal::{seal, unseal};
pub use wipe::{finish_wipe, wipe};
pub(crate) use words::are_words;
pub use words::{check_number, identity, new_words};

const ACCOUNTS: u8 = 4;
const KEY_FILE: &str = "keys.bin";
const DOOMED: &str = "keys.wipe";
const TEMP: &str = "keys.tmp";
/// Tor keeps its files here. The name says whose it is, because a wipe takes all of it.
pub const TOR_FOLDER: &str = "birdnest-tor";
const DATABASES: [&str; ACCOUNTS as usize] = ["1.db", "2.db", "3.db", "4.db"];

/// Everything else BirdNest writes. A wipe never touches a name outside these lists.
const OTHER_FILES: [&str; 17] = [
    "1.db-journal",
    "1.db-wal",
    "1.db-shm",
    "2.db-journal",
    "2.db-wal",
    "2.db-shm",
    "3.db-journal",
    "3.db-wal",
    "3.db-shm",
    "4.db-journal",
    "4.db-wal",
    "4.db-shm",
    "1.hello",
    "2.hello",
    "3.hello",
    "4.hello",
    "settings.json",
];

pub type Key = Zeroizing<[u8; 32]>;

#[derive(Clone, Copy)]
pub struct KdfParams {
    pub m_kib: u32,
    pub t: u32,
    pub p: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        KdfParams {
            m_kib: 64 * 1024,
            t: 3,
            p: 1,
        }
    }
}

#[derive(Debug)]
pub enum KeyError {
    Io(io::Error),
    TooShort,
    Taken,
    TooSimilar,
    Damaged,
    /// Databases are there but the key file is not.
    Missing,
    BadWords,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for KeyError {}

impl From<io::Error> for KeyError {
    fn from(e: io::Error) -> Self {
        KeyError::Io(e)
    }
}
