use std::net::UdpSocket;
use std::thread;
use std::time::{Duration, Instant};

use iroh::{EndpointAddr, SecretKey};
use tokio::task::JoinSet;

use super::*;
use birdnest::chat::{Frame, MAX_CHARS, State};
use birdnest::net::{
    ALPN, BAD_FRAME, DUPLICATE, NOT_READING, NetEvent, NetOptions, UNKNOWN_CONTACT, WRONG_VERSION,
};

#[test]
fn stranger_is_refused() {
    let mut a = Device::new();
    a.start();
    let addr = a.addr();
    by_hand(async {
        let stranger = endpoint(&SecretKey::generate()).await;
        // More than may be greeted at once: whoever has been refused makes room.
        for _ in 0..40 {
            let connection = stranger.connect(addr.clone(), ALPN).await.unwrap();
            assert_eq!(close_code(&connection).await, UNKNOWN_CONTACT);
        }
    });
    a.stop();
    assert!(a.seen().is_empty());
}

#[test]
fn oversized_frame_closes() {
    let (mut a, mut b) = paired();
    a.start();
    let secret = SecretKey::generate();
    a.add(secret.public(), sessions().0);
    let addr = a.addr();
    by_hand(async {
        let peer = endpoint(&secret).await;
        let mut bytes = encoded(&[HELLO]);
        bytes.extend((256 * 1024 + 1u32).to_le_bytes());
        let (connection, _send, _recv) = dial(&peer, &addr, &bytes).await;
        assert_eq!(close_code(&connection).await, BAD_FRAME);
    });

    b.start();
    a.finds(&b);
    a.send(b.id, "still here");
    b.wait_for_messages(&a, &[("still here", State::Received)]);
}

#[test]
fn broken_openings_close() {
    let mut a = Device::new();
    a.start();
    let secret = SecretKey::generate();
    a.add(secret.public(), sessions().0);
    let addr = a.addr();
    by_hand(async {
        let peer = endpoint(&secret).await;
        let no_hello = encoded(&[Frame::DeleteChat { id: [1; 16] }]);
        let undecodable = [1, 0, 0, 0, 0xff];
        let newer = encoded(&[Frame::Hello {
            version: 2,
            hidden: false,
            reach: Vec::new(),
        }]);
        for (first, code) in [
            (&no_hello[..], BAD_FRAME),
            (&undecodable, BAD_FRAME),
            (&(u32::MAX).to_le_bytes(), BAD_FRAME),
            (&newer, WRONG_VERSION),
        ] {
            let (connection, _send, _recv) = dial(&peer, &addr, first).await;
            assert_eq!(close_code(&connection).await, code);
        }
    });
    a.stop();
    assert!(a.seen().is_empty());
}

#[test]
fn silent_dialer_is_dropped() {
    let mut a = Device::new();
    a.start();
    let secret = SecretKey::generate();
    a.add(secret.public(), sessions().0);
    let addr = a.addr();
    by_hand(async {
        let peer = endpoint(&secret).await;
        let connection = peer.connect(addr, ALPN).await.unwrap();
        let start = Instant::now();
        assert_eq!(close_code(&connection).await, BAD_FRAME);
        // The idle timeout would come after 15 seconds.
        assert!(start.elapsed() < Duration::from_secs(10));
    });
}

#[test]
fn broken_answers_close() {
    let mut a = Device::new();
    a.start();
    let secret = SecretKey::generate();
    a.add(secret.public(), sessions().0);
    by_hand(async {
        let peer = endpoint(&secret).await;
        a.known.set_endpoint_info(peer.addr());
        for (answer, code) in [
            (
                encoded(&[Frame::Hello {
                    version: 2,
                    hidden: false,
                    reach: Vec::new(),
                }]),
                WRONG_VERSION,
            ),
            (encoded(&[Frame::DeleteChat { id: [1; 16] }]), BAD_FRAME),
            (Vec::new(), BAD_FRAME),
        ] {
            let (connection, mut send, _recv) = accept(&peer).await;
            let start = Instant::now();
            send.write_all(&answer).await.unwrap();
            assert_eq!(close_code(&connection).await, code);
            // The idle timeout would come after 15 seconds.
            assert!(start.elapsed() < Duration::from_secs(10));
        }
    });
    a.stop();
    assert!(a.seen().is_empty());
}

#[test]
fn unfinished_handshakes_are_limited() {
    let (mut a, mut b) = paired();
    let secret = SecretKey::generate();
    a.add(secret.public(), sessions().0);
    a.start();
    b.start();
    a.send(b.id, "one");
    let addr = a.addr();

    // Passes everything on to `a` and drops the answers, so no handshake gets through.
    let funnel = UdpSocket::bind("127.0.0.1:0").unwrap();
    funnel.set_read_timeout(Some(PATIENCE)).unwrap();
    let detour = EndpointAddr::new(a.id).with_ip_addr(funnel.local_addr().unwrap());
    let target = *addr.ip_addrs().next().unwrap();
    thread::spawn(move || {
        let mut packet = [0; 2048];
        while let Ok((length, from)) = funnel.recv_from(&mut packet) {
            if from != target {
                funnel.send_to(&packet[..length], target).unwrap();
            }
        }
    });

    by_hand(async {
        let stranger = endpoint(&SecretKey::generate()).await;
        let mut flood = JoinSet::new();
        for _ in 0..100 {
            let (stranger, detour) = (stranger.clone(), detour.clone());
            flood.spawn(async move {
                loop {
                    let _ = stranger.connect(detour.clone(), ALPN).await;
                }
            });
        }
        let peer = endpoint(&secret).await;
        let refusal = loop {
            if let Err(error) = peer.connect(addr.clone(), ALPN).await {
                break format!("{error:?}");
            }
        };
        assert!(
            refusal.contains("refused to accept a new connection"),
            "{refusal}"
        );

        // `a` still dials its own contacts.
        a.finds(&b);
        b.wait_for_messages(&a, &[("one", State::Received)]);
    });
}

