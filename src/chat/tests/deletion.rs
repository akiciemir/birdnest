use super::*;
use crate::store::Mode;

#[test]
fn delete_reaches_both() {
    for locked in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        let mine = a.send(&b, "from a");
        let late = a.pending(&b).remove(0);
        a.deliver(&mut b);
        let theirs = b.send(&a, "from b");
        b.deliver(&mut a);
        let kept = a.send(&b, "kept");
        a.deliver(&mut b);
        if locked {
            b.account.lock_chat(&a.id);
        }

        a.account.delete_message(&b.id, mine).unwrap();
        a.deliver(&mut b);
        b.account.delete_message(&a.id, theirs).unwrap();
        b.deliver(&mut a);
        assert!(a.pending(&b).is_empty() && b.pending(&a).is_empty());
        assert_eq!(b.receive(&a, late), Some(Frame::Ack { id: mine }));
        assert_eq!(b.unread(), 1);

        assert!(b.unlock(&a).unwrap());
        assert_eq!(a.texts(&b), ["kept"]);
        assert_eq!(b.texts(&a), ["kept"]);

        // Gone already, so there is nothing to ask the peer.
        a.account.delete_message(&b.id, theirs).unwrap();
        assert!(a.pending(&b).is_empty());
        b.account.delete_message(&a.id, kept).unwrap();
        b.deliver(&mut a);
        assert!(a.texts(&b).is_empty() && b.texts(&a).is_empty());
    }
}

#[test]
fn delete_unsent_message() {
    let (mut a, mut b) = paired(Mode::Safe, Mode::Normal);
    a.send(&b, "one");
    let id = a.send(&b, "two");
    a.send(&b, "three");
    a.account.lock_chat(&b.id);
    a.account.delete_message(&b.id, id).unwrap();
    let pending = a.pending(&b);
    assert_eq!(pending.len(), 2);
    assert!(!pending.iter().any(|f| matches!(f, Frame::Delete { .. })));
    a.deliver(&mut b);
    assert_eq!(b.texts(&a), ["one", "three"]);
    assert_eq!(b.count("tombstone"), 0);
}

#[test]
fn delete_after_a_lost_ack() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    let id = a.send(&b, "one");
    assert_eq!(a.hand_over(&mut b).len(), 1);
    assert_eq!(b.texts(&a), ["one"]);
    a.account.delete_message(&b.id, id).unwrap();
    let pending = a.pending(&b);
    assert!(matches!(pending[..], [Frame::Delete { target, .. }] if target == id));
    a.deliver(&mut b);
    assert!(b.texts(&a).is_empty() && a.texts(&b).is_empty());
    assert!(a.pending(&b).is_empty());
}

#[test]
fn delete_chat_and_remove_contact() {
    let (mut a, mut b) = paired(Mode::Safe, Mode::Safe);
    a.send(&b, "one");
    a.deliver(&mut b);
    b.send(&a, "two");
    b.send(&a, "waiting");
    a.account.lock_chat(&b.id);
    b.account.lock_chat(&a.id);
    a.account.delete_chat(&b.id).unwrap();
    assert!(matches!(a.pending(&b)[..], [Frame::DeleteChat { .. }]));
    a.deliver(&mut b);
    // What the peer has not seen yet stays and still gets sent.
    assert_eq!((b.count("message"), b.count("outbox")), (2, 2));
    assert_eq!((a.count("message"), a.count("outbox")), (0, 0));
    assert_eq!(b.account.contacts().unwrap().len(), 1);

    assert!(a.unlock(&b).unwrap() && b.unlock(&a).unwrap());
    b.send(&a, "still works");
    let late = b.pending(&a).remove(0);
    b.deliver(&mut a);
    assert_eq!(a.texts(&b), ["two", "waiting", "still works"]);
    assert_eq!(b.texts(&a), ["two", "waiting", "still works"]);

    a.account.remove_contact(&b.id).unwrap();
    assert!(a.account.contacts().unwrap().is_empty());
    assert_eq!(a.account.peers().unwrap(), [b.id]);
    assert!(a.account.chat_key(&b.id).is_none());
    for table in ["message", "session", "tombstone"] {
        assert_eq!(a.count(table), 0, "{table}");
    }
    let blank = "contact WHERE removed AND name = '' AND chat_salt IS NULL AND chat_key IS NULL";
    assert_eq!(a.count(blank), 1);
    assert!(a.account.send(&b.id, "no").is_err());
    assert!(a.account.delete_chat(&b.id).is_err());

    let id = [7; 16];
    for frame in [
        late,
        Frame::Hello {
            version: 1,
            hidden: false,
            reach: Vec::new(),
        },
        Frame::Delete { id, target: id },
        Frame::Ack { id },
    ] {
        assert_eq!(a.receive(&b, frame), None);
    }
    assert_eq!((a.count("message"), a.count("tombstone")), (0, 0));

    assert!(matches!(a.pending(&b)[..], [Frame::DeleteChat { .. }]));
    a.deliver(&mut b);
    assert!(a.account.peers().unwrap().is_empty());
    assert_eq!(a.count("outbox"), 0);
    assert_eq!(b.account.contacts().unwrap().len(), 1);
    assert!(b.texts(&a).is_empty());
}

