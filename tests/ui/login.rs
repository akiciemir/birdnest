use std::fs;
use std::time::Duration;

use eframe::egui::{Key, Modifiers};

use super::*;
use birdnest::chat::State;
use birdnest::config::{Config, Theme};
use birdnest::i18n::Lang;
use birdnest::store::Mode;
use birdnest::ui::Screen;

#[test]
fn wrong_password_stays_locked() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN)]);
    let before = files(&window.dir);
    window.log_in("not the password");
    assert_eq!(window.screen(), Screen::Locked);
    assert!(window.shows(window.t().wrong_password));
    assert_eq!(files(&window.dir), before);
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn wipe_password_resets() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN), ("Work", "second password")]);
    let config = Config {
        language: Lang::En,
        theme: Theme::Dark,
        ..Config::default()
    };
    config.save(&window.dir).unwrap();
    window.restart();
    window.log_in(WIPE);
    assert_eq!(window.screen(), Screen::Setup);
    assert!(!window.dir.exists());

    // As if it had never been used.
    window.set_up();
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn blocked_wipe_does_not_go_on() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN)]);
    // Windows does not delete a file that somebody has open like this.
    let held = {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        let path = window.dir.join("1.db");
        options.read(true).share_mode(1).open(path).unwrap()
    };
    window.log_in(WIPE);
    assert_eq!(window.screen(), Screen::WipeFailed);
    window.restart();
    assert_eq!(window.screen(), Screen::WipeFailed);
    window.click(window.t().retry);
    assert_eq!(window.screen(), Screen::WipeFailed);

    drop(held);
    window.click(window.t().retry);
    assert_eq!(window.screen(), Screen::Setup);
    assert!(!window.dir.exists());
}

#[test]
fn account_without_db_is_wrong_password() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN), ("Work", "second password")]);
    fs::remove_file(window.dir.join("2.db")).unwrap();
    window.log_in("second password");
    assert_eq!(window.screen(), Screen::Locked);
    assert!(window.shows(window.t().wrong_password));
}

#[test]
fn second_account_is_separate() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN), ("Work", "second password")]);
    window.log_in("second password");
    assert_eq!(window.screen(), Screen::Open);
    assert!(window.shows("Work"));
    assert!(window.shows(window.t().no_contacts));
    assert!(!window.shows("Ayşe"));
}

#[test]
fn key_file_trouble_deletes_nothing() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN)]);
    let key_file = window.dir.join("keys.bin");
    let good = fs::read(&key_file).unwrap();

    fs::write(&key_file, "damaged").unwrap();
    window.restart();
    assert_eq!(window.screen(), Screen::Damaged);
    assert_eq!(files(&window.dir), ["1.db", "keys.bin"]);

    fs::remove_file(&key_file).unwrap();
    window.click(window.t().retry);
    assert_eq!(window.screen(), Screen::Missing);
    assert_eq!(files(&window.dir), ["1.db"]);

    fs::write(&key_file, good).unwrap();
    window.click(window.t().retry);
    assert_eq!(window.screen(), Screen::Locked);
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn ctrl_l_locks() {
    let (mut window, friend, own) = window_with_friend(Mode::Normal);
    let t = window.t();
    window.click_what_mentions("Ayşe");
    window.wait("the friend is near", |w| w.shows(t.is_near));
    window.write("Yarım kalan yazı");
    window.press(Modifiers::COMMAND, Key::L);
    assert_eq!(window.screen(), Screen::Locked);
    assert!(window.ui.state().addr().is_none());
    // Windows would refuse this if the account were still open.
    let (database, moved) = (window.dir.join("1.db"), window.dir.join("moved"));
    fs::rename(&database, &moved).unwrap();
    fs::rename(&moved, &database).unwrap();

    friend.send(own, "Neredesin?");
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(friend.messages(own)[0].1, State::Waiting);
    window.log_in(MAIN);
    friend
        .known
        .set_endpoint_info(window.ui.state().addr().unwrap());
    window.wait("the message", |w| w.mentions("Neredesin?"));
    assert!(!window.mentions("Yarım kalan"));
}
