use std::net::UdpSocket;
use std::panic::resume_unwind;
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use iroh::{EndpointAddr, SecretKey};

use super::cloud::Cloud;
use super::far::start_both_ways;
use super::*;
use birdnest::chat::{Frame, MAX_CHARS, State};
use birdnest::net::{NetEvent, NetOptions};
use birdnest::store::Mode;

#[test]
fn message_crosses() {
    let (mut a, mut b) = connected();
    let start = Instant::now();
    a.send(b.id, "Akşam 8 👍");
    b.wait_for_messages(&a, &[("Akşam 8 👍", State::Received)]);
    a.wait_for_messages(&b, &[("Akşam 8 👍", State::Delivered)]);
    assert!(start.elapsed() < Duration::from_secs(5));

    a.stop();
    b.wait_for(NetEvent::Offline(a.id));
    b.stop();
    for (device, peer) in [(&a, b.id), (&b, a.id)] {
        let expected = [
            NetEvent::Online(peer),
            NetEvent::Changed(peer),
            NetEvent::Offline(peer),
        ];
        assert_eq!(device.seen(), expected);
        assert_eq!(device.wakes.load(Ordering::SeqCst), expected.len());
    }
}

#[test]
fn hidden_peer_is_never_online() {
    let cloud = Cloud::default();
    let secret = SecretKey::generate();
    let mut a = Device::new();
    let mut b = Device::with_profile(&secret, "Ece", Mode::Secret);
    let (outbound, inbound) = sessions();
    a.add(b.id, outbound);
    b.add(a.id, inbound);
    let reach = [(1, cloud.carrier().address(&secret).unwrap())];
    a.account().set_reach(&b.id, &reach).unwrap();
    start_both_ways(&mut a, &cloud);
    start_both_ways(&mut b, &cloud);
    a.send(b.id, "one");
    b.wait_for_messages(&a, &[("", State::Received)]);
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
    assert!(a.account().contacts().unwrap()[0].hidden);
    assert!(!b.account().contacts().unwrap()[0].hidden);
    b.stop();
    let changed = NetEvent::Changed(b.id);
    a.wait_for(changed.clone());
    let addr = a.addr();
    // The same peer, no longer hidden.
    by_hand(async {
        let endpoint = endpoint(&secret).await;
        let mut link = dial(&endpoint, &addr, &encoded(&[HELLO])).await;
        assert!(matches!(read(&mut link.2).await, Frame::Hello { .. }));
        assert!(!a.account().contacts().unwrap()[0].hidden);
        a.wait_for(NetEvent::Online(b.id));
        endpoint.close().await;
    });
    a.stop();
    let online = |event: &&NetEvent| matches!(event, NetEvent::Online(_));
    assert_eq!(a.seen().iter().filter(online).count(), 1);
    assert_eq!(b.seen().iter().filter(online).count(), 0);
    let offline = NetEvent::Offline(a.id);
    assert!(a.seen().contains(&changed) && !b.seen().contains(&offline));
}

#[test]
fn waits_for_peer() {
    let (mut a, mut b) = paired();
    a.start();
    a.send(b.id, "one");
    a.send(b.id, "two");
    b.start();
    a.finds(&b);
    b.wait_for_messages(&a, &[("one", State::Received), ("two", State::Received)]);
    a.wait_for_messages(&b, &[("one", State::Delivered), ("two", State::Delivered)]);
}

#[test]
fn recovers_after_drop() {
    let (a, mut b) = connected();
    b.stop();
    a.wait_for(NetEvent::Offline(b.id));
    a.send(b.id, "one");
    b.start();
    a.finds(&b);
    b.wait_for_messages(&a, &[("one", State::Received)]);
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
}

/// The peer goes to sleep or leaves the network, so nothing closes the connection.
#[test]
fn recovers_after_silence() {
    let secret = SecretKey::generate();
    let (mut a, mut b) = (Device::new(), Device::with_secret(&secret));
    let (outbound, inbound) = sessions();
    a.add(b.id, outbound);
    b.add(a.id, inbound);
    a.start();
    let one = a.send(b.id, "one");
    let addr = a.addr();
    let runtime = runtime();
    // Nothing answers here once this has returned.
    let _asleep = runtime.block_on(async {
        let endpoint = endpoint(&secret).await;
        let mut link = dial(&endpoint, &addr, &encoded(&[HELLO])).await;
        assert_eq!(read(&mut link.2).await, HELLO);
        assert_eq!(message_id(&mut link.2).await, one);
        (endpoint, link)
    });
    let start = Instant::now();
    a.wait_for(NetEvent::Offline(b.id));
    // 15 seconds, or 20 if a keep-alive went out in between.
    assert!(start.elapsed() < Duration::from_secs(25));
    b.start();
    a.finds(&b);
    b.wait_for_messages(&a, &[("one", State::Received)]);
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
}

