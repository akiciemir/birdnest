use std::path::Path;
use std::sync::Arc;
use std::thread;

use eframe::egui::{RichText, Ui, vec2};

use super::{Outcome, Refusal, Screen, Stage, forget_typing, page};
use crate::i18n::Texts;
use crate::keys::hello::{Guard, GuardError, Half, Hello, HelloError};
use crate::keys::{self, Key, KeyError, KeyFile, Opened};
use crate::store::{Account, has_accounts};
use crate::ui::form::{Secret, entered};
use crate::ui::setup::Setup;
use crate::ui::theme::{self, Field};

/// What the user gave to get in.
pub(super) enum Entry {
    Password(Secret),
    /// Once more, with the slot and the key the password has opened.
    Hello(u8, Key),
    /// The same without Windows Hello.
    Sheet(u8, Key, Sheet),
}

pub(super) struct Sheet {
    words: Secret,
    password: Secret,
    /// Windows has lost the key or cannot use it, so it needs a new one.
    renew: bool,
}

/// The password was right and Windows Hello is still to come.
struct Second {
    index: u8,
    key: Key,
    error: HelloError,
    /// Words and recovery password, while the sheet is used.
    sheet: Option<(Secret, Secret)>,
}

#[derive(Default)]
pub(super) struct Login {
    password: Secret,
    second: Option<Second>,
    pub(super) refusal: Option<Refusal>,
}

enum Press {
    Try,
    Sheet,
    Back,
}

impl Login {
    /// Only a Secret account needs a second step.
    pub(super) fn is_secret(&self) -> bool {
        self.second.is_some()
    }

    pub(super) fn ask_again(&mut self, index: u8, key: Key, error: HelloError) {
        self.second = Some(Second {
            index,
            key,
            error,
            sheet: None,
        });
    }

    pub(super) fn show(&mut self, ui: &mut Ui, t: &'static Texts, busy: bool) -> Option<Entry> {
        if self.second.is_some() {
            return self.show_second(ui, t, busy);
        }
        let mut tried = false;
        page(ui, |ui| {
            theme::centered(ui, vec2(320.0, 390.0), |ui| {
                theme::egg(ui, 92.0);
                ui.add_space(12.0);
                ui.heading("BirdNest");
                ui.add_space(14.0);
                let field = Field {
                    label: t.password,
                    secret: true,
                    wrong: self.refusal.is_some() && !busy,
                    width: 320.0,
                };
                let field = ui.add_enabled_ui(!busy, |ui| field.show(ui, &mut self.password));
                let field = field.inner;
                tried = entered(ui, &field);
                if !busy && !tried && ui.memory(|m| m.focused().is_none()) {
                    field.request_focus();
                }
                ui.add_space(8.0);
                let label = if busy { t.working } else { t.login_open };
                tried |= ui
                    .add_enabled_ui(!busy, |ui| theme::main_button(ui, label, 320.0))
                    .inner
                    .clicked();
                ui.add_space(8.0);
                if let Some(refusal) = self.refusal.filter(|_| !busy) {
                    ui.colored_label(theme::colors(ui).danger, refusal.text(t));
                }
            });
        });
        if !tried || busy || self.password.is_empty() {
            return None;
        }
        self.refusal = None;
        forget_typing(ui.ctx());
        Some(Entry::Password(std::mem::take(&mut self.password)))
    }

