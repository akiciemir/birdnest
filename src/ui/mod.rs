mod actions;
mod chats;
mod form;
mod login;
mod pairing;
mod settings;
mod setup;
#[cfg(test)]
mod tests;
mod theme;
mod ways;
mod when;
mod window;

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;

use eframe::egui::{CentralPanel, Context, Frame, Ui, ViewportCommand};
use iroh::{EndpointAddr, EndpointId, SecretKey};
use login::{Login, begin, log_in, show_trouble, wipe};

use crate::config::Config;
use crate::i18n::Texts;
use crate::keys::hello::{Hello, HelloError};
use crate::keys::{KdfParams, Key, KeyError};
use crate::net::NetOptions;
use crate::tray;
use crate::ui::chats::Open;
use crate::ui::setup::Setup;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Setup,
    Locked,
    Open,
    /// The key file cannot be used. Nothing is deleted.
    Damaged,
    Missing,
    Unreadable,
    /// Files of ours are left. Nothing else may happen before they are gone.
    WipeFailed,
}

enum Stage {
    Setup(Box<Setup>),
    Locked(Login),
    Open(Box<Open>),
    Trouble(Screen),
}

/// Why a password did not open anything. Says nothing about other passwords.
#[derive(Clone, Copy)]
enum Refusal {
    Wrong,
    NotChecked,
    NotOpened,
    /// The recovery sheet is that of another identity.
    WrongSheet,
}

impl Refusal {
    fn text(self, t: &'static Texts) -> &'static str {
        match self {
            Refusal::Wrong => t.wrong_password,
            Refusal::NotChecked => t.not_checked,
            Refusal::NotOpened => t.not_opened,
            Refusal::WrongSheet => t.secret.sheet_wrong,
        }
    }
}

enum Outcome {
    Go(Stage),
    Refused(Refusal),
    Identity(Result<SecretKey, KeyError>),
    NotCreated(&'static str),
    /// The password was right, Windows Hello gave nothing. With the account and its slot key.
    NoHello(u8, Key, HelloError),
    /// Of a chat, with `None` if it is open now.
    Unlocked(EndpointId, Option<Refusal>),
    /// Of a wish from the settings: what to tell the user, or what to do better.
    Answered(Result<&'static str, &'static str>),
}

pub struct App {
    dir: PathBuf,
    params: KdfParams,
    config: Config,
    net: NetOptions,
    hello: Arc<dyn Hello>,
    stage: Stage,
    /// Argon2 takes too long for the thread that draws.
    work: Option<Receiver<Outcome>>,
    styled: bool,
    quitting: bool,
    /// Whether the window is kept out of screen captures.
    protected: bool,
    /// The user has locked while a login was still running.
    locked_again: bool,
}

impl App {
    pub fn new(dir: PathBuf, params: KdfParams, net: NetOptions, hello: Arc<dyn Hello>) -> App {
        App {
            params,
            net,
            stage: begin(&dir, &hello),
            hello,
            config: Config::load(&dir),
            dir,
            work: None,
            styled: false,
            quitting: false,
            protected: false,
            locked_again: false,
        }
    }

    pub fn screen(&self) -> Screen {
        match self.stage {
            Stage::Setup(_) => Screen::Setup,
            Stage::Locked(_) => Screen::Locked,
            Stage::Open(_) => Screen::Open,
            Stage::Trouble(screen) => screen,
        }
    }

    pub fn texts(&self) -> &'static Texts {
        self.config.language.texts()
    }

    /// Where others reach the account that is open.
    pub fn addr(&self) -> Option<EndpointAddr> {
        match &self.stage {
            Stage::Open(open) => open.addr(),
            _ => None,
        }
    }

    pub fn is_working(&self) -> bool {
        self.work.is_some()
    }

    pub fn is_capture_protected(&self) -> bool {
        self.protected
    }

    /// A Secret account does not show up in screenshots and recordings, nor do its words
    /// when it is made or opened with them.
    fn guard_screen(&mut self, ctx: &Context) {
        let wanted = match &self.stage {
            Stage::Setup(setup) => setup.is_secret(),
            Stage::Locked(login) => login.is_secret(),
            Stage::Open(open) => open.is_secret(),
            Stage::Trouble(_) => false,
        };
        if wanted != self.protected {
            self.protected = wanted;
            ctx.send_viewport_cmd(ViewportCommand::ContentProtected(wanted));
        }
    }

