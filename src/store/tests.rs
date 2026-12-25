use std::path::Path;

use iroh::{EndpointId, SecretKey};
use rusqlite::params;
use tempfile::tempdir;
use vodozemac::olm::{Account as OlmAccount, OlmMessage, Session, SessionConfig};

use super::*;
use crate::keys::{KdfParams, Key, KeyError};

const FAST: KdfParams = KdfParams {
    m_kib: 64,
    t: 1,
    p: 1,
};

const CHAT: &str = "chat password one";

fn key(byte: u8) -> Key {
    Key::new([byte; 32])
}

fn peer() -> EndpointId {
    SecretKey::generate().public()
}

fn session() -> Session {
    let mut other = OlmAccount::new();
    other.generate_one_time_keys(1);
    let one_time = *other.one_time_keys().values().next().unwrap();
    OlmAccount::new()
        .create_outbound_session(SessionConfig::version_1(), other.curve25519_key(), one_time)
        .unwrap()
}

fn create(dir: &Path, mode: Mode) -> Account {
    let profile = Profile {
        name: "Deniz".into(),
        mode,
    };
    Account::create(dir, 0, &key(1), &SecretKey::generate(), profile, FAST).unwrap()
}

fn reopen(dir: &Path) -> Account {
    Account::open(dir, 0, &key(1)).unwrap().unwrap()
}

