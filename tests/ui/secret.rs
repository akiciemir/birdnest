use std::fs;

use birdnest::keys::hello::HelloError;
use birdnest::keys::new_words;
use eframe::egui::Key;
use eframe::egui::Modifiers;
use eframe::egui::accesskit::Role;

use super::*;

/// The choice is there once Windows Hello has answered.
pub fn choose_secret(window: &mut Window) {
    let label = window.t().mode_secret;
    window.wait("Windows Hello", |w| {
        let choice = w.ui.get_by_role_and_label(Role::RadioButton, label);
        !choice.accesskit_node().is_disabled()
    });
    window
        .ui
        .get_by_role_and_label(Role::RadioButton, label)
        .click();
    window.settle();
}

/// Through the setup with a sheet of our own, so the words are known.
pub fn set_up_secret(window: &mut Window) -> String {
    let t = window.t();
    let words = new_words().unwrap().to_string();
    choose_secret(window);
    window.click(t.have_account);
    window.fill(t.name_label, "Ayşe");
    window.click(t.next);
    window.fill(t.words_label, &words);
    window.click(t.next);
    window.fill(t.password, RECOVERY);
    window.click(t.next);
    window.click(t.next);
    assert!(window.shows(t.main_title));
    window.new_password(MAIN);
    window.click(t.next);
    window.new_password(WIPE);
    window.click(t.create);
    words
}

/// A Secret account that is locked again.
fn locked() -> (Window, String) {
    let mut window = Window::new();
    let words = set_up_secret(&mut window);
    assert_eq!(window.screen(), Screen::Open);
    window.restart();
    (window, words)
}

fn use_sheet(window: &mut Window, words: &str, recovery: &str) {
    let t = window.t();
    window.fill(t.words_label, words);
    window.fill(t.step_recovery, recovery);
    window.click(t.login_open);
}

#[test]
fn password_and_hello_open_a_secret_account() {
    let (mut window, _) = locked();
    assert!(files(&window.dir).contains(&"1.hello".to_owned()));
    assert!(!window.ui.state().is_capture_protected());
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Open);
    assert!(window.ui.state().is_capture_protected());
    window.press(Modifiers::COMMAND, Key::L);
    assert_eq!(window.screen(), Screen::Locked);
    assert!(!window.ui.state().is_capture_protected());

    // The password alone does not open the database.
    let keys = KeyFile::load(&window.dir).unwrap().unwrap();
    let Some(Opened::Account { key, .. }) = keys.open(MAIN).unwrap() else {
        panic!("the password opens the first slot");
    };
    assert!(Account::open(&window.dir, 0, &key).is_err());
}

#[test]
fn without_hello_it_stays_locked() {
    let (mut window, _) = locked();
    let t = window.t();
    window.hello.fail(Some(HelloError::Refused));
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Locked);
    assert!(window.shows(t.secret.refused));
    assert!(window.shows(t.secret.use_sheet));
    window.click(t.secret.try_again);
    assert_eq!(window.screen(), Screen::Locked);

    // Back to the password, and the key is gone with it.
    window.click(t.back);
    assert!(window.shows(t.login_open));
    assert!(!window.shows(t.secret.use_sheet));

    window.log_in(MAIN);
    window.hello.fail(None);
    window.click(t.secret.try_again);
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn recovery_sheet_opens_it() {
    let (mut window, words) = locked();
    let t = window.t();
    window.hello.keys.lock().unwrap().clear();
    let before = files(&window.dir);
    window.log_in(MAIN);
    assert!(window.shows(t.secret.gone));
    window.click(t.secret.use_sheet);

    use_sheet(&mut window, &words, "another password");
    assert!(window.shows(t.secret.sheet_wrong));
    use_sheet(&mut window, &new_words().unwrap(), RECOVERY);
    assert!(window.shows(t.secret.sheet_wrong));
    use_sheet(&mut window, "not the words", RECOVERY);
    assert!(window.shows(t.secret.sheet_wrong));
    assert_eq!(window.screen(), Screen::Locked);
    assert_eq!(files(&window.dir), before);

    // Whoever does not confirm it gets in, but needs the sheet again.
    window.hello.fail(Some(HelloError::Refused));
    use_sheet(&mut window, &words, RECOVERY);
    assert_eq!(window.screen(), Screen::Open);
    window.hello.fail(None);
    window.restart();
    window.log_in(MAIN);
    window.click(t.secret.use_sheet);
    assert!(
        window.ui.state().is_capture_protected(),
        "it shows the words"
    );
    use_sheet(&mut window, &words, RECOVERY);
    assert_eq!(window.screen(), Screen::Open);
    assert_eq!(window.hello.keys.lock().unwrap().len(), 1);

    window.restart();
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn damaged_guard_deletes_nothing() {
    let (mut window, _) = locked();
    fs::write(window.dir.join("1.hello"), "damaged").unwrap();
    let before = files(&window.dir);
    window.log_in(MAIN);
    assert!(window.shows(window.t().not_opened));
    assert_eq!(files(&window.dir), before);
}

#[test]
fn wipe_takes_the_hello_key_along() {
    let (mut window, _) = locked();
    window.hello.fail(Some(HelloError::Refused));
    window.log_in(WIPE);
    assert_eq!(window.screen(), Screen::Setup);
    assert!(!window.dir.join("1.hello").exists());
    window.wait("Windows forgets the key", |w| {
        w.hello.keys.lock().unwrap().is_empty()
    });
}

#[test]
fn new_main_password_keeps_the_account() {
    let (mut window, _) = locked();
    window.log_in(MAIN);
    let t = window.t();
    window.click(t.settings);
    window.click(t.change_main);
    window.fill(t.current_password, MAIN);
    window.new_password("another main password");
    window.click(t.save);
    assert!(window.shows(t.password_changed));
    window.restart();
    window.log_in("another main password");
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn leftover_guard_does_not_bind_an_ordinary_account() {
    let mut window = Window::new();
    fs::create_dir(&window.dir).unwrap();
    fs::write(window.dir.join("1.hello"), "left over").unwrap();
    window.set_up();
    assert_eq!(window.screen(), Screen::Open);
    assert!(!window.ui.state().is_capture_protected());
    window.restart();
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn refusal_in_the_setup_can_be_tried_again() {
    let mut window = Window::new();
    let t = window.t();
    assert!(!window.ui.state().is_capture_protected());
    choose_secret(&mut window);
    window.fill(t.name_label, "Ayşe");
    window.click(t.next);
    assert!(
        window.ui.state().is_capture_protected(),
        "it shows the words"
    );
    window.click(t.written);
    window.new_password(RECOVERY);
    window.click(t.next);
    window.click(t.written);
    window.new_password(MAIN);
    window.click(t.next);
    window.new_password(WIPE);
    window.hello.fail(Some(HelloError::Refused));
    window.click(t.create);
    assert!(window.shows(t.secret.refused));
    assert!(!window.dir.join("1.db").exists() && !window.dir.join("1.hello").exists());
    window.hello.fail(None);
    window.click(t.create);
    assert_eq!(window.screen(), Screen::Open);
}

#[test]
fn unavailable_hello_disables_the_choice() {
    let mut window = Window::new();
    window.hello.fail(Some(HelloError::Unavailable));
    window.restart();
    let t = window.t();
    window.wait("Windows Hello", |w| w.shows(t.secret.mode_off));
    let choice = window
        .ui
        .get_by_role_and_label(Role::RadioButton, t.mode_secret);
    assert!(choice.accesskit_node().is_disabled());
}
