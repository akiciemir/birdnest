use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, Ordering};

use sha2::Digest;
use tempfile::tempdir;

use super::*;
use crate::keys::{finish_wipe, new_words, wipe};

/// Signs with a key per name, as Windows does.
#[derive(Default)]
struct FakeHello {
    keys: Mutex<HashMap<String, u8>>,
    made: AtomicU8,
    refuses: Mutex<Option<HelloError>>,
    /// Every signature is another one.
    unsteady: bool,
}

impl Hello for FakeHello {
    fn is_ready(&self) -> bool {
        true
    }

    fn create(&self, name: &str) -> Result<(), HelloError> {
        let key = self.made.fetch_add(1, Ordering::Relaxed);
        self.keys.lock().unwrap().insert(name.into(), key);
        Ok(())
    }

    fn sign(&self, name: &str, question: &[u8]) -> Result<Zeroizing<Vec<u8>>, HelloError> {
        if let Some(error) = *self.refuses.lock().unwrap() {
            return Err(error);
        }
        let mut hash = Sha256::new();
        let key = *self
            .keys
            .lock()
            .unwrap()
            .get(name)
            .ok_or(HelloError::Gone)?;
        hash.update([key]);
        hash.update(question);
        if self.unsteady {
            hash.update([self.made.fetch_add(1, Ordering::Relaxed)]);
        }
        Ok(Zeroizing::new(hash.finalize().to_vec()))
    }

    fn forget(&self, name: &str) {
        self.keys.lock().unwrap().remove(name);
    }
}

const RECOVERY: &str = "recovery password";

fn slot_key() -> Key {
    Key::new([7; 32])
}

#[test]
fn both_password_and_hello_are_needed() {
    let dir = tempdir().unwrap();
    let hello = FakeHello::default();
    let identity = SecretKey::from_bytes(&[1; 32]);
    let (guard, key) = Guard::new(&hello, &slot_key(), &identity).unwrap();
    assert_ne!(key, slot_key());
    guard.save(dir.path(), 2).unwrap();

    let guard = Guard::load(dir.path(), 2).unwrap().unwrap();
    assert_eq!(guard.open(&hello, &slot_key()).unwrap(), key);
    assert_ne!(guard.open(&hello, &Key::new([8; 32])).unwrap(), key);
    // Another key of Windows Hello under the same name.
    hello.create(&guard.name()).unwrap();
    let other = guard.open(&hello, &slot_key());
    assert!(matches!(other, Err(GuardError::Hello(HelloError::Gone))));
    assert!(Guard::load(dir.path(), 1).unwrap().is_none());
}

#[test]
fn recovery_sheet_replaces_a_lost_hello() {
    let hello = FakeHello::default();
    let words = new_words().unwrap();
    let own = identity(&words, RECOVERY).unwrap();
    let (guard, key) = Guard::new(&hello, &slot_key(), &own).unwrap();
    guard.forget(&hello);
    let lost = guard.open(&hello, &slot_key());
    assert!(matches!(lost, Err(GuardError::Hello(HelloError::Gone))));

    let open = |words: &str, password: &str| guard.open_with_words(words, password).unwrap();
    assert!(open(&words, "another password").is_none());
    assert!(open(&new_words().unwrap(), RECOVERY).is_none());
    let half = open(&words, RECOVERY).unwrap();
    assert_eq!(half.join(&slot_key()).unwrap(), key);
    // The sheet does not replace the main password.
    assert_ne!(half.join(&Key::new([8; 32])).unwrap(), key);

    // From now on Windows Hello is enough again, and so is the sheet.
    let renewed = guard.renew(&hello, &half).unwrap();
    assert_eq!(renewed.open(&hello, &slot_key()).unwrap(), key);
    assert_ne!(renewed.name(), guard.name());
    let half = renewed.open_with_words(&words, RECOVERY).unwrap().unwrap();
    assert_eq!(half.join(&slot_key()).unwrap(), key);
}

#[test]
fn refusals_and_changing_signatures_leave_nothing_behind() {
    let identity = SecretKey::from_bytes(&[1; 32]);
    let refusing = FakeHello {
        refuses: Mutex::new(Some(HelloError::Refused)),
        ..FakeHello::default()
    };
    let result = Guard::new(&refusing, &slot_key(), &identity);
    let refused = GuardError::Hello(HelloError::Refused);
    assert_eq!(
        format!("{:?}", result.err().unwrap()),
        format!("{refused:?}")
    );
    assert!(refusing.keys.lock().unwrap().is_empty());

    let unsteady = FakeHello {
        unsteady: true,
        ..FakeHello::default()
    };
    let result = Guard::new(&unsteady, &slot_key(), &identity);
    assert!(matches!(result, Err(GuardError::Unsteady)));
    assert!(unsteady.keys.lock().unwrap().is_empty());
}

#[test]
fn damaged_file_is_not_a_missing_one() {
    let dir = tempdir().unwrap();
    let path = dir.path().join(file(0));
    for bytes in [&b""[..], b"BNHL\x01short", b"BNHL\x02", &[0; LENGTH]] {
        fs::write(&path, bytes).unwrap();
        let loaded = Guard::load(dir.path(), 0);
        assert!(matches!(loaded, Err(KeyError::Damaged)));
    }
    remove(dir.path(), 0).unwrap();
    remove(dir.path(), 0).unwrap();
    assert!(Guard::load(dir.path(), 0).unwrap().is_none());
}

#[test]
fn wipe_takes_the_guards_along() {
    let parent = tempdir().unwrap();
    let dir = parent.path().join("nest");
    fs::create_dir(&dir).unwrap();
    for index in 0..4 {
        fs::write(dir.join(file(index)), "x").unwrap();
    }
    wipe(&dir).unwrap();
    assert!(!dir.exists());
    assert!(!finish_wipe(&dir).unwrap());
}
