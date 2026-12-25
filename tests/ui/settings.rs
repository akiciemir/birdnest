use std::fs;

use super::*;
use birdnest::config::{Config, Theme};
use birdnest::i18n::Lang;
use birdnest::store::Mode;
use birdnest::ui::Screen;

#[test]
fn settings_are_kept() {
    let mut window = Window::open(Mode::Normal, |_| {});
    window.click(window.t().settings);
    window.ui.get_by_label("English").click();
    window.settle();
    window.ui.get_by_label("Dark").click();
    window.settle();
    window.restart();
    assert_eq!(window.t().next, Lang::En.texts().next);
    let config = Config::load(&window.dir);
    assert_eq!((config.language, config.theme), (Lang::En, Theme::Dark));
}

#[test]
fn passwords_can_be_changed() {
    const NEW: &str = "another main password";
    const NEW_WIPE: &str = "burn the whole nest";
    let mut window = Window::open(Mode::Normal, |_| {});
    let t = window.t();
    let change = |window: &mut Window, button: &str, current: &str, new: &str| {
        if !window.mentions(t.current_password) {
            window.click(button);
        }
        window.fill(t.current_password, current);
        window.new_password(new);
        window.click(t.save);
    };
    window.click(t.settings);
    for (current, new, error) in [
        ("not the password", NEW, t.wrong_password),
        (WIPE, NEW, t.wrong_password),
        (MAIN, "too short", t.too_short),
        (MAIN, WIPE, t.password_taken),
    ] {
        change(&mut window, t.change_main, current, new);
        assert!(window.shows(error), "{error}");
    }
    change(&mut window, t.change_main, MAIN, NEW);
    assert!(window.shows(t.password_changed));
    change(&mut window, t.change_wipe, NEW, "Another main password!");
    assert!(window.shows(t.like_main));
    change(&mut window, t.change_wipe, NEW, NEW_WIPE);
    assert!(window.shows(t.password_changed));

    window.click(t.lock);
    for old in [MAIN, WIPE] {
        window.log_in(old);
        assert!(window.shows(t.wrong_password));
    }
    window.log_in(NEW);
    assert_eq!(window.screen(), Screen::Open);
    window.click(t.lock);
    window.log_in(NEW_WIPE);
    assert_eq!(window.screen(), Screen::Setup);
    assert!(!window.dir.exists());
}

#[test]
fn another_account_can_be_added() {
    const SECOND: &str = "second password";
    let mut window = Window::open(Mode::Normal, |_| {});
    let t = window.t();
    window.click(t.settings);
    window.ui.get_by_label(t.new_account).click_accesskit();
    window.settle();
    window.click(t.cancel);
    window.ui.get_by_label(t.new_account).click_accesskit();
    window.settle();
    window.set_up_recovery();
    window.new_password(MAIN);
    window.click(t.create);
    assert!(window.shows(t.password_taken));
    window.new_password(SECOND);
    window.click(t.create);
    assert!(window.shows(t.account_added));
    assert_eq!(files(&window.dir), ["1.db", "2.db", "keys.bin"]);

    window.click(t.lock);
    window.log_in(SECOND);
    assert!(window.shows("Ayşe") && !window.shows("Deniz"));

    // All four places are taken.
    for name in ["3.db", "4.db"] {
        fs::write(window.dir.join(name), "").unwrap();
    }
    window.click(t.settings);
    window.ui.get_by_label(t.new_account).click_accesskit();
    window.settle();
    assert!(window.shows(t.accounts_full));
}
