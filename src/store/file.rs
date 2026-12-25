use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::{fs, io};

use anyhow::{Context, Result, anyhow};
use rusqlite::{Connection, OpenFlags};
use zeroize::Zeroizing;

use crate::keys::Key;

const ACCOUNTS: u8 = 4;
pub(super) const VERSION: i64 = 1;

pub(super) const SCHEMA: &str = "
CREATE TABLE profile (
    one INTEGER PRIMARY KEY CHECK (one = 1),
    name TEXT NOT NULL,
    mode INTEGER NOT NULL,
    secret BLOB NOT NULL,
    olm TEXT NOT NULL,
    m_kib INTEGER NOT NULL,
    t INTEGER NOT NULL,
    p INTEGER NOT NULL
);
CREATE TABLE contact (
    id BLOB PRIMARY KEY,
    name TEXT NOT NULL,
    removed INTEGER NOT NULL DEFAULT 0,
    chat_salt BLOB,
    chat_key BLOB,
    hidden INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE session (
    contact BLOB PRIMARY KEY REFERENCES contact(id) ON DELETE CASCADE,
    id TEXT NOT NULL,
    pickle BLOB NOT NULL
);
CREATE TABLE reach (
    contact BLOB NOT NULL REFERENCES contact(id) ON DELETE CASCADE,
    way INTEGER NOT NULL,
    address BLOB NOT NULL,
    PRIMARY KEY (contact, way)
);
CREATE TABLE message (
    seq INTEGER PRIMARY KEY,
    contact BLOB NOT NULL REFERENCES contact(id) ON DELETE CASCADE,
    id BLOB NOT NULL,
    state INTEGER NOT NULL,
    unread INTEGER NOT NULL,
    body BLOB NOT NULL,
    UNIQUE (contact, id)
);
CREATE INDEX unread ON message (contact) WHERE unread;
CREATE TABLE inbox (
    seq INTEGER PRIMARY KEY,
    contact BLOB NOT NULL REFERENCES contact(id) ON DELETE CASCADE,
    id BLOB NOT NULL,
    kind INTEGER NOT NULL,
    body BLOB NOT NULL,
    UNIQUE (contact, id)
);
CREATE TABLE outbox (
    seq INTEGER PRIMARY KEY,
    contact BLOB NOT NULL REFERENCES contact(id) ON DELETE CASCADE,
    id BLOB NOT NULL,
    frame BLOB NOT NULL,
    tried INTEGER NOT NULL DEFAULT 0,
    UNIQUE (contact, id)
);
CREATE TABLE tombstone (
    contact BLOB NOT NULL REFERENCES contact(id) ON DELETE CASCADE,
    id BLOB NOT NULL,
    PRIMARY KEY (contact, id)
);
PRAGMA user_version = 1;
";

/// Also `true` if it cannot be told.
pub fn has_accounts(dir: &Path) -> bool {
    (0..ACCOUNTS).any(|index| !matches!(database(dir, index).try_exists(), Ok(false)))
}

/// The first of the four places without a database.
pub fn free_index(dir: &Path) -> Option<u8> {
    (0..ACCOUNTS).find(|&index| matches!(database(dir, index).try_exists(), Ok(false)))
}

pub(super) fn database(dir: &Path, index: u8) -> PathBuf {
    assert!(index < ACCOUNTS, "account index must be 0..=3");
    dir.join(format!("{}.db", index + 1))
}

/// Schema, profile and version commit together, so an empty database is a `create` that never finished.
pub(super) fn is_empty(db: &Connection) -> Result<bool> {
    let tables: i64 = db.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))?;
    Ok(tables == 0)
}

pub(super) fn remove_database(path: &Path) -> io::Result<()> {
    fs::remove_file(path)?;
    match fs::remove_file(path.with_extension("db-journal")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Opens an existing file; it never creates one.
pub(super) fn connect(path: &Path, key: &Key) -> Result<Connection> {
    let flags = OpenFlags::default().difference(OpenFlags::SQLITE_OPEN_CREATE);
    let db = Connection::open_with_flags(path, flags)
        .map_err(|_| anyhow!("cannot open the database"))?;
    // SQLCipher prints to stderr on a wrong key otherwise.
    db.pragma_update(None, "cipher_log_level", "NONE")?;
    let mut raw = Zeroizing::new(String::with_capacity(3 + 2 * key.len()));
    raw.push_str("x'");
    for byte in key.iter() {
        write!(raw, "{byte:02x}")?;
    }
    raw.push('\'');
    // The error would quote the statement, key included.
    db.pragma_update(None, "key", raw.as_str())
        .map_err(|_| anyhow!("cannot set the database key"))?;
    for (name, value) in [
        ("secure_delete", "ON"),
        ("temp_store", "MEMORY"),
        ("foreign_keys", "ON"),
    ] {
        db.pragma_update(None, name, value)
            .context("wrong key or damaged database")?;
    }
    Ok(db)
}
