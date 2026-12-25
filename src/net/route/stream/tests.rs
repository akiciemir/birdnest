use std::time::Duration;

use iroh::endpoint::presets;
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey, TransportAddr};
use tokio::io::{DuplexStream, duplex};
use tokio::runtime::Builder;
use tokio::time::timeout;

use super::*;

const KIND: u64 = 7;
const ALPN: &[u8] = b"test";
const PATIENCE: Duration = Duration::from_secs(30);

fn run(work: impl Future<Output = ()>) {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(async { timeout(PATIENCE, work).await.expect("timed out") });
}

async fn endpoint(streams: &Streams) -> Endpoint {
    let builder = Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .clear_ip_transports()
        .add_custom_transport(Arc::new(streams.clone()))
        .secret_key(SecretKey::generate())
        .alpns(vec![ALPN.to_vec()]);
    builder.bind().await.unwrap()
}

fn at(id: EndpointId, address: CustomAddr) -> EndpointAddr {
    EndpointAddr::from_parts(id, [TransportAddr::Custom(address)])
}

/// Two devices, the first of which knows the way to the second.
fn joined() -> (Streams, Streams, CustomAddr) {
    let (a, b) = (Streams::new(KIND), Streams::new(KIND));
    let to_b = a.address(&[2; 32], b"b");
    let (near, far) = duplex(64 * 1024);
    a.carry(to_b.clone(), near);
    b.accept(far);
    (a, b, to_b)
}

#[test]
fn carries_a_connection() {
    run(async {
        let (a, b, to_b) = joined();
        let (one, two) = (endpoint(&a).await, endpoint(&b).await);
        let answer = async {
            let connection = two.accept().await.unwrap().await.unwrap();
            assert_eq!(connection.remote_id(), one.id());
            let (mut send, mut recv) = connection.accept_bi().await.unwrap();
            let text = recv.read_to_end(1 << 20).await.unwrap();
            send.write_all(&text).await.unwrap();
            send.finish().unwrap();
            connection.closed().await;
        };
        let ask = async {
            let connection = one.connect(at(two.id(), to_b), ALPN).await.unwrap();
            let (mut send, mut recv) = connection.open_bi().await.unwrap();
            // More than fits into the queues at once.
            let text = vec![7; 300_000];
            send.write_all(&text).await.unwrap();
            send.finish().unwrap();
            assert_eq!(recv.read_to_end(1 << 20).await.unwrap(), text);
            connection.close(0u32.into(), b"");
        };
        tokio::join!(answer, ask);
    });
}

/// iroh tells the peer every IP address it knows of itself.
#[test]
fn knows_no_ip_address() {
    run(async {
        let endpoint = endpoint(&Streams::new(KIND)).await;
        assert!(endpoint.bound_sockets().is_empty());
        assert!(endpoint.addr().is_empty(), "{:?}", endpoint.addr());
    });
}

async fn is_closed(stream: &mut DuplexStream) -> bool {
    matches!(stream.read(&mut [0; 16]).await, Ok(0) | Err(_))
}

#[test]
fn broken_lengths_end_the_stream() {
    run(async {
        let too_long = (MAX_PACKET as u16 + 1).to_be_bytes();
        for length in [[0, 0], too_long] {
            let streams = Streams::new(KIND);
            let (near, mut far) = duplex(1024);
            let address = streams.address(&[1; 32], b"x");
            streams.carry(address.clone(), near);
            assert!(streams.is_open(&address));
            far.write_all(&length).await.unwrap();
            assert!(is_closed(&mut far).await);
            while streams.is_open(&address) {
                tokio::task::yield_now().await;
            }
        }
    });
}

/// The addresses of the streams that others have opened, oldest first.
fn incoming(streams: &Streams) -> Vec<CustomAddr> {
    let open = streams.0.open();
    let mut lines: Vec<_> = open.iter().map(|(to, line)| (line.number, to)).collect();
    lines.sort_by_key(|(number, _)| *number);
    lines.into_iter().map(|(_, to)| to.clone()).collect()
}

fn accept(streams: &Streams) -> DuplexStream {
    let (near, far) = duplex(64);
    streams.accept(near);
    far
}

