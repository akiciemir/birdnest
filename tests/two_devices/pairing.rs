use std::sync::Arc;
use std::thread;
use std::time::Duration;

use iroh::SecretKey;
use iroh::endpoint::VarInt;
use tokio::time::sleep;

use super::*;
use birdnest::chat::State;
use birdnest::net::{BAD_FRAME, DUPLICATE, NetEvent, NetOptions};
use birdnest::pair::{PAIR_ALPN, PairEvent, Step, commitment};
use birdnest::store::Mode;

/// Starts both with their screens to add contacts open.
fn open_screens(a: &mut Device, b: &mut Device) {
    a.start();
    b.start();
    a.finds(b);
    b.finds(a);
    a.net().pairing(true);
    b.net().pairing(true);
}

/// Until both screens show the same number.
fn call(a: &Device, b: &Device) {
    a.net().pair_with(b.id);
    assert_eq!(a.number(b), b.number(a));
}

#[test]
fn pairs_and_talks() {
    let (mut a, mut b) = (Device::named("Ayşe"), Device::named("Mert"));
    open_screens(&mut a, &mut b);
    call(&a, &b);
    a.net().pair_confirm(b.id, None);
    b.net().pair_confirm(a.id, None);
    // Whoever is done leaves the screen at once.
    for (device, peer) in [(&b, &a), (&a, &b)] {
        assert_eq!(device.progress(), PairEvent::Done(peer.id));
        device.net().pairing(false);
    }
    assert_eq!(a.contacts(), [(b.id, "Mert".into())]);
    assert_eq!(b.contacts(), [(a.id, "Ayşe".into())]);

    a.send(b.id, "Merhaba");
    b.wait_for_messages(&a, &[("Merhaba", State::Received)]);
    b.send(a.id, "Selam");
    let both = [("Merhaba", State::Delivered), ("Selam", State::Received)];
    a.wait_for_messages(&b, &both);
}

#[test]
fn both_select_each_other() {
    for _ in 0..8 {
        let (mut a, mut b) = (Device::new(), Device::new());
        open_screens(&mut a, &mut b);
        a.net().pair_with(b.id);
        b.net().pair_with(a.id);
        assert_eq!(a.number(&b), b.number(&a));
        a.net().pair_confirm(b.id, None);
        b.net().pair_confirm(a.id, None);
        assert_eq!(a.progress(), PairEvent::Done(b.id));
        assert_eq!(b.progress(), PairEvent::Done(a.id));
    }
}

/// Somebody in between uses the names of both and is a different device for each.
#[test]
fn middleman_changes_number() {
    let (mut a, mut b) = (Device::named("Ayşe"), Device::named("Mert"));
    let secret = SecretKey::generate();
    let mut as_b = Device::with_profile(&secret, "Mert", Mode::Normal);
    let mut as_a = Device::with_profile(&secret, "Ayşe", Mode::Normal);
    open_screens(&mut a, &mut as_b);
    open_screens(&mut b, &mut as_a);
    a.net().pair_with(as_b.id);
    as_a.net().pair_with(b.id);
    assert_ne!(a.number(&as_b), b.number(&as_a));
}

#[test]
fn broken_commitment_fails() {
    let mut a = Device::named("Ayşe");
    a.start();
    a.net().pairing(true);
    let secret = SecretKey::generate();
    by_hand(async {
        let peer = endpoint(&secret).await;
        a.known.set_endpoint_info(peer.addr());
        let promised = commitment(&[7; 32], &a.id, &peer.id());
        for (key, kept) in [([7; 32], true), ([8; 32], false)] {
            a.net().pair_with(peer.id());
            let connection = peer.accept().await.unwrap().await.unwrap();
            let (mut send, mut recv) = connection.accept_bi().await.unwrap();
            let name = "Ayşe".into();
            assert_eq!(read_as::<Step>(&mut recv).await, Step::Start { name });
            let answer = [Step::Name("Mert".into()), Step::Commit(promised)];
            send.write_all(&encoded(&answer)).await.unwrap();
            assert!(matches!(read_as(&mut recv).await, Step::Key(_)));
            send.write_all(&encoded(&[Step::Key(key)])).await.unwrap();
            if kept {
                // Blocking here would hold back the key.
                let shown = loop {
                    match a.events.try_recv() {
                        Ok(NetEvent::Pair(event)) => break event,
                        _ => sleep(Duration::from_millis(10)).await,
                    }
                };
                assert!(matches!(shown, PairEvent::Number { .. }), "{shown:?}");
                a.net().pair_cancel();
                assert_eq!(close_code(&connection).await, VarInt::from_u32(0));
            } else {
                assert_eq!(close_code(&connection).await, BAD_FRAME);
                assert_eq!(a.progress(), PairEvent::Failed);
            }
        }
    });
    assert!(a.contacts().is_empty());
}

