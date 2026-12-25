use vodozemac::sas::Sas;

use super::handshake::number;
use super::*;

#[test]
fn cleans_names() {
    for (name, cleaned) in [
        ("  Ayşe Gül ", Some("Ayşe Gül")),
        ("A\u{202e}li\r\n\0", Some("Ali")),
        ("👨\u{200d}👩\u{200d}👧", Some("👨\u{200d}👩\u{200d}👧")),
        (" \n\u{200f} ", None),
        ("", None),
    ] {
        assert_eq!(clean(name).as_deref(), cleaned, "{name:?}");
    }
    assert_eq!(clean(&"ş".repeat(41)), Some("ş".repeat(40)));
}

/// A change here would keep two versions from adding each other.
#[test]
fn number_depends_on_both_ids_and_keys() {
    let ids = [1, 2].map(|byte| iroh::SecretKey::from_bytes(&[byte; 32]).public());
    let [caller, called] = &ids;
    let (a, b) = (Sas::new(), Sas::new());
    let keys = [a.public_key(), b.public_key()];
    let a = a.diffie_hellman(keys[1]).unwrap();
    let b = b.diffie_hellman(keys[0]).unwrap();
    let shown = number(&a, [caller, called], keys);
    assert_eq!(shown, number(&b, [caller, called], keys));
    assert_ne!(shown, number(&b, [called, caller], keys));
    assert_ne!(shown, number(&b, [caller, called], [keys[1], keys[0]]));

    let key = [7; 32];
    let commit = commitment(&key, caller, called);
    assert_ne!(commit, commitment(&key, called, caller));
    assert_ne!(commit, commitment(&[8; 32], caller, called));
}