/// Batch first, then answers; everything again after a DeleteChat; nothing twice otherwise.
#[test]
fn frames_keep_their_order() {
    let mut a = Device::new();
    a.start();
    let secret = SecretKey::generate();
    let peer_id = secret.public();
    a.add(peer_id, sessions().0);
    let one = a.send(peer_id, "one");
    let addr = a.addr();
    by_hand(async {
        let peer = endpoint(&secret).await;
        let delete_chat = Frame::DeleteChat { id: [1; 16] };
        let opening = encoded(&[HELLO, delete_chat]);
        let (_connection, mut send, mut recv) = dial(&peer, &addr, &opening).await;
        assert_eq!(read(&mut recv).await, HELLO);
        assert_eq!(message_id(&mut recv).await, one);
        assert_eq!(read(&mut recv).await, Frame::Ack { id: [1; 16] });
        assert_eq!(message_id(&mut recv).await, one);

        let two = a.send(peer_id, "two");
        assert_eq!(message_id(&mut recv).await, two);

        // A message that comes after its own deletion makes us ask for the deletion again.
        let late = Frame::Message {
            id: [2; 16],
            session: String::new(),
            kind: 0,
            body: Vec::new(),
        };
        let delete = Frame::Delete {
            id: [3; 16],
            target: [2; 16],
        };
        send.write_all(&encoded(&[delete, late])).await.unwrap();
        assert_eq!(read(&mut recv).await, Frame::Ack { id: [3; 16] });
        assert_eq!(read(&mut recv).await, Frame::Ack { id: [2; 16] });
        let again = read(&mut recv).await;
        assert!(matches!(again, Frame::Delete { target, .. } if target == [2; 16]));

        a.flush(peer_id);
        let last = Frame::Delete {
            id: [4; 16],
            target: [5; 16],
        };
        let answers = [Frame::Ack { id: one }, last];
        send.write_all(&encoded(&answers)).await.unwrap();
        assert_eq!(read(&mut recv).await, Frame::Ack { id: [4; 16] });
    });
}

#[test]
fn large_batches_cross() {
    let (mut a, mut b) = paired();
    let text = "👍".repeat(MAX_CHARS);
    for (from, to) in [(&a, &b), (&b, &a)] {
        for _ in 0..LARGE_BATCH {
            from.send(to.id, &text);
        }
    }
    a.start();
    b.start();
    a.finds(&b);
    for (device, peer) in [(&a, &b), (&b, &a)] {
        device.wait("everything delivered both ways", |account| {
            let all = messages(account, peer.id);
            let count = |state| all.iter().filter(|(_, s)| *s == state).count();
            (count(State::Delivered), count(State::Received)) == (LARGE_BATCH, LARGE_BATCH)
        });
    }
}

#[test]
fn both_sides_delete_the_chat() {
    for reconnect in [false, true] {
        let (mut a, mut b) = connected();
        a.send(b.id, "old");
        a.wait_for_messages(&b, &[("old", State::Delivered)]);
        if reconnect {
            a.stop();
            b.stop();
        }
        {
            let (mut a_account, mut b_account) = (a.account(), b.account());
            a_account.delete_chat(&b.id).unwrap();
            b_account.delete_chat(&a.id).unwrap();
            a_account.send(&b.id, "from a").unwrap();
            b_account.send(&a.id, "from b").unwrap();
        }
        if reconnect {
            a.start();
            b.start();
            a.finds(&b);
        } else {
            a.flush(b.id);
            b.flush(a.id);
        }
        a.wait_for_messages(
            &b,
            &[("from a", State::Delivered), ("from b", State::Received)],
        );
        b.wait_for_messages(
            &a,
            &[("from b", State::Delivered), ("from a", State::Received)],
        );
        for (device, peer) in [(&a, b.id), (&b, a.id)] {
            device.wait("nothing left to send", |account| {
                account.pending(&peer).unwrap().is_empty()
            });
        }
    }
}

#[test]
fn failed_write_is_tried_again() {
    let (a, b) = connected();
    let db = rusqlite::Connection::open(b.dir.path().join("1.db")).unwrap();
    db.pragma_update(None, "cipher_log_level", "NONE").unwrap();
    let key = format!("x'{}'", "01".repeat(32));
    db.pragma_update(None, "key", key).unwrap();
    db.execute_batch(
        "CREATE TRIGGER refuse BEFORE INSERT ON message
         BEGIN SELECT RAISE(ABORT, 'refused'); END",
    )
    .unwrap();
    a.send(b.id, "one");
    b.wait_for(NetEvent::Offline(a.id));
    assert_eq!(a.messages(&b), [("one".into(), State::Waiting)]);

    db.execute_batch("DROP TRIGGER refuse").unwrap();
    b.wait_for_messages(&a, &[("one", State::Received)]);
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
}

#[test]
fn stopping_releases_the_account() {
    for by_drop in [false, true] {
        let (mut a, _b) = connected();
        // Somebody who never answers keeps a dial open.
        let silent = UdpSocket::bind("127.0.0.1:0").unwrap();
        let absent = SecretKey::generate().public();
        a.add(absent, sessions().0);
        let addr = EndpointAddr::new(absent).with_ip_addr(silent.local_addr().unwrap());
        a.known.set_endpoint_info(addr);
        silent.set_read_timeout(Some(PATIENCE)).unwrap();
        silent.recv(&mut [0; 2048]).unwrap();

        if by_drop {
            drop(a.net.take());
        } else {
            a.stop();
        }
        assert_eq!(Arc::strong_count(&a.account), 1);
    }
}

#[test]
fn poisoned_account_closes_down() {
    let (mut a, b) = connected();
    let account = a.account.clone();
    let holder = thread::spawn(move || {
        let _guard = account.lock();
        resume_unwind(Box::new(()));
    });
    assert!(holder.join().is_err());
    b.wait_for(NetEvent::Offline(a.id));
    a.wait_for(NetEvent::Offline(b.id));
    a.stop();
    assert_eq!(Arc::strong_count(&a.account), 1);
}

#[test]
#[ignore = "needs a real network, run it by hand"]
fn finds_peer_with_mdns() {
    let (mut a, mut b) = paired();
    for device in [&mut a, &mut b] {
        device.start_with(NetOptions {
            retry: RETRY,
            ..NetOptions::default()
        });
    }
    a.send(b.id, "one");
    b.wait_for_messages(&a, &[("one", State::Received)]);
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
}
