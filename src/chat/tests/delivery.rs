use iroh::SecretKey;

use super::*;
use crate::chat::cipher::decrypt;
use crate::store::Mode;

#[test]
fn delivers_both_ways() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
    let before = now();
    let id = a.send(&b, "Akşam 8 👍");
    assert_eq!(a.messages(&b), [("Akşam 8 👍".into(), State::Waiting)]);
    a.deliver(&mut b);
    assert_eq!(a.messages(&b), [("Akşam 8 👍".into(), State::Delivered)]);
    assert!(a.pending(&b).is_empty());
    assert_eq!(b.messages(&a), [("Akşam 8 👍".into(), State::Received)]);
    let got = b.account.messages(&a.id).unwrap().remove(0);
    assert_eq!(got.id, id);
    assert!((before..=now()).contains(&got.at));

    b.send(&a, "Tamam");
    b.send(&a, "Geliyorum");
    b.deliver(&mut a);
    a.send(&b, "Güzel");
    a.deliver(&mut b);
    let all = ["Akşam 8 👍", "Tamam", "Geliyorum", "Güzel"];
    assert_eq!(a.texts(&b), all);
    assert_eq!(b.texts(&a), all);
    assert!(b.pending(&a).is_empty());

    assert_eq!((a.unread(), b.unread()), (2, 2));
    a.account.mark_read(&b.id).unwrap();
    assert_eq!(a.unread(), 0);
}

#[test]
fn crash_after_send() {
    let (mut a, mut b) = paired(Mode::Safe, Mode::Normal);
    a.send(&b, "one");
    let frames = a.pending(&b);
    a.reopen();
    assert_eq!(a.pending(&b), frames);
    assert!(a.unlock(&b).unwrap());
    a.send(&b, "two");
    a.deliver(&mut b);
    assert_eq!(b.texts(&a), ["one", "two"]);
}

#[test]
fn duplicate_frame() {
    for locked in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        let id = a.send(&b, "one");
        if locked {
            b.account.lock_chat(&a.id);
        }
        for _ in 0..2 {
            assert_eq!(a.hand_over(&mut b), [Frame::Ack { id }]);
            assert_eq!(b.unread(), 1);
        }
        assert!(b.unlock(&a).unwrap());
        assert_eq!(a.hand_over(&mut b), [Frame::Ack { id }]);
        assert_eq!(b.messages(&a), [("one".into(), State::Received)]);

        // The stored session has moved on, so the key is used up.
        let Frame::Message { kind, body, .. } = a.pending(&b).remove(0) else {
            panic!("the message still waits");
        };
        let mut session = b.account.session(&a.id).unwrap();
        assert!(decrypt(&mut session, kind, &body).is_none());
    }
}

#[test]
fn failed_write_sends_no_ack() {
    for locked in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        let id = a.send(&b, "one");
        if locked {
            b.account.lock_chat(&a.id);
        }
        let frame = a.pending(&b).remove(0);
        b.read_only(true);
        assert!(b.account.receive(&a.id, frame.clone()).is_err());
        b.read_only(false);
        assert_eq!(b.receive(&a, frame), Some(Frame::Ack { id }));
        assert!(b.unlock(&a).unwrap());
        assert_eq!(b.texts(&a), ["one"]);
    }
}

#[test]
fn half_finished_writes_are_undone() {
    for table in ["message", "session"] {
        let refuse = format!(
            "CREATE TEMP TRIGGER refuse BEFORE INSERT ON {table}
             BEGIN SELECT RAISE(ABORT, 'refused'); END"
        );
        let accept = "DROP TRIGGER refuse";
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        a.send(&b, "one");
        let frame = a.pending(&b).remove(0);
        b.account.db.execute_batch(&refuse).unwrap();
        assert!(b.account.receive(&a.id, frame).is_err());
        assert!(b.account.send(&a.id, "no").is_err());
        b.account.db.execute_batch(accept).unwrap();
        a.deliver(&mut b);

        b.account.lock_chat(&a.id);
        a.send(&b, "two");
        a.deliver(&mut b);
        b.account.db.execute_batch(&refuse).unwrap();
        assert!(b.unlock(&a).is_err());
        assert!(b.account.contacts().unwrap()[0].locked);
        b.account.db.execute_batch(accept).unwrap();
        assert_eq!((b.count("inbox"), b.count("message")), (1, 1));
        assert!(b.unlock(&a).unwrap());
        assert_eq!(b.texts(&a), ["one", "two"]);
        assert_eq!(b.count("outbox"), 0);
    }
}

#[test]
fn message_of_an_older_session_waits_for_pairing() {
    for locked in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        // Only one side stored the new pairing.
        b.add(&a, sessions().1);
        if locked {
            b.account.lock_chat(&a.id);
        }
        a.send(&b, "one");
        assert!(a.hand_over(&mut b).is_empty());
        for table in ["message", "inbox", "tombstone"] {
            assert_eq!(b.count(table), 0, "{table}");
        }
        assert_eq!(a.messages(&b), [("one".into(), State::Waiting)]);

        pair(&mut a, &mut b);
        if locked {
            b.account.lock_chat(&a.id);
        }
        a.deliver(&mut b);
        assert!(a.pending(&b).is_empty());
        assert!(b.unlock(&a).unwrap());
        assert_eq!(b.messages(&a), [("one".into(), State::Received)]);
    }
}

