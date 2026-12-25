use super::*;
use crate::store::Mode;

fn once_and_text(device: &Device, with: &Device) -> (bool, String) {
    let mut messages = device.account.messages(&with.id).unwrap();
    let message = messages.pop().unwrap();
    (message.once, message.text)
}

#[test]
fn read_once_and_gone_on_both_sides() {
    for (from, to) in [
        (Mode::Secret, Mode::Normal),
        (Mode::Normal, Mode::Secret),
        (Mode::Secret, Mode::Secret),
    ] {
        let (mut a, mut b) = paired(from, to);
        let id = a.send(&b, "one");
        a.deliver(&mut b);
        assert_eq!(once_and_text(&b, &a), (true, String::new()));
        // Only a message of a Secret account says so itself.
        assert_eq!(once_and_text(&a, &b), (from == Mode::Secret, "one".into()));
        assert!(a.account.reveal(&b.id, id).is_err(), "not a received one");
        assert_eq!(b.unread(), 1);
        assert_eq!(*b.account.reveal(&a.id, id).unwrap(), "one");
        assert!(b.account.messages(&a.id).unwrap().is_empty());
        assert!(b.account.reveal(&a.id, id).is_err());
        b.deliver(&mut a);
        assert!(a.account.messages(&b.id).unwrap().is_empty());
    }
}

#[test]
fn ordinary_messages_are_not_revealed() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Safe);
    let id = a.send(&b, "one");
    a.deliver(&mut b);
    assert_eq!(once_and_text(&b, &a), (false, "one".into()));
    assert!(b.account.reveal(&a.id, id).is_err());
    assert_eq!(b.texts(&a), ["one"]);
}

#[test]
fn locked_chat_or_failed_write_reveals_nothing() {
    let (mut a, mut b) = paired(Mode::Normal, Mode::Secret);
    let id = a.send(&b, "one");
    a.deliver(&mut b);
    b.account.lock_chat(&a.id);
    assert!(b.account.reveal(&a.id, id).is_err());
    assert!(b.unlock(&a).unwrap());
    b.read_only(true);
    assert!(b.account.reveal(&a.id, id).is_err());
    b.read_only(false);
    assert!(b.pending(&a).is_empty());
    assert_eq!(*b.account.reveal(&a.id, id).unwrap(), "one");
}

#[test]
fn secret_chat_password_is_longer() {
    let peer = Device::new(Mode::Normal);
    let mut own = Device::new(Mode::Secret);
    let short = "fifteen letters";
    let add = |own: &mut Device, password| {
        let session = sessions().0;
        own.account.put_contact(peer.id, "Ali", session, password)
    };
    assert!(add(&mut own, Some(short)).is_err());
    assert!(add(&mut own, None).is_err());
    assert_eq!(own.count("contact"), 0);
    assert!(add(&mut own, Some("sixteen letters!")).is_ok());
    // Safe stays at twelve.
    let mut safe = Device::new(Mode::Safe);
    assert!(add(&mut safe, Some(short)).is_ok());
}
