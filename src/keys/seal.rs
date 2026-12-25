use std::io;

use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use super::{Key, KeyError};

pub(super) const NONCE: usize = 24;

pub(super) fn fill(bytes: &mut [u8]) -> io::Result<()> {
    getrandom::fill(bytes).map_err(|e| io::Error::other(e.to_string()))
}

pub(super) fn random_key() -> io::Result<Key> {
    let mut key = Key::default();
    fill(key.as_mut_slice())?;
    Ok(key)
}

fn cipher(key: &Key) -> XChaCha20Poly1305 {
    XChaCha20Poly1305::new_from_slice(key.as_slice()).expect("the key is 32 bytes")
}

/// Nonce followed by ciphertext and tag.
pub(super) fn seal_with(key: &Key, plain: &[u8], aad: &[u8]) -> Result<Vec<u8>, KeyError> {
    let mut nonce = [0; NONCE];
    fill(&mut nonce)?;
    let sealed = cipher(key)
        .encrypt(&XNonce::from(nonce), Payload { msg: plain, aad })
        .map_err(|_| io::Error::other("encryption failed"))?;
    Ok([&nonce[..], &sealed].concat())
}

pub(super) fn unseal_with(key: &Key, sealed: &[u8], aad: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let (nonce, msg) = sealed.split_first_chunk::<NONCE>()?;
    cipher(key)
        .decrypt(&XNonce::from(*nonce), Payload { msg, aad })
        .ok()
        .map(Zeroizing::new)
}

pub fn seal(key: &Key, plain: &[u8]) -> Result<Vec<u8>, KeyError> {
    seal_with(key, plain, &[])
}

pub fn unseal(key: &Key, sealed: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    unseal_with(key, sealed, &[])
}
