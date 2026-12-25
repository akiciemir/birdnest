use anyhow::Result;
use vodozemac::olm::{OlmMessage, Session};
use zeroize::Zeroizing;

use super::{Frame, MAX_CHARS, MessageId};

/// The plaintext of a message, both in its Olm body and in the database.
/// `once` marks a message that is deleted when it is read.
pub(super) fn pack(at: u64, once: bool, text: &str) -> Result<Zeroizing<Vec<u8>>> {
    // Room for two numbers of at most 10 bytes and the flag, so growing leaves no copies behind.
    let buffer = Vec::with_capacity(21 + text.len());
    Ok(Zeroizing::new(postcard::to_extend(
        &(at, once, text),
        buffer,
    )?))
}

pub(super) fn unpack(plain: &[u8]) -> postcard::Result<(u64, bool, &str)> {
    postcard::from_bytes(plain)
}

pub(super) fn encrypt(session: &mut Session, id: MessageId, plain: &[u8]) -> Result<Frame> {
    let (kind, body) = session.encrypt(plain)?.to_parts();
    Ok(Frame::Message {
        id,
        session: session.session_id(),
        kind: kind as u8,
        body,
    })
}

/// `None` if the session cannot open it or it holds no message within the limit.
pub(super) fn decrypt(session: &mut Session, kind: u8, body: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
    let sealed = OlmMessage::from_parts(kind.into(), body).ok()?;
    let plain = Zeroizing::new(session.decrypt(&sealed).ok()?);
    let (_, _, text) = unpack(&plain).ok()?;
    let fits = text.chars().count() <= MAX_CHARS;
    fits.then_some(plain)
}