    fn show_second(&mut self, ui: &mut Ui, t: &'static Texts, busy: bool) -> Option<Entry> {
        let second = self.second.as_mut()?;
        let refusal = self.refusal.filter(|_| !busy);
        let mut press = None;
        page(ui, |ui| {
            let height = if second.sheet.is_some() { 440.0 } else { 300.0 };
            theme::centered(ui, vec2(520.0, height), |ui| {
                let muted = theme::colors(ui).muted;
                ui.add_enabled_ui(!busy, |ui| match &mut second.sheet {
                    Some((words, password)) => {
                        ui.heading(t.secret.sheet_title);
                        ui.add_space(12.0);
                        let field = |label, secret| Field {
                            label,
                            secret,
                            wrong: refusal.is_some(),
                            width: 520.0,
                        };
                        field(t.words_label, false).show_tall(ui, words);
                        ui.add_space(8.0);
                        let recovery = field(t.step_recovery, true);
                        let recovery = recovery.show_below_label(ui, password);
                        if entered(ui, &recovery) {
                            press = Some(Press::Try);
                        }
                        ui.add_space(12.0);
                        let label = match (busy, second.error) {
                            (true, HelloError::Refused) => t.working,
                            (true, _) => t.secret.confirm,
                            (false, _) => t.login_open,
                        };
                        if theme::main_button(ui, label, 320.0).clicked() {
                            press = Some(Press::Try);
                        }
                    }
                    None if second.error == HelloError::Gone => {
                        ui.heading(t.secret.title);
                        ui.add_space(8.0);
                        ui.label(RichText::new(t.secret.gone).color(muted));
                        ui.add_space(16.0);
                        if theme::main_button(ui, t.secret.use_sheet, 320.0).clicked() {
                            press = Some(Press::Sheet);
                        }
                    }
                    None => {
                        ui.heading(t.secret.title);
                        ui.add_space(8.0);
                        let why = match second.error {
                            HelloError::Refused => t.secret.refused,
                            HelloError::Gone => t.secret.gone,
                            HelloError::Unavailable => t.secret.unavailable,
                        };
                        ui.label(RichText::new(why).color(muted));
                        ui.add_space(16.0);
                        let label = if busy {
                            t.secret.confirm
                        } else {
                            t.secret.try_again
                        };
                        if theme::main_button(ui, label, 320.0).clicked() {
                            press = Some(Press::Try);
                        }
                        ui.add_space(8.0);
                        if theme::quiet_button(ui, t.secret.use_sheet).clicked() {
                            press = Some(Press::Sheet);
                        }
                    }
                });
                ui.add_space(8.0);
                if ui
                    .add_enabled_ui(!busy, |ui| theme::quiet_button(ui, t.back))
                    .inner
                    .clicked()
                {
                    press = Some(Press::Back);
                }
                ui.add_space(8.0);
                if let Some(refusal) = refusal {
                    ui.colored_label(theme::colors(ui).danger, refusal.text(t));
                }
            });
        });
        let press = press.filter(|_| !busy)?;
        self.refusal = None;
        match press {
            Press::Try => {
                let (index, key) = (second.index, second.key.clone());
                return Some(match &second.sheet {
                    Some((words, password)) => {
                        let sheet = Sheet {
                            words: words.clone(),
                            password: password.clone(),
                            renew: second.error != HelloError::Refused,
                        };
                        Entry::Sheet(index, key, sheet)
                    }
                    None => Entry::Hello(index, key),
                });
            }
            Press::Sheet => second.sheet = Some(Default::default()),
            Press::Back if second.sheet.is_some() => second.sheet = None,
            Press::Back => self.second = None,
        }
        forget_typing(ui.ctx());
        None
    }
}

/// The guards of all accounts, read before a wipe takes them.
fn guards(dir: &Path) -> Vec<Guard> {
    (0..4)
        .filter_map(|index| Guard::load(dir, index).ok().flatten())
        .collect()
}

/// Makes Windows forget their keys. Best effort, and nobody waits for it.
fn forget(guards: Vec<Guard>, hello: &Arc<dyn Hello>) {
    let hello = hello.clone();
    thread::spawn(move || {
        for guard in guards {
            guard.forget(&*hello);
        }
    });
}

/// What to show for the files as they are. A wipe that was cut short is finished first.
pub(super) fn begin(dir: &Path, hello: &Arc<dyn Hello>) -> Stage {
    let guards = guards(dir);
    match keys::finish_wipe(dir) {
        Ok(false) => {}
        Ok(true) => forget(guards, hello),
        Err(_) => {
            forget(guards, hello);
            return Stage::Trouble(Screen::WipeFailed);
        }
    }
    match KeyFile::load(dir) {
        Ok(Some(_)) if has_accounts(dir) => Stage::Locked(Login::default()),
        // A key file alone is a setup that never finished.
        Ok(_) => Stage::Setup(Box::new(Setup::new(false, hello.clone()))),
        Err(KeyError::Damaged) => Stage::Trouble(Screen::Damaged),
        Err(KeyError::Missing) => Stage::Trouble(Screen::Missing),
        Err(_) => Stage::Trouble(Screen::Unreadable),
    }
}

pub(super) fn wipe(dir: &Path, hello: &Arc<dyn Hello>) -> Stage {
    let guards = guards(dir);
    let wiped = keys::wipe(dir);
    forget(guards, hello);
    match wiped {
        Ok(()) => begin(dir, hello),
        Err(_) => Stage::Trouble(Screen::WipeFailed),
    }
}

