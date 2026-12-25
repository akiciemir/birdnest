use std::thread;

use birdnest::net::{Tor, Way, WayState};

use super::*;

/// Finding a new address in the Tor network can take minutes.
const LONG: Duration = Duration::from_secs(600);
const QUIET: Duration = Duration::from_secs(180);

/// A device that only Tor reaches, and what it reports with the time.
struct Far {
    device: Device,
    name: &'static str,
    begin: Instant,
}

impl Far {
    fn new(name: &'static str, begin: Instant) -> Far {
        let device = Device::named(name);
        Far {
            device,
            name,
            begin,
        }
    }

    fn start(&mut self) {
        let tor = Tor::find(self.device.dir.path().join("tor"));
        let tor = tor.expect("tor.exe has to be beside this test program");
        self.device.start_with(NetOptions {
            lan: false,
            mdns: false,
            far: vec![(Way::Tor, Arc::new(tor))],
            ..NetOptions::default()
        });
    }

    fn say(&self, what: &str) {
        let at = self.begin.elapsed().as_secs_f32();
        println!("{at:7.1} s  {}: {what}", self.name);
    }

    fn next(&self) -> Option<NetEvent> {
        let event = self.device.events.recv_timeout(Duration::from_millis(50));
        let event = event.ok()?;
        self.say(&format!("{event:?}"));
        Some(event)
    }

    fn ready(&self) {
        let end = Instant::now() + LONG;
        while self.next() != Some(NetEvent::Way(Way::Tor, WayState::Ready)) {
            assert!(Instant::now() < end, "Tor is not ready");
        }
    }
}

/// Runs both until the condition holds, so that the events of both are seen as they come.
fn both(a: &Far, b: &Far, what: &str, mut done: impl FnMut(Option<NetEvent>) -> bool) {
    let end = Instant::now() + LONG;
    loop {
        for far in [a, b] {
            let event = far.next();
            if done(event) {
                return a.say(what);
            }
        }
        assert!(Instant::now() < end, "timed out: {what}");
    }
}

fn deliver(from: &Far, to: &Far, text: &str) {
    let begin = Instant::now();
    from.device.send(to.device.id, text);
    both(from, to, text, |_| {
        let messages = from.device.messages(&to.device);
        messages.contains(&(text.into(), State::Delivered))
    });
    from.say(&format!(
        "\"{text}\" took {:.1} s",
        begin.elapsed().as_secs_f32()
    ));
}

/// Pairing, messages, a long silence and a restart over the real network.
#[test]
#[ignore = "needs the Tor network and tor.exe beside the test program, run it by hand"]
fn over_the_real_tor_network() {
    let begin = Instant::now();
    let (mut a, mut b) = (Far::new("Ali", begin), Far::new("Ece", begin));
    a.start();
    b.start();
    a.ready();
    b.ready();
    let code = |far: &Far| far.device.net().code().unwrap().clone();
    for (far, other) in [(&a, code(&b)), (&b, code(&a))] {
        far.device.net().pairing(true);
        far.device.net().pair_far(other);
    }
    let mut numbers = Vec::new();
    both(&a, &b, "both see a number", |event| {
        if let Some(NetEvent::Pair(PairEvent::Number { number, .. })) = event {
            numbers.push(number);
        }
        numbers.len() == 2
    });
    assert_eq!(numbers[0], numbers[1]);
    a.device.net().pair_confirm(b.device.id, None);
    b.device.net().pair_confirm(a.device.id, None);
    let mut done = 0;
    both(&a, &b, "both are contacts", |event| {
        done += usize::from(matches!(event, Some(NetEvent::Pair(PairEvent::Done(_)))));
        done == 2
    });
    for far in [&a, &b] {
        far.device.net().pairing(false);
    }
    for text in ["one", "two", "three"] {
        deliver(&a, &b, text);
        deliver(&b, &a, &format!("{text} back"));
    }

    a.say("silence");
    let end = Instant::now() + QUIET;
    let mut lost = 0;
    both(&a, &b, "after the silence", |event| {
        lost += usize::from(matches!(event, Some(NetEvent::Offline(_))));
        Instant::now() > end
    });
    a.say(&format!("connection lost {lost} times"));
    deliver(&b, &a, "after the silence");

    a.device.stop();
    let begin = Instant::now();
    both(&b, &b, "the goodbye has come", |event| {
        matches!(event, Some(NetEvent::Offline(_)))
    });
    assert!(begin.elapsed() < Duration::from_secs(10));
    b.device.send(a.device.id, "while away");
    thread::sleep(Duration::from_secs(20));
    a.say("starts again");
    a.start();
    both(&a, &b, "what waited has come", |_| {
        let messages = b.device.messages(&a.device);
        messages.contains(&("while away".into(), State::Delivered))
    });
}