    /// What goes on whether the window is visible or not. Comes before each `frame`.
    pub fn tick(&mut self, ctx: &Context) {
        self.finish_work(ctx);
        self.guard_screen(ctx);
        let Stage::Open(open) = &mut self.stage else {
            return;
        };
        if open.is_broken() {
            return self.lock(ctx);
        }
        if open.poll(ctx) && !ctx.input(|i| i.raw.focused) {
            tray::notify(self.texts().new_message);
        }
    }

    pub fn frame(&mut self, ui: &mut Ui) {
        if !self.styled {
            theme::install(ui.ctx(), self.config.theme);
            tray::set_texts(self.texts());
            self.styled = true;
            // The fonts are there from the next pass on.
            ui.ctx().request_discard("fonts");
            return;
        }
        let (t, busy) = (self.texts(), self.is_working());
        match &mut self.stage {
            Stage::Setup(setup) => {
                if let Some(request) = setup.show(ui, t, busy) {
                    self.answer(ui.ctx(), request);
                }
            }
            Stage::Locked(login) => {
                if let Some(entry) = login.show(ui, t, busy) {
                    let (dir, hello) = (self.dir.clone(), self.hello.clone());
                    let enter = self.enter(ui.ctx());
                    self.start(ui.ctx(), move || log_in(&dir, &hello, entry, enter));
                }
            }
            Stage::Open(open) => {
                if let Some(act) = open.show(ui, t, &self.config, busy) {
                    self.act(ui.ctx(), act);
                }
            }
            Stage::Trouble(screen) => {
                let screen = *screen;
                if show_trouble(ui, t, screen, &self.dir) {
                    let next = match screen {
                        Screen::WipeFailed => wipe(&self.dir, &self.hello),
                        _ => begin(&self.dir, &self.hello),
                    };
                    self.go(ui.ctx(), next);
                }
            }
        }
    }

    fn go(&mut self, ctx: &Context, stage: Stage) {
        forget_typing(ctx);
        self.stage = stage;
        if let Stage::Setup(_) = self.stage {
            // A wipe has taken the settings along.
            self.config = Config::load(&self.dir);
            self.styled = false;
            ctx.request_repaint();
        }
    }

    fn start(&mut self, ctx: &Context, work: impl FnOnce() -> Outcome + Send + 'static) {
        let (done, outcome) = channel();
        let ctx = ctx.clone();
        thread::spawn(move || {
            let _ = done.send(work());
            ctx.request_repaint();
        });
        self.work = Some(outcome);
    }

    fn finish_work(&mut self, ctx: &Context) {
        let Some(work) = &self.work else {
            return;
        };
        let outcome = match work.try_recv() {
            Ok(outcome) => outcome,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Outcome::Go(begin(&self.dir, &self.hello)),
        };
        self.work = None;
        let t = self.texts();
        let locked_again = std::mem::take(&mut self.locked_again);
        match (outcome, &mut self.stage) {
            (Outcome::Go(stage), _) => {
                self.go(ctx, stage);
                if locked_again {
                    self.lock(ctx);
                }
            }
            (Outcome::NoHello(..), _) if locked_again => {}
            (Outcome::Refused(refusal), Stage::Locked(login)) => login.refusal = Some(refusal),
            (Outcome::Identity(secret), Stage::Setup(setup)) => setup.identified(ctx, t, secret),
            (Outcome::Identity(secret), Stage::Open(open)) => open.identified(ctx, t, secret),
            (Outcome::NotCreated(error), Stage::Setup(setup)) => setup.failed(error),
            (Outcome::NoHello(index, key, error), Stage::Locked(login)) => {
                login.ask_again(index, key, error);
            }
            (Outcome::Unlocked(id, refusal), Stage::Open(open)) => open.unlocked(id, refusal),
            (Outcome::Answered(answer), Stage::Open(open)) => match answer {
                Ok(notice) => open.tell(ctx, notice),
                Err(error) => open.refuse(error),
            },
            _ => {}
        }
    }
}

/// egui keeps what was typed for undo, passwords included.
fn forget_typing(ctx: &Context) {
    ctx.memory_mut(|memory| memory.data.clear());
}

fn page(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let bg = theme::colors(ui).bg;
    let frame = Frame::new().fill(bg).inner_margin(24);
    CentralPanel::default().frame(frame).show(ui, add);
}