pub(super) fn log_in(
    dir: &Path,
    hello: &Arc<dyn Hello>,
    entry: Entry,
    enter: impl FnOnce(u8, Account) -> Stage,
) -> Outcome {
    match entry {
        Entry::Password(password) => {
            let Ok(Some(keys)) = KeyFile::load(dir) else {
                return Outcome::Go(begin(dir, hello));
            };
            match keys.open(&password) {
                Ok(Some(Opened::Wipe)) => Outcome::Go(wipe(dir, hello)),
                Ok(Some(Opened::Account { index, key })) => match Guard::load(dir, index) {
                    Ok(None) => open(dir, hello, index, &key, enter),
                    Ok(Some(guard)) => ask(dir, hello, &guard, index, key, enter),
                    Err(_) => Outcome::Refused(Refusal::NotOpened),
                },
                Ok(None) => Outcome::Refused(Refusal::Wrong),
                Err(_) => Outcome::Refused(Refusal::NotChecked),
            }
        }
        Entry::Hello(index, key) => match Guard::load(dir, index) {
            Ok(Some(guard)) => ask(dir, hello, &guard, index, key, enter),
            _ => Outcome::Refused(Refusal::NotOpened),
        },
        Entry::Sheet(index, slot_key, sheet) => {
            let Ok(Some(guard)) = Guard::load(dir, index) else {
                return Outcome::Refused(Refusal::NotOpened);
            };
            match guard.open_with_words(&sheet.words, &sheet.password) {
                Ok(Some(half)) => {
                    if sheet.renew {
                        renew(dir, &**hello, index, &guard, &half);
                    }
                    match half.join(&slot_key) {
                        Ok(key) => open(dir, hello, index, &key, enter),
                        Err(_) => Outcome::Refused(Refusal::NotOpened),
                    }
                }
                Ok(None) | Err(KeyError::BadWords | KeyError::TooShort) => {
                    Outcome::Refused(Refusal::WrongSheet)
                }
                Err(_) => Outcome::Refused(Refusal::NotChecked),
            }
        }
    }
}

/// If the user does not confirm it now, the sheet is asked for again next time.
fn renew(dir: &Path, hello: &dyn Hello, index: u8, guard: &Guard, half: &Half) {
    if let Ok(renewed) = guard.renew(hello, half) {
        match renewed.save(dir, index) {
            Ok(()) => guard.forget(hello),
            Err(_) => renewed.forget(hello),
        }
    }
}

/// Asks Windows Hello for the other half of the key.
fn ask(
    dir: &Path,
    hello: &Arc<dyn Hello>,
    guard: &Guard,
    index: u8,
    slot_key: Key,
    enter: impl FnOnce(u8, Account) -> Stage,
) -> Outcome {
    match guard.open(&**hello, &slot_key) {
        Ok(key) => open(dir, hello, index, &key, enter),
        Err(GuardError::Hello(error)) => Outcome::NoHello(index, slot_key, error),
        Err(_) => Outcome::Refused(Refusal::NotOpened),
    }
}

fn open(
    dir: &Path,
    hello: &Arc<dyn Hello>,
    index: u8,
    key: &Key,
    enter: impl FnOnce(u8, Account) -> Stage,
) -> Outcome {
    match Account::open(dir, index, key) {
        Ok(Some(account)) => Outcome::Go(enter(index, account)),
        // It was never finished. If there is no other, the setup starts over.
        Ok(None) if !has_accounts(dir) => Outcome::Go(begin(dir, hello)),
        Ok(None) => Outcome::Refused(Refusal::Wrong),
        Err(_) => Outcome::Refused(Refusal::NotOpened),
    }
}

/// Returns whether to look again.
pub(super) fn show_trouble(ui: &mut Ui, t: &Texts, screen: Screen, dir: &Path) -> bool {
    let (title, text) = match screen {
        Screen::Damaged => (t.damaged_title, t.damaged_text),
        Screen::Missing => (t.missing_title, t.missing_text),
        Screen::WipeFailed => (t.wipe_failed_title, t.wipe_failed_text),
        _ => (t.unreadable_title, t.unreadable_text),
    };
    let mut again = false;
    page(ui, |ui| {
        theme::centered(ui, vec2(520.0, 300.0), |ui| {
            ui.heading(title);
            ui.add_space(8.0);
            ui.label(RichText::new(text).color(theme::colors(ui).muted));
            ui.add_space(8.0);
            ui.label(dir.display().to_string());
            ui.add_space(16.0);
            again = theme::main_button(ui, t.retry, 160.0).clicked();
        });
    });
    again
}
