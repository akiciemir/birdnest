use birdnest::config::Config;
use birdnest::pair::ContactCode;
use eframe::egui::OutputCommand;

use super::*;

const LONG: &str = "a chat password of more than sixteen";

/// What the button puts on the clipboard.
fn copy_code(window: &mut Window) -> String {
    let label = window.t().far.copy_code;
    window.ui.get_by_label(label).click();
    for _ in 0..6 {
        window.ui.run_steps(1);
        for command in &window.ui.output().platform_output.commands {
            if let OutputCommand::CopyText(text) = command {
                return text.clone();
            }
        }
    }
    panic!("nothing was copied");
}

#[test]
fn people_far_away_are_added_by_code() {
    let cloud = Cloud::default();
    let open = |mode| {
        let secret = SecretKey::generate();
        Window::open_under(cloud.clone(), &secret, mode, |_| {})
    };
    let (mut a, mut b) = (open(Mode::Normal), open(Mode::Secret));
    let t = a.t();
    for window in [&mut a, &mut b] {
        window.click(t.add_contact);
    }
    // A Secret account is not on the local network, so nobody is nearby.
    assert!(a.shows(t.nearby_title) && !b.shows(t.nearby_title));
    let (code_a, code_b) = (copy_code(&mut a), copy_code(&mut b));
    assert!(code_a.parse::<ContactCode>().is_ok());

    for (wrong, error) in [(&code_a[..40], t.far.not_a_code), (&code_a, t.far.own_code)] {
        a.fill(t.far.their_code, wrong);
        a.click(t.far.call);
        assert!(a.shows(error), "{error}");
    }
    a.fill(t.far.their_code, &code_b);
    a.click(t.far.call);
    assert!(a.shows(t.far.calling));
    b.fill(t.far.their_code, &code_a);
    b.click(t.far.call);
    both(&mut a, &mut b, &|a, b| {
        a.shows(t.number_question) && b.shows(t.number_question)
    });
    a.click(t.same);
    b.click(t.same);
    b.fill(t.new_password_secret, LONG);
    b.fill(t.again, LONG);
    b.click(t.next);
    both(&mut a, &mut b, &|a, b| {
        a.shows(t.message) && b.shows(t.message)
    });
    a.fill(t.message, "Uzaktan selam");
    a.click(t.send);
    both(&mut a, &mut b, &|a, b| {
        a.mentions(t.delivered) && b.mentions(t.secret_covered)
    });
}

#[test]
fn tor_can_be_turned_off() {
    let mut window = Window::open(Mode::Normal, |_| {});
    let t = window.t();
    window.click(t.settings);
    window.ui.get_by_label(t.far.tor).click();
    window.settle();
    assert!(!Config::load(&window.dir).tor);
    window.click(t.add_contact);
    assert!(window.shows(t.far.add_needs_tor));
    assert!(!window.shows(t.far.copy_code));

    // A Secret account has no such choice.
    let mut window = Window::open(Mode::Secret, |_| {});
    window.click(t.settings);
    assert!(window.shows(t.far.tor_always) && !window.shows(t.far.tor));
}