#[test]
fn one_side_cancels() {
    let (mut a, mut b) = (Device::new(), Device::new());
    open_screens(&mut a, &mut b);
    for (caller, other) in [(&a, &b), (&b, &a)] {
        for (confirms, cancels) in [(caller, other), (other, caller)] {
            call(caller, other);
            confirms.net().pair_confirm(cancels.id, None);
            // Meant for the number of somebody else, so it must not end in a contact.
            cancels.net().pair_confirm(cancels.id, None);
            thread::sleep(Duration::from_millis(100));
            cancels.net().pair_cancel();
            assert_eq!(confirms.progress(), PairEvent::Failed);
        }
    }
    assert!(a.contacts().is_empty());
    assert!(b.contacts().is_empty());
}

#[test]
fn closing_the_screen_ends_the_call() {
    let (mut a, mut b) = (Device::new(), Device::new());
    open_screens(&mut a, &mut b);
    call(&a, &b);
    a.net().pairing(false);
    assert_eq!(b.progress(), PairEvent::Failed);

    a.net().pairing(true);
    call(&a, &b);
    b.stop();
    assert_eq!(a.progress(), PairEvent::Failed);
    assert_eq!(Arc::strong_count(&b.account), 1);
}

#[test]
fn second_caller_is_refused() {
    let (mut a, mut b, mut c) = (Device::new(), Device::new(), Device::new());
    open_screens(&mut a, &mut b);
    open_screens(&mut c, &mut Device::new());
    c.finds(&a);
    call(&a, &b);
    c.net().pair_with(a.id);
    assert_eq!(c.progress(), PairEvent::Failed);
    a.net().pair_confirm(b.id, None);
    b.net().pair_confirm(a.id, None);
    assert_eq!(a.progress(), PairEvent::Done(b.id));
    assert_eq!(b.progress(), PairEvent::Done(a.id));
}

#[test]
fn invisible_when_off() {
    let mut a = Device::named("Ayşe");
    a.start();
    let addr = a.addr();
    by_hand(async {
        let stranger = endpoint(&SecretKey::generate()).await;
        assert!(stranger.connect(addr.clone(), PAIR_ALPN).await.is_err());

        a.net().pairing(true);
        // The command may still be on its way.
        let connection = loop {
            if let Ok(connection) = stranger.connect(addr.clone(), PAIR_ALPN).await {
                break connection;
            }
        };
        let (mut send, mut recv) = connection.open_bi().await.unwrap();
        send.write_all(&encoded(&[Step::Look])).await.unwrap();
        assert_eq!(read_as::<Step>(&mut recv).await, Step::Name("Ayşe".into()));

        let silent = stranger.connect(addr.clone(), PAIR_ALPN).await.unwrap();
        a.net().pairing(false);
        close_code(&silent).await;
        assert!(stranger.connect(addr, PAIR_ALPN).await.is_err());
    });
}

/// The peer has the same identity on a new computer, without contacts and messages.
#[test]
fn re_pairing_after_recovery() {
    let secret = SecretKey::generate();
    let (mut a, mut old) = (Device::named("Ayşe"), Device::with_secret(&secret));
    open_screens(&mut a, &mut old);
    call(&a, &old);
    a.net().pair_confirm(old.id, None);
    old.net().pair_confirm(a.id, None);
    assert_eq!(a.progress(), PairEvent::Done(old.id));
    a.send(old.id, "before");
    a.wait_for_messages(&old, &[("before", State::Delivered)]);
    old.stop();
    a.send(old.id, "meanwhile");

    let mut b = Device::with_profile(&secret, "Mert", Mode::Normal);
    b.start();
    b.net().pairing(true);
    a.finds(&b);
    b.finds(&a);
    // Neither has seen the other through mDNS: `a` asks its contacts, `b` whoever asks.
    a.sees(b.id, "Mert");
    b.sees(a.id, "Ayşe");
    call(&b, &a);
    a.net().pair_confirm(b.id, None);
    b.net().pair_confirm(a.id, None);
    assert_eq!(b.progress(), PairEvent::Done(a.id));
    assert_eq!(a.contacts(), [(b.id, "Mert".into())]);

    b.wait_for_messages(&a, &[("meanwhile", State::Received)]);
    b.send(a.id, "after");
    let all = [
        ("before", State::Delivered),
        ("meanwhile", State::Delivered),
        ("after", State::Received),
    ];
    a.wait_for_messages(&b, &all);
}