#[test]
fn deleted_chat_ignores_late_copies() {
    for resend_first in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        b.account.lock_chat(&a.id);
        let id = a.send(&b, "one");
        assert_eq!(a.hand_over(&mut b).len(), 1);
        b.account.delete_chat(&a.id).unwrap();
        if resend_first {
            // Asks the sender to delete it, once.
            for _ in 0..2 {
                assert_eq!(a.hand_over(&mut b), [Frame::Ack { id }]);
                assert_eq!(b.count("outbox"), 2);
            }
            assert_eq!((b.count("inbox"), b.unread()), (0, 0));
        }
        b.deliver(&mut a);
        a.deliver(&mut b);
        b.deliver(&mut a);
        assert!(b.unlock(&a).unwrap());
        assert!(a.texts(&b).is_empty() && b.texts(&a).is_empty());
        // A Delete is never answered with another one.
        assert!(a.pending(&b).is_empty() && b.pending(&a).is_empty());
    }
}

#[test]
fn delete_chat_spares_what_the_peer_has_not_seen() {
    for message_first in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
        a.send(&b, "old");
        a.deliver(&mut b);
        b.send(&a, "older");
        b.deliver(&mut a);
        b.send(&a, "new");
        a.account.delete_chat(&b.id).unwrap();
        if message_first {
            b.deliver(&mut a);
            assert_eq!(a.texts(&b), ["new"]);
        }
        a.deliver(&mut b);
        assert_eq!(b.texts(&a), ["new"]);
        b.deliver(&mut a);
        assert_eq!(a.messages(&b), [("new".into(), State::Received)]);
        assert_eq!(b.messages(&a), [("new".into(), State::Delivered)]);
        assert!(a.pending(&b).is_empty() && b.pending(&a).is_empty());
    }
}

#[test]
fn queued_delete_survives_an_incoming_delete_chat() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    let id = b.send(&a, "one");
    let on_its_way = b.pending(&a).remove(0);
    b.account.delete_message(&a.id, id).unwrap();
    a.account.delete_chat(&b.id).unwrap();
    a.deliver(&mut b);
    a.receive(&b, on_its_way);
    assert_eq!(a.texts(&b), ["one"]);
    b.deliver(&mut a);
    assert!(a.texts(&b).is_empty() && b.pending(&a).is_empty());
}

#[test]
fn both_sides_delete_the_chat() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    a.send(&b, "old");
    a.deliver(&mut b);
    a.account.delete_chat(&b.id).unwrap();
    b.account.delete_chat(&a.id).unwrap();
    b.send(&a, "new");
    for _ in 0..2 {
        b.deliver(&mut a);
        a.deliver(&mut b);
    }
    assert!(a.pending(&b).is_empty() && b.pending(&a).is_empty());
    assert_eq!(a.texts(&b), ["new"]);
    assert_eq!(b.messages(&a), [("new".into(), State::Delivered)]);
}

#[test]
fn crossing_deletions_leave_no_message_behind() {
    for remove in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
        a.send(&b, "in flight");
        let message = a.pending(&b).remove(0);
        b.account.delete_chat(&a.id).unwrap();
        if remove {
            a.account.remove_contact(&b.id).unwrap();
        } else {
            a.account.delete_chat(&b.id).unwrap();
        }
        b.receive(&a, message);
        assert_eq!(b.texts(&a), ["in flight"]);
        b.deliver(&mut a);
        // The connection was lost before our request arrived, so it has to wait here.
        assert!(matches!(a.pending(&b)[..], [Frame::DeleteChat { .. }]));
        a.deliver(&mut b);
        assert!(a.texts(&b).is_empty() && b.texts(&a).is_empty());
        assert!(a.pending(&b).is_empty() && b.pending(&a).is_empty());
        assert_eq!(a.account.peers().unwrap().is_empty(), remove);
    }
}

