use std::fs;

use eframe::egui::{self, Key, vec2};

use super::*;
use birdnest::config::{Config, Theme};
use birdnest::i18n::Lang;
use birdnest::keys::{check_number, identity};
use birdnest::ui::Screen;

#[test]
fn first_run_shows_setup() {
    let window = Window::new();
    assert_eq!(window.screen(), Screen::Setup);
    assert!(window.shows(window.t().name_title));
    assert!(!window.dir.exists(), "nothing is written before the end");
}

#[test]
fn setup_then_login() {
    let mut window = Window::new();
    window.set_up();
    assert_eq!(window.screen(), Screen::Open);
    assert!(window.shows("Ayşe"));
    assert_eq!(files(&window.dir), ["1.db", "keys.bin"]);

    window.click(window.t().lock);
    assert_eq!(window.screen(), Screen::Locked);
    window.restart();
    assert_eq!(window.screen(), Screen::Locked);
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Open);
    assert!(window.shows("Ayşe"));
}

#[test]
fn setup_with_the_keyboard() {
    let mut window = Window::new();
    let enter = |window: &mut Window| {
        window.ui.key_press(Key::Enter);
        window.settle();
    };
    let write = |window: &mut Window, text: &str| {
        window.ui.event(egui::Event::Text(text.into()));
        window.ui.run_steps(2);
        enter(window);
    };
    write(&mut window, "Ayşe");
    assert!(window.shows(window.t().words_title));
    window.click(window.t().written);
    for password in [RECOVERY, RECOVERY] {
        write(&mut window, password);
    }
    assert!(window.shows(window.t().number_title));
    window.click(window.t().written);
    for password in [MAIN, MAIN, WIPE, WIPE] {
        write(&mut window, password);
    }
    assert_eq!(window.screen(), Screen::Open);

    window.click(window.t().lock);
    write(&mut window, MAIN);
    assert_eq!(window.screen(), Screen::Open);
}

/// A word outside the window would be missing on the recovery sheet.
#[test]
fn all_words_fit_the_smallest_window() {
    for language in [Lang::En, Lang::Tr] {
        let mut window = Window::new();
        fs::create_dir(&window.dir).unwrap();
        let theme = Theme::Dark;
        let config = Config {
            language,
            theme,
            ..Config::default()
        };
        config.save(&window.dir).unwrap();
        window.restart();
        let size = vec2(760.0, 560.0);
        window.ui.set_size(size);
        let t = window.t();
        window.fill(t.name_label, "Ayşe");
        window.click(t.next);
        let below = window.ui.get_by_label(t.written).rect().top();
        let labels = window.ui.get_all_by_role(egui::accesskit::Role::Label);
        let places: Vec<_> = labels.map(|label| label.rect()).collect();
        assert!(places.len() >= 48, "24 numbers and 24 words");
        for place in places {
            assert!(place.right() < size.x && place.bottom() < below);
        }
    }
}

/// The sheet of the first computer gives the same identity on a second one.
#[test]
fn recovery_sheet_brings_the_identity_back() {
    let words = format!("{}art", "abandon ".repeat(23));
    let secret = identity(&words, RECOVERY).unwrap();
    let number = check_number(&secret.public());

    let mut window = Window::new();
    let t = window.t();
    window.click(t.have_account);
    window.fill(t.name_label, "Ayşe");
    window.click(t.next);
    window.fill(t.words_label, "abandon art");
    window.click(t.next);
    assert!(window.shows(t.words_wrong));
    window.fill(t.words_label, &words.replacen(' ', "\n ", 3));
    window.click(t.next);

    window.fill(t.password, "recovery passwort");
    window.fill(t.number_label, &format!("{number:04}"));
    window.click(t.next);
    assert!(window.shows(t.number_wrong));

    // Without the number it is shown for comparing.
    window.fill(t.password, RECOVERY);
    window.fill(t.number_label, "");
    window.click(t.next);
    assert!(window.shows(t.number_compare_title));
    assert!(window.shows(&format!("{number:04}")));
    window.click(t.back);

    window.fill(t.number_label, &format!("{number:04}"));
    window.click(t.next);
    assert!(window.shows(t.main_title));
    window.new_password(MAIN);
    window.click(t.next);
    window.new_password(WIPE);
    window.click(t.create);
    assert_eq!(window.screen(), Screen::Open);

    window.click(t.lock);
    let account = open_first(&window.dir, MAIN);
    assert_eq!(account.secret_key().to_bytes(), secret.to_bytes());
}

#[test]
fn setup_rejects_close_passwords() {
    let mut window = Window::new();
    let t = window.t();
    window.click(t.next);
    assert!(window.shows(t.name_missing));
    window.set_up_recovery();

    for (password, error) in [
        ("too short", t.too_short),
        (RECOVERY, t.like_recovery),
        (MAIN, ""),
    ] {
        window.new_password(password);
        window.click(t.next);
        assert_eq!(window.shows(t.main_title), !error.is_empty());
        assert!(error.is_empty() || window.shows(error), "{error}");
    }
    for (password, error) in [
        (RECOVERY, t.like_recovery),
        (MAIN, t.like_main),
        ("Main Password one!", t.like_main),
    ] {
        window.new_password(password);
        window.click(t.create);
        assert!(window.shows(error), "{password}");
    }
    window.new_password(WIPE);
    window.fill(t.again, "everything must stay");
    window.click(t.create);
    assert!(window.shows(t.not_repeated));
    assert_eq!(window.screen(), Screen::Setup);
    assert!(!window.dir.exists());
}

#[test]
fn unfinished_setup_starts_over() {
    let mut window = Window::with_accounts(&[("Ayşe", MAIN)]);
    let database = window.dir.join("1.db");
    // Claimed, but never filled.
    fs::write(&database, "").unwrap();
    window.log_in(MAIN);
    assert_eq!(window.screen(), Screen::Setup);

    fs::remove_file(&database).unwrap_or_default();
    window.restart();
    assert_eq!(window.screen(), Screen::Setup);
    window.set_up();
    assert_eq!(window.screen(), Screen::Open);
}
