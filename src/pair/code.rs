use std::fmt;
use std::str::FromStr;

use data_encoding::BASE32_NOPAD;
use iroh::EndpointId;
use sha2::{Digest, Sha256};

use crate::net::{Address, Way};

/// Says what this is and which form it has.
const START: &str = "bn1";
const CHECK: usize = 4;
const LENGTH: usize = 32 + 32 + CHECK;

/// What two people send each other to become contacts from afar: who somebody is and
/// where Tor finds them. It is not enough to become a contact, the number still has to be
/// compared. Whoever has it can see whether its owner is online.
#[derive(Clone, PartialEq, Eq)]
pub struct ContactCode {
    pub id: EndpointId,
    pub onion: [u8; 32],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotACode;

impl ContactCode {
    /// `None` if Tor is not among the ways.
    pub(crate) fn new(id: EndpointId, reach: &[(Way, Address)]) -> Option<ContactCode> {
        let (_, onion) = reach.iter().find(|(way, _)| *way == Way::Tor)?;
        let onion = onion.as_slice().try_into().ok()?;
        Some(ContactCode { id, onion })
    }
}

impl fmt::Display for ContactCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let content = [&self.id.as_bytes()[..], &self.onion].concat();
        let bytes = [&content[..], &check(&content)].concat();
        write!(f, "{START}{}", BASE32_NOPAD.encode(&bytes).to_lowercase())
    }
}

impl FromStr for ContactCode {
    type Err = NotACode;

    /// Chats break long texts into lines and change capitals, so both are ignored.
    fn from_str(text: &str) -> Result<ContactCode, NotACode> {
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        let text = text.to_ascii_lowercase();
        let code = text
            .strip_prefix(START)
            .ok_or(NotACode)?
            .to_ascii_uppercase();
        let bytes = BASE32_NOPAD.decode(code.as_bytes()).map_err(|_| NotACode)?;
        let bytes: [u8; LENGTH] = bytes.try_into().map_err(|_| NotACode)?;
        let (content, sum) = bytes.split_at(LENGTH - CHECK);
        if sum != check(content) {
            return Err(NotACode);
        }
        let (id, onion) = content.split_first_chunk().ok_or(NotACode)?;
        Ok(ContactCode {
            id: EndpointId::from_bytes(id).map_err(|_| NotACode)?,
            onion: onion.try_into().map_err(|_| NotACode)?,
        })
    }
}

/// Notices a missing or wrong letter.
fn check(content: &[u8]) -> [u8; CHECK] {
    let hash = Sha256::digest(content);
    [hash[0], hash[1], hash[2], hash[3]]
}

impl fmt::Debug for ContactCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ContactCode(..)")
    }
}

#[cfg(test)]
mod tests {
    use iroh::SecretKey;

    use super::*;

    #[test]
    fn codes_survive_a_chat_and_notice_mistakes() {
        let id = SecretKey::from_bytes(&[1; 32]).public();
        let code = ContactCode { id, onion: [9; 32] };
        let text = code.to_string();
        assert_eq!(text.len(), 112);
        assert_eq!(text.parse(), Ok(code.clone()));
        let broken = format!(" {}\n{} ", &text[..50], text[50..].to_uppercase());
        assert_eq!(broken.parse(), Ok(code));

        let swapped = format!(
            "{}{}",
            &text[..111],
            if text.ends_with('a') { 'q' } else { 'a' }
        );
        let one_less = &text[..111];
        for wrong in [
            "",
            "bn1",
            "hello",
            one_less,
            &swapped,
            &text.replace("bn1", "bn2"),
        ] {
            assert_eq!(wrong.parse::<ContactCode>(), Err(NotACode), "{wrong}");
        }
        assert_eq!(
            format!("{:?}", text.parse::<ContactCode>()),
            "Ok(ContactCode(..))"
        );
    }
}