#[test]
fn delete_chat_in_flight_spares_a_new_message() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    a.send(&b, "old");
    a.deliver(&mut b);
    a.account.delete_chat(&b.id).unwrap();
    b.account.delete_chat(&a.id).unwrap();
    let request = a.pending(&b).remove(0);
    b.deliver(&mut a);
    b.send(&a, "new");
    // An acknowledgement would overtake the request.
    assert!(b.hand_over(&mut a).is_empty());
    let ack = b.receive(&a, request).unwrap();
    assert_eq!(a.receive(&b, ack), None);
    b.deliver(&mut a);
    assert_eq!(a.messages(&b), [("new".into(), State::Received)]);
    assert_eq!(b.messages(&a), [("new".into(), State::Delivered)]);
}

#[test]
fn repeated_delete_chat_spares_newer_messages() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    a.send(&b, "old");
    a.deliver(&mut b);
    a.account.delete_chat(&b.id).unwrap();
    a.send(&b, "new");
    assert_eq!(a.hand_over(&mut b).len(), 2);
    assert_eq!(b.texts(&a), ["new"]);
    a.deliver(&mut b);
    assert!(a.pending(&b).is_empty());
    assert_eq!(b.texts(&a), ["new"]);
    assert_eq!(a.texts(&b), ["new"]);
}

#[test]
fn both_sides_remove_each_other() {
    let (mut a, mut b) = paired(Mode::Safe, Mode::Normal);
    a.send(&b, "one");
    a.deliver(&mut b);
    a.account.remove_contact(&b.id).unwrap();
    b.account.remove_contact(&a.id).unwrap();
    // Both answer before either has the answer to its own request.
    let (acks_for_a, acks_for_b) = (a.hand_over(&mut b), b.hand_over(&mut a));
    assert_eq!((acks_for_a.len(), acks_for_b.len()), (1, 1));
    assert_eq!(a.account.peers().unwrap(), [b.id]);
    assert_eq!(b.account.peers().unwrap(), [a.id]);
    for ack in acks_for_a {
        assert_eq!(a.receive(&b, ack), None);
    }
    for ack in acks_for_b {
        assert_eq!(b.receive(&a, ack), None);
    }
    for device in [&a, &b] {
        assert!(device.account.peers().unwrap().is_empty());
        for table in ["message", "outbox", "session", "tombstone"] {
            assert_eq!(device.count(table), 0, "{table}");
        }
    }
}

#[test]
fn forget_ends_only_a_removed_contact() {
    let (mut a, b) = paired(Mode::Safe, Mode::Normal);
    a.send(&b, "one");
    a.account.forget(&b.id).unwrap();
    assert_eq!(a.texts(&b), ["one"]);
    a.account.remove_contact(&b.id).unwrap();
    assert_eq!(a.account.peers().unwrap(), [b.id]);
    a.account.forget(&b.id).unwrap();
    assert!(a.account.peers().unwrap().is_empty());
}

#[test]
fn old_delete_chat_keeps_a_contact_added_again() {
    for mode in [Mode::Normal, Mode::Safe] {
        let (mut a, mut b) = paired(mode, Mode::Normal);
        a.send(&b, "old");
        a.deliver(&mut b);
        a.account.remove_contact(&b.id).unwrap();
        let acks = a.hand_over(&mut b);
        pair(&mut a, &mut b);
        a.send(&b, "new");
        // Still queued, and ahead of the new message.
        assert!(matches!(a.pending(&b)[0], Frame::DeleteChat { .. }));
        for ack in acks {
            assert_eq!(a.receive(&b, ack), None);
        }
        assert_eq!(a.account.contacts().unwrap().len(), 1);
        a.deliver(&mut b);
        assert_eq!(a.messages(&b), [("new".into(), State::Delivered)]);
        assert_eq!(b.texts(&a), ["new"]);
    }
}