fn count(account: &Account, table: &str) -> u32 {
    account
        .db
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

fn add_message(account: &Account, id: &EndpointId) {
    account
        .db
        .execute(
            "INSERT INTO message (contact, id, state, unread, body) VALUES (?1, ?2, 0, 1, x'00')",
            params![id.as_bytes(), [7u8; 16]],
        )
        .unwrap();
}

fn add_inbox(account: &Account, id: &EndpointId) {
    account
        .db
        .execute(
            "INSERT INTO inbox (contact, id, kind, body) VALUES (?1, ?2, 0, x'00')",
            params![id.as_bytes(), [3u8; 16]],
        )
        .unwrap();
}

fn contact(account: &Account) -> Contact {
    account.contacts().unwrap().remove(0)
}

#[test]
fn reopens_with_its_key() {
    let dir = tempdir().unwrap();
    let secret = SecretKey::generate();
    let profile = Profile {
        name: "Deniz".into(),
        mode: Mode::Normal,
    };
    let mut account = Account::create(dir.path(), 0, &key(1), &secret, profile, FAST).unwrap();
    let (a, b) = (peer(), peer());
    let talk = session();
    let talk_id = talk.session_id();
    account.put_contact(a, "Zeynep", talk, None).unwrap();
    account.put_contact(b, "Ali", session(), None).unwrap();
    drop(account);

    let account = reopen(dir.path());
    assert_eq!(account.profile().name, "Deniz");
    assert_eq!(account.profile().mode, Mode::Normal);
    assert_eq!(account.secret_key().to_bytes(), secret.to_bytes());
    let contacts = account.contacts().unwrap();
    let names: Vec<_> = contacts.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Ali", "Zeynep"]);
    assert_eq!(contacts[1].id, a);
    assert!(!contacts[1].locked && contacts[1].unread == 0);
    assert_eq!(account.session(&a).unwrap().session_id(), talk_id);
    drop(account);

    assert!(Account::open(dir.path(), 0, &key(2)).is_err());
    assert!(Account::open(dir.path(), 1, &key(1)).unwrap().is_none());
    assert!(!dir.path().join("2.db").exists());
}

#[test]
fn create_never_replaces_a_file() {
    let dir = tempdir().unwrap();
    std::fs::write(dir.path().join("1.db"), b"keep").unwrap();
    let profile = Profile {
        name: "Deniz".into(),
        mode: Mode::Normal,
    };
    let secret = SecretKey::generate();
    assert!(Account::create(dir.path(), 0, &key(1), &secret, profile, FAST).is_err());
    assert_eq!(std::fs::read(dir.path().join("1.db")).unwrap(), b"keep");
    assert!(Account::open(dir.path(), 0, &key(1)).is_err());
}

#[test]
fn unknown_schema_and_costly_settings_are_refused() {
    for change in [
        "PRAGMA user_version = 2",
        "UPDATE profile SET m_kib = 2000000",
    ] {
        let dir = tempdir().unwrap();
        create(dir.path(), Mode::Safe)
            .db
            .execute_batch(change)
            .unwrap();
        assert!(Account::open(dir.path(), 0, &key(1)).is_err(), "{change}");
    }
}

#[test]
fn dropped_account_file_can_be_deleted() {
    let dir = tempdir().unwrap();
    drop(create(dir.path(), Mode::Normal));
    std::fs::remove_file(dir.path().join("1.db")).unwrap();
}

#[test]
fn safe_contact_needs_password() {
    let dir = tempdir().unwrap();
    let mut account = create(dir.path(), Mode::Safe);
    let id = peer();
    assert!(account.put_contact(id, "Ali", session(), None).is_err());
    let short = account
        .put_contact(id, "Ali", session(), Some("elevenchars"))
        .unwrap_err();
    assert!(matches!(short.downcast_ref(), Some(KeyError::TooShort)));
    assert_eq!(count(&account, "contact"), 0);

    let mut normal = create(tempdir().unwrap().path(), Mode::Normal);
    assert!(
        normal
            .put_contact(id, "Ali", session(), Some(CHAT))
            .is_err()
    );
    assert_eq!(count(&normal, "contact"), 0);
}

#[test]
fn chat_lock() {
    let dir = tempdir().unwrap();
    let mut account = create(dir.path(), Mode::Safe);
    let id = peer();
    let talk = session();
    let talk_id = talk.session_id();
    account.put_contact(id, "Ali", talk, Some(CHAT)).unwrap();
    assert!(!contact(&account).locked);
    drop(account);

    let mut account = reopen(dir.path());
    assert!(contact(&account).locked);
    assert!(account.session(&id).is_err());
    assert!(!account.unlock_chat(&id, "chat password two").unwrap());
    assert!(contact(&account).locked);
    assert!(account.unlock_chat(&id, CHAT).unwrap());
    assert!(!contact(&account).locked);
    assert_eq!(account.session(&id).unwrap().session_id(), talk_id);
    account.lock_chat(&id);
    assert!(contact(&account).locked);
    assert!(account.chat_key(&id).is_none());
    assert!(account.unlock_chat(&peer(), CHAT).is_err());
}

#[test]
fn used_one_time_key_is_not_stored() {
    let dir = tempdir().unwrap();
    let mut account = create(dir.path(), Mode::Normal);
    let identity = account.olm().curve25519_key();
    let mut olm = account.olm_copy();
    olm.generate_one_time_keys(1);
    let one_time = *olm.one_time_keys().values().next().unwrap();
    let caller = OlmAccount::new();
    let config = SessionConfig::version_1();
    let mut outbound = caller
        .create_outbound_session(config, identity, one_time)
        .unwrap();
    let OlmMessage::PreKey(opening) = outbound.encrypt("").unwrap() else {
        panic!("a new session starts with a pre-key message");
    };
    let used = olm.create_inbound_session(config, caller.curve25519_key(), &opening);
    account.replace_olm(olm);
    account
        .put_contact(peer(), "Ali", used.unwrap().session, None)
        .unwrap();
    drop(account);

    let account = Account::open(dir.path(), 0, &key(1)).unwrap().unwrap();
    let mut stored = account.olm_copy();
    assert_eq!(stored.curve25519_key(), identity);
    assert_eq!(stored.stored_one_time_key_count(), 0);
    let again = stored.create_inbound_session(config, caller.curve25519_key(), &opening);
    assert!(again.is_err());
}

#[test]
fn re_adding_keeps_history() {
    for (mode, password) in [(Mode::Normal, None), (Mode::Safe, Some(CHAT))] {
        let dir = tempdir().unwrap();
        let mut account = create(dir.path(), mode);
        let id = peer();
        account.put_contact(id, "Ali", session(), password).unwrap();
        add_message(&account, &id);
        drop(account);

        let mut account = reopen(dir.path());
        if mode == Mode::Safe {
            assert!(account.put_contact(id, "Veli", session(), None).is_err());
            let wrong = Some("chat password two");
            assert!(account.put_contact(id, "Veli", session(), wrong).is_err());
            assert!(account.chat_key(&id).is_none());
            assert_eq!(contact(&account).name, "Ali");
        }
        let talk = session();
        let talk_id = talk.session_id();
        account.put_contact(id, "Veli", talk, password).unwrap();
        assert_eq!(contact(&account).name, "Veli");
        assert!(!contact(&account).locked);
        assert_eq!(account.session(&id).unwrap().session_id(), talk_id);
        assert_eq!(count(&account, "message"), 1);
        // Unlocked already, so no password is needed.
        account.put_contact(id, "Veli", session(), None).unwrap();
        let next = session();
        account.save_session(&id, &next).unwrap();
        assert_eq!(
            account.session(&id).unwrap().session_id(),
            next.session_id()
        );
    }
}

#[test]
fn removed_safe_contact_starts_over() {
    let dir = tempdir().unwrap();
    let mut account = create(dir.path(), Mode::Safe);
    let id = peer();
    account
        .put_contact(id, "Ali", session(), Some(CHAT))
        .unwrap();
    add_message(&account, &id);
    add_inbox(&account, &id);
    for sql in [
        "INSERT INTO outbox (contact, id, frame) VALUES (?1, x'01', x'00')",
        "INSERT INTO tombstone (contact, id) VALUES (?1, x'02')",
        "UPDATE contact SET removed = 1 WHERE id = ?1",
    ] {
        account.db.execute(sql, [id.as_bytes()]).unwrap();
    }

    // Still unlocked, yet the old key must not be reused.
    assert!(account.put_contact(id, "Ali", session(), None).is_err());
    let short = account
        .put_contact(id, "Ali", session(), Some("elevenchars"))
        .unwrap_err();
    assert!(matches!(short.downcast_ref(), Some(KeyError::TooShort)));
    assert_eq!(count(&account, "message"), 1);

    let talk = session();
    let talk_id = talk.session_id();
    let next = "chat password two";
    account.put_contact(id, "Ali", talk, Some(next)).unwrap();
    assert_eq!(count(&account, "message"), 0);
    assert_eq!(count(&account, "inbox"), 0);
    assert_eq!(count(&account, "outbox"), 1);
    assert_eq!(count(&account, "tombstone"), 1);
    assert_eq!(contact(&account).unread, 0);
    drop(account);

    let mut account = reopen(dir.path());
    assert!(!account.unlock_chat(&id, CHAT).unwrap());
    assert!(account.unlock_chat(&id, next).unwrap());
    assert_eq!(account.session(&id).unwrap().session_id(), talk_id);
}

#[test]
fn waiting_messages_are_read_before_pairing_again() {
    let dir = tempdir().unwrap();
    let mut account = create(dir.path(), Mode::Safe);
    let id = peer();
    account
        .put_contact(id, "Ali", session(), Some(CHAT))
        .unwrap();
    add_inbox(&account, &id);
    account.lock_chat(&id);

    assert!(account.put_contact(id, "Veli", session(), None).is_err());
    assert_eq!(contact(&account).name, "Ali");
    assert_eq!(count(&account, "inbox"), 1);

    account
        .put_contact(id, "Veli", session(), Some(CHAT))
        .unwrap();
    assert_eq!(contact(&account).name, "Veli");
    assert_eq!(contact(&account).unread, 1);
    assert_eq!(count(&account, "inbox"), 0);
    assert_eq!(count(&account, "message"), 1);
}

#[test]
fn a_leftover_chat_key_adds_no_contact() {
    let dir = tempdir().unwrap();
    let mut account = create(dir.path(), Mode::Safe);
    let id = peer();
    account
        .put_contact(id, "Ali", session(), Some(CHAT))
        .unwrap();
    account.db.execute_batch("DELETE FROM contact").unwrap();
    assert!(account.put_contact(id, "Ali", session(), None).is_err());
    assert_eq!(count(&account, "contact"), 0);
}

#[test]
fn unfinished_account_is_removed() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("1.db");
    std::fs::write(&path, []).unwrap();
    assert!(Account::open(dir.path(), 0, &key(1)).unwrap().is_none());
    assert!(!path.exists());
    assert_eq!(free_index(dir.path()), Some(0));
}

