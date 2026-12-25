use std::io;

use argon2::{Algorithm, Argon2, Params, Version};
use unicode_normalization::UnicodeNormalization;
use zeroize::Zeroizing;

use super::{KdfParams, Key, KeyError};

const MIN_PASSWORD: usize = 12;
const MIN_SECRET_CHAT: usize = 16;

/// Upper limits for parameters read from the file, so a tampered header cannot exhaust memory.
const MAX: KdfParams = KdfParams {
    m_kib: 1 << 20,
    t: 10,
    p: 4,
};

/// The only place passwords are normalized.
fn normalize(password: &str) -> Zeroizing<String> {
    // Reserved up front so growing does not leave copies behind.
    let mut normal = Zeroizing::new(String::with_capacity(password.len() * 3));
    normal.extend(password.nfkc());
    normal
}

pub(crate) fn long_enough(password: &str) -> Result<(), KeyError> {
    at_least(password, MIN_PASSWORD)
}

/// For the chat passwords of a Secret account.
pub(crate) fn long_enough_secret(password: &str) -> Result<(), KeyError> {
    at_least(password, MIN_SECRET_CHAT)
}

fn at_least(password: &str, min: usize) -> Result<(), KeyError> {
    if normalize(password).chars().count() < min {
        return Err(KeyError::TooShort);
    }
    Ok(())
}

pub(crate) fn same(a: &str, b: &str) -> bool {
    normalize(a) == normalize(b)
}

/// Same password apart from case, or at most two edits away.
pub fn too_similar(a: &str, b: &str) -> bool {
    let fold = |s: &str| {
        let normal = normalize(s);
        let mut chars = Zeroizing::new(Vec::with_capacity(normal.len() * 3));
        for c in normal.chars() {
            // Turkish dotted and dotless I count as one letter.
            let c = if matches!(c, '\u{130}' | '\u{131}') {
                'i'
            } else {
                c
            };
            for low in c.to_lowercase() {
                if !(low == '\u{307}' && chars.last() == Some(&'i')) {
                    chars.push(low);
                }
            }
        }
        chars
    };
    let (a, b) = (fold(a), fold(b));
    // Levenshtein distance, one row at a time.
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut diagonal = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let substitute = diagonal + usize::from(x != y);
            diagonal = row[j + 1];
            row[j + 1] = substitute.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()] <= 2
}

pub(crate) fn checked(params: KdfParams) -> Result<KdfParams, KeyError> {
    let KdfParams { m_kib, t, p } = params;
    if m_kib > MAX.m_kib || t > MAX.t || p > MAX.p || Params::new(m_kib, t, p, Some(32)).is_err() {
        return Err(KeyError::Damaged);
    }
    Ok(params)
}

pub(super) fn argon_error(e: argon2::Error) -> KeyError {
    match e {
        argon2::Error::OutOfMemory => KeyError::Io(io::ErrorKind::OutOfMemory.into()),
        _ => KeyError::Damaged,
    }
}

pub fn derive(password: &str, salt: &[u8], params: KdfParams) -> Result<Key, KeyError> {
    let p =
        Params::new(params.m_kib, params.t, params.p, Some(32)).map_err(|_| KeyError::Damaged)?;
    let mut key = Key::default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, p)
        .hash_password_into(normalize(password).as_bytes(), salt, key.as_mut_slice())
        .map_err(argon_error)?;
    Ok(key)
}
