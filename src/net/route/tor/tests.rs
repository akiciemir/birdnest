use curve25519_dalek::{EdwardsPoint, Scalar};
use data_encoding::BASE32_NOPAD;
use iroh::SecretKey;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader, DuplexStream, duplex};
use tokio::runtime::Builder;

use super::control::Control;
use super::onion::{Onion, OnionKey};
use super::socks;

fn run<T>(work: impl Future<Output = T>) -> T {
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    runtime.block_on(work)
}

/// A real address, so the checksum is not only checked against itself.
#[test]
fn host_names_are_those_of_tor() {
    let known = "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad";
    let bytes = BASE32_NOPAD
        .decode(known.to_uppercase().as_bytes())
        .unwrap();
    let onion = Onion::from_bytes(bytes[..32].try_into().unwrap());
    assert_eq!(onion.host(), format!("{known}.onion"));
}

#[test]
fn onion_key_comes_from_the_identity_but_hides_it() {
    let identity = SecretKey::from_bytes(&[1; 32]);
    let key = OnionKey::of(&identity);
    assert_eq!(key.onion(), OnionKey::of(&identity).onion());
    assert_ne!(key.onion().as_bytes(), identity.public().as_bytes());
    assert_ne!(
        key.onion(),
        OnionKey::of(&SecretKey::from_bytes(&[2; 32])).onion()
    );
    // Tor gets a key that belongs to the address.
    let expanded = key.expanded();
    let scalar = Scalar::from_bytes_mod_order(expanded[..32].try_into().unwrap());
    let public = EdwardsPoint::mul_base(&scalar).compress();
    assert_eq!(public.as_bytes(), key.onion().as_bytes());
    assert_eq!(
        format!("{key:?} {:?}", key.onion()),
        "OnionKey(..) Onion(..)"
    );
}

/// Answers each command of the client and returns what it was asked.
async fn answer(server: DuplexStream, answers: &[&str]) -> Vec<String> {
    let mut server = BufReader::new(server);
    let mut asked = Vec::new();
    for answer in answers {
        let mut line = String::new();
        server.read_line(&mut line).await.unwrap();
        asked.push(line.trim_end().to_owned());
        server.write_all(answer.as_bytes()).await.unwrap();
    }
    asked
}

#[test]
fn talks_to_the_control_port() {
    let (client, server) = duplex(4096);
    let key = OnionKey::of(&SecretKey::from_bytes(&[1; 32]));
    let work = async {
        let mut control = Control::log_in(client, &[0xab, 0xcd]).await.unwrap();
        assert_eq!(control.progress().await.unwrap(), 45);
        assert_eq!(
            control.socks().await.unwrap(),
            "127.0.0.1:9150".parse().unwrap()
        );
        control
            .host(&key, 1, "127.0.0.1:7".parse().unwrap())
            .await
            .unwrap();
        assert!(control.is_live().await);
        assert!(!control.is_live().await);
        assert!(control.progress().await.is_err(), "a refusal is an error");
        assert!(control.is_live().await, "an unknown question says nothing");
    };
    let answers = [
        "250 OK\r\n",
        "250 OK\r\n",
        "250-status/bootstrap-phase=NOTICE BOOTSTRAP PROGRESS=45 TAG=x SUMMARY=\"y\"\r\n250 OK\r\n",
        "250-net/listeners/socks=\"127.0.0.1:9150\"\r\n250 OK\r\n",
        "250-ServiceID=abc\r\n250 OK\r\n",
        "250-network-liveness=up\r\n250 OK\r\n",
        "250-network-liveness=down\r\n250 OK\r\n",
        "552 Unrecognized key\r\n",
        "552 Unrecognized key\r\n",
    ];
    let ((), asked) = run(async { tokio::join!(work, answer(server, &answers)) });
    assert_eq!(asked[0], "AUTHENTICATE ABCD");
    assert_eq!(asked[1], "TAKEOWNERSHIP");
    assert!(asked[4].starts_with("ADD_ONION ED25519-V3:"));
    assert!(asked[4].ends_with(" Port=1,127.0.0.1:7"));
}

#[test]
fn asks_the_proxy_for_a_host() {
    let (mut client, mut server) = duplex(4096);
    let proxy = async {
        let mut asked = Vec::new();
        for (length, answer) in [
            (3, &[5, 2][..]),
            (7, &[1, 0]),
            (4 + 1 + 5 + 2, &[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]),
        ] {
            let mut part = vec![0; length];
            server.read_exact(&mut part).await.unwrap();
            asked.push(part);
            server.write_all(answer).await.unwrap();
        }
        server.write_all(b"hello").await.unwrap();
        asked
    };
    let work = async {
        socks::connect(&mut client, "who", "a.oni", 1)
            .await
            .unwrap();
        let mut text = [0; 5];
        client.read_exact(&mut text).await.unwrap();
        assert_eq!(&text, b"hello", "nothing of the stream is swallowed");
    };
    let ((), asked) = run(async { tokio::join!(work, proxy) });
    assert_eq!(asked[1], b"\x01\x03who\x01x");
    assert_eq!(asked[2], b"\x05\x01\x00\x03\x05a.oni\x00\x01");
}

#[test]
fn a_refusing_proxy_is_an_error() {
    let (mut client, mut server) = duplex(4096);
    let refusal = async {
        server.read_exact(&mut [0; 3]).await.unwrap();
        server.write_all(&[5, 0xff]).await.unwrap();
    };
    let work = async { socks::connect(&mut client, "who", "a.oni", 1).await };
    let (result, ()) = run(async { tokio::join!(work, refusal) });
    assert!(result.is_err());
}
