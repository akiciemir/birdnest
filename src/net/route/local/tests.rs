use std::sync::Mutex;

use iroh::address_lookup::memory::MemoryLookup;
use iroh::address_lookup::{AddressLookup, EndpointData};
use iroh::{EndpointAddr, SecretKey, TransportAddr};
use tokio::runtime;

use super::*;

#[test]
fn knows_local_addresses() {
    for (ip, local) in [
        ("127.0.0.1", true),
        ("10.0.0.1", true),
        ("11.0.0.1", false),
        ("172.15.255.255", false),
        ("172.16.0.1", true),
        ("172.31.255.255", true),
        ("172.32.0.1", false),
        ("192.168.1.20", true),
        ("192.169.1.20", false),
        ("169.254.7.7", true),
        ("100.63.255.255", false),
        ("100.64.0.1", true),
        ("100.127.255.255", true),
        ("100.128.0.1", false),
        ("8.8.8.8", false),
        ("0.0.0.0", false),
        ("255.255.255.255", false),
        ("224.0.0.251", false),
        ("::1", true),
        ("::", false),
        ("fe80::1", true),
        ("febf::1", true),
        ("fec0::1", false),
        ("fc00::1", true),
        ("fdff::1", true),
        ("fe00::1", false),
        ("2001:4860:4860::8888", false),
        ("ff02::fb", false),
        ("64:ff9b::a00:1", false),
        ("::10.0.0.1", false),
        ("::ffff:192.168.1.20", true),
        ("::ffff:8.8.8.8", false),
    ] {
        assert_eq!(is_local(ip.parse().unwrap()), local, "{ip}");
    }
}

#[test]
fn finds_and_announces_only_local_addresses() {
    let ip = |addr: &str| TransportAddr::Ip(addr.parse().unwrap());
    let relay = TransportAddr::Relay("https://relay.example".parse().unwrap());
    let local = [ip("192.168.1.20:7"), ip("[fe80::1]:7")];
    let foreign = [relay, ip("8.8.8.8:7"), ip("[2001:db8::1]:7")];
    let id = SecretKey::generate().public();
    let announced = EndpointAddr::from_parts(id, local.iter().chain(&foreign).cloned());
    let lookup = LocalOnly(MemoryLookup::from_endpoint_info([announced]));

    let runtime = runtime::Builder::new_current_thread().build().unwrap();
    let items: Vec<_> = runtime.block_on(lookup.resolve(id).unwrap().collect());
    assert_eq!(items.len(), 1);
    let found = items[0].as_ref().unwrap().to_endpoint_addr();
    assert_eq!(found, EndpointAddr::from_parts(id, local.clone()));

    #[derive(Debug, Default)]
    struct Announced(Mutex<Vec<TransportAddr>>);
    impl AddressLookup for Announced {
        fn publish(&self, data: &EndpointData) {
            self.0.lock().unwrap().extend(data.addrs().cloned());
        }
    }
    let lookup = LocalOnly(Announced::default());
    lookup.publish(&local.iter().chain(&foreign).cloned().collect());
    assert_eq!(*lookup.0.0.lock().unwrap(), local);
}
