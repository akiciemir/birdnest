use bip39::{Language, Mnemonic};
use zeroize::Zeroizing;

use super::password::{derive, long_enough};
use super::seal::random_key;
use super::{KdfParams, Key, KeyError};

/// 24 BIP39 words.
pub fn new_words() -> Result<Zeroizing<String>, KeyError> {
    let entropy = random_key()?;
    let mnemonic =
        Mnemonic::from_entropy(entropy.as_slice()).expect("32 bytes is a valid entropy length");
    let mut words = Zeroizing::new(String::with_capacity(24 * 9));
    for word in mnemonic.words() {
        if !words.is_empty() {
            words.push(' ');
        }
        words.push_str(word);
    }
    Ok(words)
}

/// Whether these are 24 words whose checksum is right.
pub(crate) fn are_words(typed: &str) -> bool {
    entropy(typed).is_ok()
}

fn entropy(words: &str) -> Result<Key, KeyError> {
    let typed = Zeroizing::new(words.to_ascii_lowercase());
    let mnemonic =
        Mnemonic::parse_in_normalized(Language::English, &typed).map_err(|_| KeyError::BadWords)?;
    let (bytes, len) = mnemonic.to_entropy_array();
    let bytes = Zeroizing::new(bytes);
    let mut entropy = Key::default();
    if len != entropy.len() {
        return Err(KeyError::BadWords);
    }
    entropy.copy_from_slice(&bytes[..len]);
    Ok(entropy)
}

pub fn identity(words: &str, recovery_password: &str) -> Result<iroh::SecretKey, KeyError> {
    long_enough(recovery_password)?;
    let entropy = entropy(words)?;
    let seed = derive(recovery_password, entropy.as_slice(), KdfParams::default())?;
    Ok(iroh::SecretKey::from_bytes(&seed))
}

pub fn check_number(id: &iroh::EndpointId) -> u16 {
    let [a, b, c, d, ..] = *id.as_bytes();
    (u32::from_be_bytes([a, b, c, d]) % 10_000) as u16
}
