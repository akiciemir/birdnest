use std::fmt;

use data_encoding::BASE32_NOPAD;
use hkdf::Hkdf;
use iroh::SecretKey;
use sha2::{Digest, Sha256, Sha512};
use sha3::Sha3_256;
use zeroize::Zeroizing;

const VERSION: u8 = 3;

/// Where somebody is reached over Tor: the public key of an onion service.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Onion([u8; 32]);

impl Onion {
    pub(super) fn from_bytes(bytes: [u8; 32]) -> Onion {
        Onion(bytes)
    }

    pub(super) fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// The host name, as the Tor rendezvous specification (version 3) writes it.
    pub(super) fn host(&self) -> String {
        let hash = Sha3_256::new()
            .chain_update(b".onion checksum")
            .chain_update(self.0)
            .chain_update([VERSION])
            .finalize();
        let name = [&self.0[..], &hash[..2], &[VERSION]].concat();
        format!("{}.onion", BASE32_NOPAD.encode(&name).to_lowercase())
    }
}

/// Whoever knows it can see whether the device is online, so it stays out of messages
/// about errors.
impl fmt::Debug for Onion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Onion(..)")
    }
}

/// The secret key of the own onion service. It comes from the identity, but the identity
/// does not give the address away: it is visible on the local network.
pub(super) struct OnionKey(Zeroizing<[u8; 32]>);

impl OnionKey {
    pub(super) fn of(identity: &SecretKey) -> OnionKey {
        let identity = Zeroizing::new(identity.to_bytes());
        let mut seed = Zeroizing::new([0; 32]);
        let derived = Hkdf::<Sha256>::new(None, identity.as_slice())
            .expand(b"birdnest onion v1", seed.as_mut_slice());
        // Only an output of more than 8160 bytes is an error.
        debug_assert!(derived.is_ok());
        OnionKey(seed)
    }

    pub(super) fn onion(&self) -> Onion {
        Onion(*SecretKey::from_bytes(&self.0).public().as_bytes())
    }

    /// The form that Tor takes: the hashed seed, as Ed25519 uses it for signing.
    pub(super) fn expanded(&self) -> Zeroizing<[u8; 64]> {
        let mut key = Zeroizing::new(<[u8; 64]>::from(Sha512::digest(self.0.as_slice())));
        key[0] &= 248;
        key[31] &= 63;
        key[31] |= 64;
        key
    }
}

impl fmt::Debug for OnionKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OnionKey(..)")
    }
}