/// Repeated requests must not pile up answers for a peer that reads none of them.
#[test]
fn deletion_flood_is_cut_off() {
    let mut a = Device::new();
    let secret = SecretKey::generate();
    a.add(secret.public(), sessions().0);
    let text = "👍".repeat(MAX_CHARS);
    for _ in 0..LARGE_BATCH {
        a.send(secret.public(), &text);
    }
    a.start();
    let addr = a.addr();
    by_hand(async {
        let peer = endpoint(&secret).await;
        let (connection, mut send, _recv) = dial(&peer, &addr, &encoded(&[HELLO])).await;
        let requests = encoded(&vec![Frame::DeleteChat { id: [1; 16] }; 1000]);
        while send.write_all(&requests).await.is_ok() {}
        assert_eq!(close_code(&connection).await, NOT_READING);
    });
}

#[test]
fn removed_contact_is_disconnected() {
    let (a, b) = connected();
    a.send(b.id, "one");
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
    a.account().remove_contact(&b.id).unwrap();
    a.flush(b.id);
    a.wait_for(NetEvent::Offline(b.id));
    assert!(a.account().peers().unwrap().is_empty());
    assert!(b.messages(&a).is_empty());
    assert_eq!(b.account().peers().unwrap(), [a.id]);
}

#[test]
fn refusal_ends_only_a_removed_contact() {
    let secret = SecretKey::generate();
    let (mut a, mut b) = (Device::new(), Device::with_secret(&secret));
    a.add(b.id, sessions().0);
    a.start();
    by_hand(async {
        let peer = endpoint(&secret).await;
        a.known.set_endpoint_info(peer.addr());
        // The next dial starts only after a refusal has been dealt with.
        for _ in 0..3 {
            let connection = peer.accept().await.unwrap().await.unwrap();
            assert_eq!(a.account().peers().unwrap(), [b.id]);
            connection.close(UNKNOWN_CONTACT, b"");
        }
        peer.close().await;
    });

    b.start();
    a.finds(&b);
    a.account().remove_contact(&b.id).unwrap();
    a.wait("the record ends", |account| {
        account.peers().unwrap().is_empty()
    });
    a.stop();
    assert!(a.seen().is_empty());
}

#[test]
fn dialing_at_once_leaves_a_working_connection() {
    let (mut a, mut b) = paired();
    let mut expected = Vec::new();
    for round in 0..8 {
        for device in [&mut a, &mut b] {
            device.start_with(NetOptions {
                mdns: false,
                known: Some(device.known.clone()),
                retry: Duration::from_millis(1),
                ..NetOptions::default()
            });
        }
        let texts = [format!("a{round}"), format!("b{round}")];
        a.finds(&b);
        b.finds(&a);
        a.wait_for(NetEvent::Online(b.id));
        b.wait_for(NetEvent::Online(a.id));
        a.send(b.id, &texts[0]);
        b.wait("a's message", |account| {
            messages(account, a.id).contains(&(texts[0].clone(), State::Received))
        });
        b.send(a.id, &texts[1]);
        a.wait("b's message", |account| {
            messages(account, b.id).contains(&(texts[1].clone(), State::Received))
        });
        expected.extend(texts);
        a.stop();
        b.stop();
        a.known.remove_endpoint_info(b.id);
        b.known.remove_endpoint_info(a.id);
    }
    for (device, peer) in [(&a, &b), (&b, &a)] {
        let texts: Vec<_> = device.messages(peer).into_iter().map(|m| m.0).collect();
        assert_eq!(texts, expected);
    }
}

#[test]
fn smaller_id_keeps_its_connection() {
    let mut secrets = [SecretKey::generate(), SecretKey::generate()];
    secrets.sort_by_key(|secret| secret.public());
    let [small, large] = &secrets;
    for (own, peer, peer_is_smaller) in [(large, small, true), (small, large, false)] {
        let mut a = Device::with_secret(own);
        a.add(peer.public(), sessions().0);
        let one = a.send(peer.public(), "one");
        a.start();
        let addr = a.addr();
        by_hand(async {
            let hello = encoded(&[HELLO]);
            let peer = endpoint(peer).await;
            a.known.set_endpoint_info(peer.addr());
            let (first, mut first_send, mut first_recv) = accept(&peer).await;
            first_send.write_all(&hello).await.unwrap();
            assert_eq!(message_id(&mut first_recv).await, one);

            let (second, _second_send, mut second_recv) = dial(&peer, &addr, &hello).await;
            if peer_is_smaller {
                assert_eq!(close_code(&first).await, DUPLICATE);
                assert_eq!(read(&mut second_recv).await, HELLO);
                assert_eq!(message_id(&mut second_recv).await, one);

                // Whoever dials again has lost the connection before.
                let (_third, _third_send, mut third_recv) = dial(&peer, &addr, &hello).await;
                assert_eq!(close_code(&second).await, DUPLICATE);
                assert_eq!(read(&mut third_recv).await, HELLO);
                assert_eq!(message_id(&mut third_recv).await, one);
                let two = a.send(peer.id(), "two");
                assert_eq!(message_id(&mut third_recv).await, two);
            } else {
                assert_eq!(close_code(&second).await, DUPLICATE);
                let two = a.send(peer.id(), "two");
                assert_eq!(message_id(&mut first_recv).await, two);
            }
            assert_eq!(a.seen(), [NetEvent::Online(peer.id())]);
        });
    }
}