#[test]
fn unreadable_file_is_kept() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("1.db");
    for length in [1, 10, 100, 4096] {
        let mut noise = vec![0; length];
        getrandom::fill(&mut noise).unwrap();
        std::fs::write(&path, &noise).unwrap();
        assert!(Account::open(dir.path(), 0, &key(1)).is_err(), "{length}");
        assert_eq!(std::fs::read(&path).unwrap(), noise, "{length}");
    }
}

#[test]
fn deletions_cascade_and_overwrite() {
    let dir = tempdir().unwrap();
    drop(create(dir.path(), Mode::Normal));
    let account = reopen(dir.path());
    for name in ["foreign_keys", "secure_delete"] {
        let on: i64 = account
            .db
            .pragma_query_value(None, name, |r| r.get(0))
            .unwrap();
        assert_eq!(on, 1, "{name}");
    }
}

#[test]
fn free_index_skips_used() {
    let dir = tempdir().unwrap();
    assert_eq!(free_index(dir.path()), Some(0));
    for name in ["1.db", "3.db"] {
        std::fs::write(dir.path().join(name), []).unwrap();
    }
    assert_eq!(free_index(dir.path()), Some(1));
    for name in ["2.db", "4.db"] {
        std::fs::write(dir.path().join(name), []).unwrap();
    }
    assert_eq!(free_index(dir.path()), None);
}

#[test]
#[should_panic(expected = "account index must be 0..=3")]
fn index_out_of_range_panics() {
    let _ = Account::open(Path::new("."), 4, &key(1));
}
