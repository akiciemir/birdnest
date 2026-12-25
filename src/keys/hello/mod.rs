#[cfg(test)]
mod tests;
mod windows;

use std::path::Path;
use std::{fs, io};

use hkdf::Hkdf;
use iroh::SecretKey;
use sha2::Sha256;
use zeroize::Zeroizing;

use super::file::write_file;
use super::seal::{fill, random_key, seal, unseal};
use super::{Key, KeyError, identity};

pub use windows::WindowsHello;

const MAGIC: &[u8; 4] = b"BNHL";
const FORMAT: u8 = 1;
const QUESTION: usize = 32;
const NAME: usize = 16;
/// Nonce, key and tag.
const SEALED: usize = 24 + 32 + 16;
const LENGTH: usize = MAGIC.len() + 1 + NAME + QUESTION + 2 * SEALED;

/// Why Windows Hello gave no signature.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelloError {
    /// The user closed the window or was not recognized.
    Refused,
    /// The key is gone or another one. That happens when the PIN is reset.
    Gone,
    /// Not set up on this computer, or it does not work right now.
    Unavailable,
}

/// Windows Hello, or something that stands in for it. The calls wait for the user.
pub trait Hello: Send + Sync {
    /// Whether the user has set it up.
    fn is_ready(&self) -> bool;
    fn create(&self, name: &str) -> Result<(), HelloError>;
    /// The same question has to give the same answer each time.
    fn sign(&self, name: &str, question: &[u8]) -> Result<Zeroizing<Vec<u8>>, HelloError>;
    fn forget(&self, name: &str);
}

#[derive(Debug)]
pub enum GuardError {
    Hello(HelloError),
    /// Windows Hello signed the same question in two ways, so nothing could ever be opened.
    Unsteady,
    Key(KeyError),
}

impl From<HelloError> for GuardError {
    fn from(error: HelloError) -> Self {
        GuardError::Hello(error)
    }
}

impl From<KeyError> for GuardError {
    fn from(error: KeyError) -> Self {
        GuardError::Key(error)
    }
}

/// What an account of the Secret mode needs besides its password: the other half of its
/// key, sealed twice. Kept beside the database; nothing here helps without Windows Hello
/// or the recovery sheet.
pub struct Guard {
    name: [u8; NAME],
    question: [u8; QUESTION],
    /// Opens with the answer of Windows Hello to the question.
    half: [u8; SEALED],
    /// Opens with the recovery sheet.
    backup: [u8; SEALED],
}

/// Together with the key of the slot it makes the key for the database.
pub struct Half(Key);

impl Half {
    /// Neither the password nor Windows Hello is enough alone.
    pub fn join(&self, slot_key: &Key) -> Result<Key, KeyError> {
        let both = Zeroizing::new([slot_key.as_slice(), self.0.as_slice()].concat());
        derive(&both, &[], b"birdnest secret account v1")
    }

    fn unseal(key: &Key, sealed: &[u8]) -> Option<Half> {
        let plain = unseal(key, sealed)?;
        let mut half = Key::default();
        half.copy_from_slice(plain.get(..32)?);
        Some(Half(half))
    }
}

impl Guard {
    /// Asks the user twice. Returns the key for the database. Nothing is written yet.
    pub fn new(
        hello: &dyn Hello,
        slot_key: &Key,
        identity: &SecretKey,
    ) -> Result<(Guard, Key), GuardError> {
        let half = Half(random_key().map_err(KeyError::Io)?);
        let mut backup = [0; SEALED];
        backup.copy_from_slice(&seal(&backup_key(identity)?, half.0.as_slice())?);
        let guard = Guard::bind(hello, &half, backup)?;
        Ok((guard, half.join(slot_key)?))
    }

    /// With a new key of Windows Hello in place of a lost one. Asks the user twice.
    pub fn renew(&self, hello: &dyn Hello, half: &Half) -> Result<Guard, GuardError> {
        Guard::bind(hello, half, self.backup)
    }

