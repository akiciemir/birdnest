use super::*;
use crate::store::Mode;

#[test]
fn locked_chat_keeps_ciphertext() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
    b.account.lock_chat(&a.id);
    for text in ["one", "two", "three"] {
        a.send(&b, text);
    }
    a.deliver(&mut b);
    assert!(a.pending(&b).is_empty());
    assert_eq!(b.unread(), 3);
    assert!(b.account.messages(&a.id).is_err());
    assert!(b.account.send(&a.id, "no").is_err());

    assert!(b.unlock(&a).unwrap());
    assert_eq!(b.texts(&a), ["one", "two", "three"]);
    assert_eq!((b.count("inbox"), b.unread()), (0, 3));
    // Only the Normal account stores "two" in the clear.
    let clear = "message WHERE instr(body, x'74776f')";
    assert_eq!((a.count(clear), b.count(clear)), (1, 0));
    b.send(&a, "four");
    b.deliver(&mut a);
    assert_eq!(a.texts(&b), ["one", "two", "three", "four"]);
}

#[test]
fn unreadable_queued_message_leaves_a_trace() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
    b.account.lock_chat(&a.id);
    a.send(&b, "one");
    a.deliver(&mut b);
    let current = a.account.session_id(&b.id).unwrap();
    let ack = b.receive(&a, forged([7; 16], current));
    assert_eq!(ack, Some(Frame::Ack { id: [7; 16] }));
    a.send(&b, "two");
    a.deliver(&mut b);

    assert!(b.unlock(&a).unwrap());
    let expected = [
        ("one".into(), State::Received),
        (String::new(), State::Unreadable),
        ("two".into(), State::Received),
    ];
    assert_eq!(b.messages(&a), expected);
    a.send(&b, "three");
    a.deliver(&mut b);
    assert_eq!(b.texts(&a), ["one", "", "two", "three"]);
}

#[test]
fn queued_message_deleted_while_locked() {
    for by_peer in [false, true] {
        let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
        b.account.lock_chat(&a.id);
        a.send(&b, "one");
        let id = a.send(&b, "two");
        a.send(&b, "three");
        a.deliver(&mut b);
        if by_peer {
            a.account.delete_message(&b.id, id).unwrap();
            a.deliver(&mut b);
        } else {
            b.account.delete_message(&a.id, id).unwrap();
            b.deliver(&mut a);
        }
        assert_eq!(b.unread(), 2);
        assert!(b.unlock(&a).unwrap());
        assert_eq!(b.texts(&a), ["one", "three"]);
        assert_eq!(a.texts(&b), ["one", "three"]);
    }
}

#[test]
fn unread_follows_deletions() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Normal);
    let read = a.send(&b, "read");
    a.deliver(&mut b);
    b.account.mark_read(&a.id).unwrap();
    let unread = a.send(&b, "unread");
    a.send(&b, "last");
    a.deliver(&mut b);
    assert_eq!(b.unread(), 2);
    for (id, left) in [(read, 2), (unread, 1)] {
        a.account.delete_message(&b.id, id).unwrap();
        a.deliver(&mut b);
        assert_eq!(b.unread(), left);
    }
    a.account.delete_chat(&b.id).unwrap();
    a.deliver(&mut b);
    assert_eq!(b.unread(), 0);
}
