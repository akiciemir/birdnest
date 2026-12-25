mod account;
mod content;

use std::sync::{Arc, OnceLock};
use std::thread;

use account::NewAccount;
use anyhow::Result;
use eframe::egui::{
    Align, CentralPanel, Context, CornerRadius, Frame, Layout, Margin, Panel, RichText, ScrollArea,
    Ui,
};
use iroh::SecretKey;

use crate::i18n::Texts;
use crate::keys::hello::Hello;
use crate::keys::{self, KeyError, check_number, long_enough, too_similar};
use crate::pair::clean;
use crate::store::{Mode, Profile};
use crate::ui::form::{NewPassword, Secret};
use crate::ui::{forget_typing, theme};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    Name,
    Words,
    Recovery,
    /// Belongs to `Recovery`: the number depends on that password.
    Number,
    Main,
    Wipe,
}

enum Go {
    Next,
    Cancel,
}

/// What only the app can do, because it takes a while.
pub(crate) enum Request {
    Identity {
        words: Secret,
        password: Secret,
    },
    Create(Box<NewAccount>),
    /// Only when adding another account.
    Cancel,
}

pub(crate) struct Setup {
    step: Step,
    /// There are accounts already, and with them a wipe password.
    another: bool,
    /// The user has an account on a recovery sheet.
    recovering: bool,
    name: String,
    mode: Mode,
    new_words: Secret,
    typed_words: Secret,
    recovery: NewPassword,
    typed_number: String,
    secret: Option<SecretKey>,
    main: NewPassword,
    wipe: NewPassword,
    error: Option<&'static str>,
    /// The step was just opened, so its first field gets the focus.
    fresh: bool,
    hello: Arc<dyn Hello>,
    /// Whether Windows Hello is set up, once it has been asked.
    ready: Option<Arc<OnceLock<bool>>>,
}

impl Setup {
    pub(crate) fn new(another: bool, hello: Arc<dyn Hello>) -> Setup {
        Setup {
            step: Step::Name,
            another,
            recovering: false,
            name: String::new(),
            mode: Mode::Normal,
            new_words: keys::new_words().expect("Windows gives random numbers"),
            typed_words: Secret::default(),
            recovery: NewPassword::default(),
            typed_number: String::new(),
            secret: None,
            main: NewPassword::default(),
            wipe: NewPassword::default(),
            error: None,
            fresh: true,
            hello,
            ready: None,
        }
    }

    pub(crate) fn is_secret(&self) -> bool {
        self.mode == Mode::Secret
    }