    fn bind(hello: &dyn Hello, half: &Half, backup: [u8; SEALED]) -> Result<Guard, GuardError> {
        let mut guard = Guard {
            name: [0; NAME],
            question: [0; QUESTION],
            half: [0; SEALED],
            backup,
        };
        fill(&mut guard.name).map_err(KeyError::Io)?;
        fill(&mut guard.question).map_err(KeyError::Io)?;
        let name = guard.name();
        hello.create(&name)?;
        let answer = guard.ask(hello);
        let again = guard.ask(hello);
        let answer = match (answer, again) {
            (Ok(answer), Ok(again)) if answer == again => answer,
            (answer, again) => {
                hello.forget(&name);
                let error = answer.err().or(again.err());
                return Err(error.unwrap_or(GuardError::Unsteady));
            }
        };
        let sealed = seal(&answer, half.0.as_slice())?;
        guard.half.copy_from_slice(&sealed);
        Ok(guard)
    }

    /// `None` if the account has none, so its password is enough.
    pub fn load(dir: &Path, index: u8) -> Result<Option<Guard>, KeyError> {
        let bytes = match fs::read(dir.join(file(index))) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let content = bytes.strip_prefix(MAGIC).ok_or(KeyError::Damaged)?;
        let content = content.strip_prefix(&[FORMAT]).ok_or(KeyError::Damaged)?;
        let (name, rest) = content.split_first_chunk().ok_or(KeyError::Damaged)?;
        let (question, rest) = rest.split_first_chunk().ok_or(KeyError::Damaged)?;
        let (half, rest) = rest.split_first_chunk().ok_or(KeyError::Damaged)?;
        Ok(Some(Guard {
            name: *name,
            question: *question,
            half: *half,
            backup: rest.try_into().map_err(|_| KeyError::Damaged)?,
        }))
    }

    pub fn save(&self, dir: &Path, index: u8) -> Result<(), KeyError> {
        let mut bytes = Vec::with_capacity(LENGTH);
        bytes.extend_from_slice(MAGIC);
        bytes.push(FORMAT);
        bytes.extend_from_slice(&self.name);
        bytes.extend_from_slice(&self.question);
        bytes.extend_from_slice(&self.half);
        bytes.extend_from_slice(&self.backup);
        Ok(write_file(dir, &file(index), &bytes)?)
    }

    /// The key for the database, after the user has shown who they are.
    pub fn open(&self, hello: &dyn Hello, slot_key: &Key) -> Result<Key, GuardError> {
        let half = Half::unseal(&self.ask(hello)?, &self.half);
        Ok(half.ok_or(HelloError::Gone)?.join(slot_key)?)
    }

    /// Without Windows Hello. `None` if words or password are those of another identity.
    pub fn open_with_words(
        &self,
        words: &str,
        recovery_password: &str,
    ) -> Result<Option<Half>, KeyError> {
        let identity = identity(words, recovery_password)?;
        Ok(Half::unseal(&backup_key(&identity)?, &self.backup))
    }

    /// Makes Windows forget the key.
    pub fn forget(&self, hello: &dyn Hello) {
        hello.forget(&self.name());
    }

    fn name(&self) -> String {
        format!("BirdNest {}", data_encoding::HEXLOWER.encode(&self.name))
    }

    fn ask(&self, hello: &dyn Hello) -> Result<Key, GuardError> {
        let signature = hello.sign(&self.name(), &self.question)?;
        Ok(derive(&signature, &self.question, b"birdnest hello v1")?)
    }
}

/// An account without a guard must not find one of an earlier account in its place.
pub fn remove(dir: &Path, index: u8) -> io::Result<()> {
    match fs::remove_file(dir.join(file(index))) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

fn file(index: u8) -> String {
    format!("{}.hello", index + 1)
}

fn backup_key(identity: &SecretKey) -> Result<Key, KeyError> {
    let identity = Zeroizing::new(identity.to_bytes());
    derive(identity.as_slice(), &[], b"birdnest hello backup v1")
}

fn derive(secret: &[u8], salt: &[u8], purpose: &[u8]) -> Result<Key, KeyError> {
    let mut key = Key::default();
    Hkdf::<Sha256>::new(Some(salt), secret)
        .expand(purpose, key.as_mut_slice())
        .map_err(|_| KeyError::Damaged)?;
    Ok(key)
}