#[test]
fn both_ends_share_the_session_id() {
    let (outbound, inbound) = sessions();
    assert_eq!(outbound.session_id(), inbound.session_id());
    assert_ne!(outbound.session_id(), sessions().0.session_id());
}

#[test]
fn undecryptable_frame_is_ignored() {
    for locked in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        let id = [7; 16];
        let mut session = a.account.session(&b.id).unwrap();
        let mut frames = vec![
            Frame::Hello {
                version: 1,
                hidden: false,
                reach: Vec::new(),
            },
            Frame::Ack { id },
            Frame::Message {
                id,
                session: session.session_id(),
                kind: 9,
                body: vec![1, 2, 3],
            },
            Frame::Message {
                id,
                session: session.session_id(),
                kind: 1,
                body: vec![1, 2, 3],
            },
            forged(id, sessions().0.session_id()),
        ];
        if locked {
            b.account.lock_chat(&a.id);
        } else {
            // Decrypts, but holds no message.
            frames.push(encrypt(&mut session, id, b"\xff").unwrap());
            frames.push(forged(id, session.session_id()));
        }
        for frame in frames {
            assert_eq!(b.receive(&a, frame), None);
        }
        for table in ["message", "inbox", "tombstone"] {
            assert_eq!(b.count(table), 0, "{table}");
        }
        a.send(&b, "good");
        a.deliver(&mut b);
        assert!(a.pending(&b).is_empty());
        assert!(b.unlock(&a).unwrap());
        assert_eq!(b.texts(&a), ["good"]);
    }
}

#[test]
fn pairing_again_renews_waiting_messages() {
    for (mode, lock) in [
        (Mode::Normal, false),
        (Mode::Safe, false),
        (Mode::Safe, true),
    ] {
        let secret = SecretKey::generate();
        let mut a = Device::new(mode);
        let mut old = Device::with_secret(Mode::Normal, &secret);
        pair(&mut a, &mut old);
        let gone = a.send(&old, "gone");
        a.deliver(&mut old);
        a.send(&old, "one");
        a.account.delete_message(&old.id, gone).unwrap();
        a.send(&old, "two");
        let before = a.pending(&old);
        old.send(&a, "queued");
        if lock {
            a.account.lock_chat(&old.id);
        }
        old.deliver(&mut a);

        let mut new = Device::with_secret(Mode::Normal, &secret);
        pair(&mut a, &mut new);
        let after = a.pending(&new);
        assert_eq!(after.len(), 3);
        for (old, new) in before.iter().zip(&after) {
            match (old, new) {
                (Frame::Message { id: a, body: b, .. }, Frame::Message { id: c, body: d, .. }) => {
                    assert!(a == c && b != d);
                }
                _ => assert_eq!(old, new),
            }
        }
        a.deliver(&mut new);
        assert!(a.pending(&new).is_empty());
        assert_eq!(new.texts(&a), ["one", "two"]);
        assert_eq!(a.texts(&new), ["one", "two", "queued"]);
        new.send(&a, "back");
        new.deliver(&mut a);
        assert_eq!(a.texts(&new), ["one", "two", "queued", "back"]);
    }
}

#[test]
fn text_limits() {
    let (mut a, b) = paired(Mode::Normal, Mode::Normal);
    let long = "ş".repeat(MAX_CHARS + 1);
    for text in ["", "  \n ", &long] {
        assert!(a.account.send(&b.id, text).is_err());
    }
    assert_eq!((a.count("message"), a.count("outbox")), (0, 0));
    a.send(&b, &long[..2 * MAX_CHARS]);
    assert_eq!(a.texts(&b)[0].chars().count(), MAX_CHARS);
}

#[test]
fn text_limit_holds_for_the_peer_too() {
    for locked in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        if locked {
            b.account.lock_chat(&a.id);
        }
        let mut session = a.account.session(&b.id).unwrap();
        for (id, length) in [([1; 16], MAX_CHARS), ([2; 16], MAX_CHARS + 1)] {
            let plain = pack(1, false, &"ş".repeat(length)).unwrap();
            let frame = encrypt(&mut session, id, &plain).unwrap();
            let taken = locked || length == MAX_CHARS;
            assert_eq!(b.receive(&a, frame).is_some(), taken);
        }
        a.account.save_session(&b.id, &session).unwrap();
        a.send(&b, "short");
        a.deliver(&mut b);

        assert!(b.unlock(&a).unwrap());
        let mut messages = b.messages(&a);
        assert_eq!(messages.remove(0).0.chars().count(), MAX_CHARS);
        if locked {
            assert_eq!(messages.remove(0), (String::new(), State::Unreadable));
        }
        assert_eq!(messages, [("short".into(), State::Received)]);
    }
}

#[test]
fn unknown_sender() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    let stranger = SecretKey::generate().public();
    a.send(&b, "one");
    let id = [7; 16];
    for frame in [
        a.pending(&b).remove(0),
        Frame::Hello {
            version: 1,
            hidden: false,
            reach: Vec::new(),
        },
        Frame::Delete { id, target: id },
        Frame::DeleteChat { id },
        Frame::Ack { id },
    ] {
        assert!(b.account.receive(&stranger, frame).is_err());
    }
    for table in ["message", "inbox", "outbox", "tombstone"] {
        assert_eq!(b.count(table), 0, "{table}");
    }
    assert_eq!(b.count("contact"), 1);
    assert!(b.account.send(&stranger, "no").is_err());
    assert!(b.account.pending(&stranger).unwrap().is_empty());
}
