use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use iroh::SecretKey;
use tempfile::tempdir;
use vodozemac::olm::{Account as OlmAccount, SessionConfig};

use super::*;
use crate::chat::{Frame, MAX_CHARS};
use crate::keys::{KdfParams, Key};
use crate::net::NOT_READING;
use crate::net::frames::MAX_ANSWERS;
use crate::store::{Account, Mode, Profile};

#[test]
fn repeated_deletions_do_not_pile_up() {
    let dir = tempdir().unwrap();
    let profile = Profile {
        name: "Deniz".into(),
        mode: Mode::Normal,
    };
    let fast = KdfParams {
        m_kib: 64,
        t: 1,
        p: 1,
    };
    let (key, secret) = (Key::new([1; 32]), SecretKey::generate());
    let mut account = Account::create(dir.path(), 0, &key, &secret, profile, fast).unwrap();
    let mut other = OlmAccount::new();
    other.generate_one_time_keys(1);
    let one_time = *other.one_time_keys().values().next().unwrap();
    let session = OlmAccount::new()
        .create_outbound_session(SessionConfig::version_1(), other.curve25519_key(), one_time)
        .unwrap();
    let peer = SecretKey::generate().public();
    account.put_contact(peer, "Ali", session, None).unwrap();
    account.send(&peer, &"a".repeat(MAX_CHARS)).unwrap();
    let shared = Shared {
        account: Arc::new(Mutex::new(account)),
        events: channel().0,
        wake: Box::new(|| {}),
        reach: Vec::new(),
    };

    let mut out = Outgoing::default();
    out.put_pending(&shared.account().unwrap(), &peer).unwrap();
    let batch = out.bytes.len();
    let mut answer = Outgoing::default();
    answer.put(&Frame::Ack { id: [1; 16] }).unwrap();
    for _ in 0..1000 {
        let request = Frame::DeleteChat { id: [1; 16] };
        handle(request, &peer, &shared, &mut out).unwrap();
    }
    assert_eq!(out.bytes.len(), batch + 1000 * answer.bytes.len());

    out.sent(batch + 999 * answer.bytes.len());
    assert_eq!(out.answers, answer.bytes.len());
    out.sent(answer.bytes.len());
    out.put_pending(&shared.account().unwrap(), &peer).unwrap();
    assert_eq!((out.bytes.len(), out.answers), (batch, 0));

    let code = loop {
        if let Err(code) = out.answer(&Frame::Ack { id: [1; 16] }) {
            break code;
        }
    };
    assert_eq!(code, NOT_READING);
    assert!(out.bytes.len() <= batch + MAX_ANSWERS + answer.bytes.len());
}