/// Pairing was stored on one side only, so neither can read the other. What an open
/// connection has carried by then has to be sent again.
#[test]
fn re_pairing_while_connected() {
    let mut secrets = [SecretKey::generate(), SecretKey::generate()];
    secrets.sort_by_key(|secret| secret.public());
    for smaller_calls in [true, false] {
        let mut a = Device::with_secret(&secrets[0]);
        let mut b = Device::with_secret(&secrets[1]);
        a.add(b.id, sessions().0);
        b.add(a.id, sessions().1);
        a.start();
        b.start();
        // Dialed by the smaller id, so only pairing can make it give way.
        a.finds(&b);
        a.wait_for(NetEvent::Online(b.id));
        b.wait_for(NetEvent::Online(a.id));
        b.finds(&a);
        a.net().pairing(true);
        b.net().pairing(true);
        a.send(b.id, "from a");
        b.wait_for(NetEvent::Changed(a.id));
        b.send(a.id, "from b");
        a.wait_for(NetEvent::Changed(b.id));
        assert!(
            b.messages(&a)
                .iter()
                .all(|(_, state)| *state == State::Waiting)
        );

        if smaller_calls {
            call(&a, &b);
        } else {
            call(&b, &a);
        }
        a.net().pair_confirm(b.id, None);
        b.net().pair_confirm(a.id, None);
        assert_eq!(a.progress(), PairEvent::Done(b.id));
        assert_eq!(b.progress(), PairEvent::Done(a.id));
        let state = [State::Delivered, State::Received];
        a.wait_for_messages(&b, &[("from a", state[0]), ("from b", state[1])]);
        b.wait_for_messages(&a, &[("from b", state[0]), ("from a", state[1])]);
    }
}

#[test]
fn smaller_id_keeps_its_call() {
    let mut secrets = [SecretKey::generate(), SecretKey::generate()];
    secrets.sort_by_key(|secret| secret.public());
    let [small, large] = &secrets;
    let start = encoded(&[Step::Start {
        name: "Mert".into(),
    }]);
    for (own, peer, peer_is_smaller) in [(large, small, true), (small, large, false)] {
        let mut a = Device::with_secret(own);
        a.start();
        a.net().pairing(true);
        let addr = a.addr();
        by_hand(async {
            let peer = endpoint(peer).await;
            a.known.set_endpoint_info(peer.addr());
            a.net().pair_with(peer.id());
            let theirs = peer.accept().await.unwrap().await.unwrap();
            if peer_is_smaller {
                theirs.close(DUPLICATE, b"");
                // Long enough for a wrong `Failed`.
                sleep(Duration::from_millis(300)).await;
            }
            let ours = peer.connect(addr, PAIR_ALPN).await.unwrap();
            let (mut send, mut recv) = ours.open_bi().await.unwrap();
            send.write_all(&start).await.unwrap();
            if peer_is_smaller {
                assert_eq!(read_as::<Step>(&mut recv).await, Step::Name("Deniz".into()));
                assert!(matches!(read_as(&mut recv).await, Step::Commit(_)));
                let key = encoded(&[Step::Key([7; 32])]);
                send.write_all(&key).await.unwrap();
                assert!(matches!(read_as(&mut recv).await, Step::Key(_)));
                let shown = a.progress();
                assert!(matches!(shown, PairEvent::Number { .. }), "{shown:?}");
            } else {
                assert_eq!(close_code(&ours).await, DUPLICATE);
            }
        });
    }
}

#[test]
fn safe_account_needs_a_chat_password() {
    const CHAT: &str = "chat password one";
    let mut a = Device::with_profile(&SecretKey::generate(), "Ayşe", Mode::Safe);
    let mut b = Device::new();
    open_screens(&mut a, &mut b);
    let attempt = |password: Option<&str>| {
        call(&a, &b);
        b.net().pair_confirm(a.id, None);
        a.net().pair_confirm(b.id, password.map(Into::into));
        let ends = [a.progress(), b.progress()];
        if ends == [PairEvent::Failed, PairEvent::Failed] {
            return false;
        }
        assert_eq!(ends, [PairEvent::Done(b.id), PairEvent::Done(a.id)]);
        true
    };
    assert!(!attempt(None));
    assert!(!attempt(Some("too short")));
    assert!(a.contacts().is_empty() && b.contacts().is_empty());
    assert!(attempt(Some(CHAT)));

    a.account().lock_chat(&b.id);
    assert!(!attempt(Some("chat password two")));
    assert!(attempt(Some(CHAT)));
    b.send(a.id, "one");
    a.wait_for_messages(&b, &[("one", State::Received)]);
}

#[test]
#[ignore = "needs a real network, run it by hand"]
fn pairs_with_mdns() {
    let (mut a, mut b) = (Device::named("Ayşe"), Device::named("Mert"));
    for device in [&mut a, &mut b] {
        device.start_with(NetOptions::default());
        device.net().pairing(true);
    }
    a.sees(b.id, "Mert");
    b.sees(a.id, "Ayşe");
    call(&a, &b);
    a.net().pair_confirm(b.id, None);
    b.net().pair_confirm(a.id, None);
    assert_eq!(a.progress(), PairEvent::Done(b.id));
    a.send(b.id, "one");
    b.wait_for_messages(&a, &[("one", State::Received)]);
}