    /// `None` while the question is out. Asking may block, so another thread does it.
    fn hello_ready(&mut self, ctx: &Context) -> Option<bool> {
        let asked = self.ready.get_or_insert_with(|| {
            let answer = Arc::new(OnceLock::new());
            let (hello, to, ctx) = (self.hello.clone(), answer.clone(), ctx.clone());
            thread::spawn(move || {
                let _ = to.set(hello.is_ready());
                ctx.request_repaint();
            });
            answer
        });
        asked.get().copied()
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, t: &'static Texts, busy: bool) -> Option<Request> {
        let list = theme::colors(ui).list;
        Panel::left("steps")
            .exact_size(236.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(
                Frame::new()
                    .fill(list)
                    .inner_margin(Margin::symmetric(16, 28)),
            )
            .show(ui, |ui| self.steps(ui, t));

        let bg = theme::colors(ui).bg;
        let mut next = None;
        Panel::bottom("actions")
            .show_separator_line(false)
            .frame(Frame::new().fill(bg).inner_margin(Margin {
                left: 44,
                right: 44,
                top: 8,
                bottom: 30,
            }))
            .show(ui, |ui| next = self.actions(ui, t, busy));
        // A small window needs the room for the three modes.
        let top = if ui.available_height() < 500.0 {
            16
        } else {
            36
        };
        CentralPanel::default()
            .frame(Frame::new().fill(bg).inner_margin(Margin {
                left: 44,
                right: 44,
                top,
                bottom: 0,
            }))
            .show(ui, |ui| {
                ScrollArea::vertical().show(ui, |ui| {
                    ui.add_enabled_ui(!busy, |ui| {
                        if self.content(ui, t) {
                            next = Some(Go::Next);
                        }
                    });
                });
            });
        match next {
            Some(Go::Next) if !busy => self.next(ui, t),
            Some(Go::Cancel) if !busy => Some(Request::Cancel),
            _ => None,
        }
    }

    fn steps(&self, ui: &mut Ui, t: &Texts) {
        let colors = theme::colors(ui);
        let current = if self.step == Step::Number {
            Step::Recovery
        } else {
            self.step
        };
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut done = true;
        for (step, label) in [
            (Step::Name, t.step_name),
            (Step::Words, t.step_words),
            (Step::Recovery, t.step_recovery),
            (Step::Main, t.step_main),
            (Step::Wipe, t.step_wipe),
        ] {
            if step == Step::Wipe && self.another {
                break;
            }
            let here = step == current;
            done &= !here;
            let (fill, label) = if here {
                (colors.row, theme::bold(label))
            } else if done {
                (colors.list, RichText::new(label))
            } else {
                (colors.list, RichText::new(label).color(colors.muted))
            };
            Frame::new()
                .fill(fill)
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 9))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(label);
                });
        }
    }

    fn actions(&mut self, ui: &mut Ui, t: &'static Texts, busy: bool) -> Option<Go> {
        let mut go = None;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let label = match self.step {
                Step::Main | Step::Wipe if busy && self.mode == Mode::Secret => t.secret.confirm,
                _ if busy => t.working,
                Step::Words | Step::Number if !self.recovering => t.written,
                Step::Wipe => t.create,
                Step::Main if self.another => t.create,
                _ => t.next,
            };
            let next = ui.add_enabled_ui(!busy, |ui| theme::main_button(ui, label, 130.0));
            if next.inner.clicked() {
                go = Some(Go::Next);
            }
            let (label, back) = match self.step {
                Step::Name if self.recovering => (t.new_account, None),
                Step::Name => (t.have_account, None),
                Step::Words => (t.back, Some(Step::Name)),
                Step::Recovery => (t.back, Some(Step::Words)),
                Step::Number | Step::Main => (t.back, Some(Step::Recovery)),
                Step::Wipe => (t.back, Some(Step::Main)),
            };
            let other = ui.add_enabled_ui(!busy, |ui| theme::quiet_button(ui, label));
            if other.inner.clicked() {
                match back {
                    Some(step) => self.open(ui.ctx(), step),
                    None => self.recovering = !self.recovering,
                }
            }
            if self.another && self.step == Step::Name {
                let cancel = ui.add_enabled_ui(!busy, |ui| theme::quiet_button(ui, t.cancel));
                if cancel.inner.clicked() {
                    go = Some(Go::Cancel);
                }
            }
        });
        go
    }

    fn open(&mut self, ctx: &Context, step: Step) {
        forget_typing(ctx);
        self.step = step;
        self.error = None;
        self.fresh = true;
    }

    /// Checks the step and opens the next one.
    fn next(&mut self, ui: &Ui, t: &'static Texts) -> Option<Request> {
        match self.check(t) {
            Err(error) => {
                self.error = Some(error);
                return None;
            }
            Ok(()) => self.error = None,
        }
        match self.step {
            Step::Name => self.open(ui.ctx(), Step::Words),
            Step::Words => self.open(ui.ctx(), Step::Recovery),
            Step::Recovery => {
                let words = if self.recovering {
                    &self.typed_words
                } else {
                    &self.new_words
                };
                return Some(Request::Identity {
                    words: words.clone(),
                    password: self.recovery.first.clone(),
                });
            }
            Step::Number => self.open(ui.ctx(), Step::Main),
            Step::Main if !self.another => self.open(ui.ctx(), Step::Wipe),
            Step::Main | Step::Wipe => {
                return Some(Request::Create(Box::new(NewAccount {
                    profile: Profile {
                        name: clean(&self.name)?,
                        mode: self.mode,
                    },
                    secret: self.secret.clone()?,
                    main: self.main.first.clone(),
                    wipe: self.wipe.first.clone(),
                })));
            }
        }
        None
    }

    fn check(&self, t: &'static Texts) -> Result<(), &'static str> {
        let differs = |password: &NewPassword| {
            if keys::same(&password.first, &self.recovery.first) {
                return Err(t.like_recovery);
            }
            Ok(())
        };
        match self.step {
            Step::Name if clean(&self.name).is_none() => Err(t.name_missing),
            Step::Words if self.recovering && !keys::are_words(&self.typed_words) => {
                Err(t.words_wrong)
            }
            Step::Name | Step::Words | Step::Number => Ok(()),
            Step::Recovery if self.recovering => {
                long_enough(&self.recovery.first).map_err(|_| t.too_short)
            }
            Step::Recovery => self.recovery.check(t),
            Step::Main => self.main.check(t).and_then(|()| differs(&self.main)),
            Step::Wipe => {
                self.wipe.check(t)?;
                differs(&self.wipe)?;
                if too_similar(&self.wipe.first, &self.main.first) {
                    return Err(t.like_main);
                }
                Ok(())
            }
        }
    }

    /// The answer to `Request::Identity`.
    pub(crate) fn identified(
        &mut self,
        ctx: &Context,
        t: &'static Texts,
        secret: Result<SecretKey, KeyError>,
    ) {
        let secret = match secret {
            Ok(secret) => secret,
            // Words and length were checked before, so the memory did not suffice.
            Err(_) => return self.error = Some(t.not_checked),
        };
        let typed = self.typed_number.trim();
        let compared = self.recovering && !typed.is_empty();
        if compared && typed.parse() != Ok(check_number(&secret.public())) {
            return self.error = Some(t.number_wrong);
        }
        self.secret = Some(secret);
        self.open(ctx, if compared { Step::Main } else { Step::Number });
    }

    pub(crate) fn failed(&mut self, error: &'static str) {
        self.error = Some(error);
    }
}