/// Holding all places must not keep anybody else out.
#[test]
fn the_oldest_stranger_makes_room() {
    run(async {
        let streams = Streams::new(KIND);
        let mut friend = accept(&streams);
        streams.keep(&incoming(&streams)[0], [1; 32]);
        let mut others: Vec<_> = (0..MAX_STRANGE).map(|_| accept(&streams)).collect();
        let before = incoming(&streams);
        assert_eq!(before.len(), 1 + MAX_STRANGE);

        let _new = accept(&streams);
        assert!(is_closed(&mut others[0]).await);
        let after = incoming(&streams);
        assert_eq!(after.len(), before.len());
        assert!(after.contains(&before[0]), "the friend stays");
        assert!(!after.contains(&before[1]));
        friend.write_all(&[0, 1, 7]).await.unwrap();
    });
}

#[test]
fn streams_are_limited_even_for_friends() {
    run(async {
        let streams = Streams::new(KIND);
        let mut held = Vec::new();
        for number in 0..MAX_OPEN {
            held.push(accept(&streams));
            let mut friend = [0; 32];
            friend[..8].copy_from_slice(&(number as u64).to_be_bytes());
            streams.keep(incoming(&streams).last().unwrap(), friend);
        }
        assert!(is_closed(&mut accept(&streams)).await);
        assert_eq!(incoming(&streams).len(), MAX_OPEN);
    });
}

/// One contact must not take the places of all others.
#[test]
fn one_friend_keeps_only_the_newest_streams() {
    run(async {
        let streams = Streams::new(KIND);
        let _other = accept(&streams);
        streams.keep(&incoming(&streams)[0], [2; 32]);
        let mut held = Vec::new();
        for _ in 0..5 {
            held.push(accept(&streams));
            streams.keep(incoming(&streams).last().unwrap(), [1; 32]);
        }
        assert_eq!(incoming(&streams).len(), 1 + MAX_OF_ONE);
        assert!(is_closed(&mut held[0]).await);
        held[4].write_all(&[0, 1, 7]).await.unwrap();
    });
}

/// Empty streams must not push out somebody who is being greeted.
#[test]
fn whoever_is_greeted_goes_last() {
    run(async {
        let streams = Streams::new(KIND);
        let _slow = accept(&streams);
        let slow = incoming(&streams)[0].clone();
        let greeting = tokio::spawn(std::future::pending::<()>());
        streams.add_greeting(&slow, greeting.abort_handle());
        let _others: Vec<_> = (0..2 * MAX_STRANGE).map(|_| accept(&streams)).collect();
        assert!(streams.is_open(&slow));
        assert_eq!(incoming(&streams).len(), MAX_STRANGE);
    });
}

#[test]
fn greetings_belong_to_their_stream() {
    run(async {
        let streams = Streams::new(KIND);
        let (_one, _two) = (accept(&streams), accept(&streams));
        let [one, two] = incoming(&streams).try_into().unwrap();
        let mut greetings = Vec::new();
        for _ in 0..MAX_GREETINGS {
            assert!(streams.has_room(&one));
            let greeting = tokio::spawn(std::future::pending::<()>());
            streams.add_greeting(&one, greeting.abort_handle());
            greetings.push(greeting);
        }
        assert!(!streams.has_room(&one));
        assert!(streams.has_room(&two), "others are not held up");

        greetings.pop().unwrap().abort();
        tokio::task::yield_now().await;
        assert!(streams.has_room(&one));
        streams.close(&one);
        assert!(greetings.pop().unwrap().await.unwrap_err().is_cancelled());
        assert!(!streams.has_room(&one));
    });
}

#[test]
fn a_new_stream_replaces_the_old_one() {
    run(async {
        let streams = Streams::new(KIND);
        let address = streams.address(&[1; 32], b"x");
        let (near, mut old) = duplex(64);
        streams.carry(address.clone(), near);
        let (near, _new) = duplex(64);
        streams.carry(address.clone(), near);
        assert!(is_closed(&mut old).await);
        tokio::task::yield_now().await;
        assert!(
            streams.is_open(&address),
            "the end of the old one counts only for itself"
        );
    });
}
