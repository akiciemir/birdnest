use std::thread;

use birdnest::net::{Way, WayState};
use birdnest::pair::ContactCode;

use super::cloud::Cloud;
use super::*;

/// Without the local network, so everything goes through the cloud.
fn start_far(device: &mut Device, cloud: &Cloud) {
    device.start_with(NetOptions {
        lan: false,
        mdns: false,
        retry: RETRY,
        far: vec![(Way::Tor, cloud.carrier())],
        ..NetOptions::default()
    });
}

pub(super) fn start_both_ways(device: &mut Device, cloud: &Cloud) {
    device.start_with(NetOptions {
        mdns: false,
        known: Some(device.known.clone()),
        retry: RETRY,
        far: vec![(Way::Tor, cloud.carrier())],
        ..NetOptions::default()
    });
}

fn code(device: &Device) -> ContactCode {
    device.net().code().unwrap().clone()
}

#[test]
fn contacts_who_met_once_talk_from_afar() {
    let cloud = Cloud::default();
    let (mut a, mut b) = paired();
    start_both_ways(&mut a, &cloud);
    start_both_ways(&mut b, &cloud);
    a.finds(&b);
    b.finds(&a);
    a.send(b.id, "near");
    a.wait_for_messages(&b, &[("near", State::Delivered)]);
    a.stop();
    b.stop();

    // Now they are in different places.
    start_far(&mut a, &cloud);
    start_far(&mut b, &cloud);
    assert!(a.net().addr().is_none());
    a.send(b.id, "far");
    b.wait_for_messages(&a, &[("near", State::Received), ("far", State::Received)]);
    b.send(a.id, "answer");
    let answer = ("answer", State::Received);
    let both = [
        ("near", State::Delivered),
        ("far", State::Delivered),
        answer,
    ];
    a.wait_for_messages(&b, &both);
}

/// No other way is taken when Tor fails.
#[test]
fn messages_wait_while_tor_is_down() {
    let cloud = Cloud::default();
    let (mut a, mut b) = paired();
    start_both_ways(&mut a, &cloud);
    start_both_ways(&mut b, &cloud);
    a.finds(&b);
    b.finds(&a);
    a.wait_for(NetEvent::Way(Way::Tor, WayState::Ready));
    a.send(b.id, "one");
    a.wait_for_messages(&b, &[("one", State::Delivered)]);
    a.stop();
    b.stop();

    cloud.set_down(true);
    start_far(&mut a, &cloud);
    start_far(&mut b, &cloud);
    a.send(b.id, "two");
    thread::sleep(Duration::from_secs(2));
    let waiting = [("one", State::Delivered), ("two", State::Waiting)];
    a.wait_for_messages(&b, &waiting);
    cloud.set_down(false);
    a.wait_for_messages(&b, &[("one", State::Delivered), ("two", State::Delivered)]);
}

#[test]
fn pairs_from_afar() {
    let cloud = Cloud::default();
    let (mut a, mut b) = (Device::named("Ali"), Device::named("Ece"));
    for device in [&mut a, &mut b] {
        start_far(device, &cloud);
        device.net().pairing(true);
    }
    // As the users would do it, one after the other.
    a.net().pair_far(code(&b));
    thread::sleep(Duration::from_secs(1));
    b.net().pair_far(code(&a));
    assert_eq!(a.number(&b), b.number(&a));
    a.net().pair_confirm(b.id, None);
    b.net().pair_confirm(a.id, None);
    assert_eq!(a.progress(), PairEvent::Done(b.id));
    assert_eq!(b.progress(), PairEvent::Done(a.id));
    assert_eq!(a.contacts(), [(b.id, "Ece".into())]);
    b.send(a.id, "hello");
    b.wait_for_messages(&a, &[("hello", State::Delivered)]);
}

/// Neither side may drop its own call for one that the other drops as well.
#[test]
fn pairs_from_afar_when_both_call_at_once() {
    let cloud = Cloud::default();
    let (mut a, mut b) = (Device::named("Ali"), Device::named("Ece"));
    for device in [&mut a, &mut b] {
        start_far(device, &cloud);
        device.net().pairing(true);
    }
    let (to_a, to_b) = (code(&a), code(&b));
    a.net().pair_far(to_b);
    b.net().pair_far(to_a);
    assert_eq!(a.number(&b), b.number(&a));
}

/// The code alone is worth nothing: neither a number nor the name comes back.
#[test]
fn strangers_are_refused_until_their_code_is_entered() {
    let cloud = Cloud::default();
    let (mut a, mut b) = (Device::named("Ali"), Device::named("Ece"));
    for device in [&mut a, &mut b] {
        start_far(device, &cloud);
        device.net().pairing(true);
    }
    b.net().pair_far(code(&a));
    thread::sleep(Duration::from_secs(6));
    let is_pairing = |event: &NetEvent| matches!(event, NetEvent::Pair(_));
    assert!(!a.seen().iter().any(is_pairing));
    assert!(!b.seen().iter().any(is_pairing), "b goes on calling");

    a.net().pair_far(code(&b));
    assert_eq!(a.number(&b), b.number(&a));
    // Whoever says no ends it for both.
    a.net().pair_cancel();
    assert_eq!(b.progress(), PairEvent::Failed);
    thread::sleep(Duration::from_secs(1));
    assert!(a.contacts().is_empty() && b.contacts().is_empty());
}

#[test]
fn secret_account_stays_off_the_local_network() {
    let cloud = Cloud::default();
    let mut a = Device::with_profile(&SecretKey::generate(), "Ali", Mode::Secret);
    a.start_with(NetOptions {
        mdns: false,
        far: vec![
            (Way::Bluetooth, cloud.carrier()),
            (Way::Tor, cloud.carrier()),
        ],
        ..NetOptions::default()
    });
    assert!(a.net().addr().is_none());
    a.wait_for(NetEvent::Way(Way::Tor, WayState::Ready));
    a.stop();
    let bluetooth = |event: &NetEvent| matches!(event, NetEvent::Way(Way::Bluetooth, _));
    assert!(!a.seen().iter().any(bluetooth));
}
