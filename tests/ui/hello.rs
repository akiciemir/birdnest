use std::collections::HashSet;
use std::sync::Mutex;

use birdnest::keys::hello::{Hello, HelloError};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

/// Stands in for Windows Hello, which must never be asked in a test.
#[derive(Default)]
pub struct FakeHello {
    pub keys: Mutex<HashSet<String>>,
    /// What every call that needs the user answers.
    pub fails: Mutex<Option<HelloError>>,
}

impl FakeHello {
    pub fn fail(&self, with: Option<HelloError>) {
        *self.fails.lock().unwrap() = with;
    }

    fn check(&self) -> Result<(), HelloError> {
        self.fails.lock().unwrap().map_or(Ok(()), Err)
    }
}

impl Hello for FakeHello {
    fn is_ready(&self) -> bool {
        self.check() != Err(HelloError::Unavailable)
    }

    fn create(&self, name: &str) -> Result<(), HelloError> {
        self.check()?;
        self.keys.lock().unwrap().insert(name.into());
        Ok(())
    }

    fn sign(&self, name: &str, question: &[u8]) -> Result<Zeroizing<Vec<u8>>, HelloError> {
        self.check()?;
        if !self.keys.lock().unwrap().contains(name) {
            return Err(HelloError::Gone);
        }
        let hash = Sha256::new().chain_update(name).chain_update(question);
        Ok(Zeroizing::new(hash.finalize().to_vec()))
    }

    fn forget(&self, name: &str) {
        self.keys.lock().unwrap().remove(name);
    }
}
