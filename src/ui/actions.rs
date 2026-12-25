use std::path::Path;

use eframe::egui::Context;

use super::login::{Login, begin};
use super::{App, Outcome, Refusal, Screen, Stage, forget_typing};
use crate::config::Config;
use crate::i18n::Texts;
use crate::keys::{self, KeyError, KeyFile, Opened};
use crate::store::{Account, free_index, has_accounts};
use crate::ui::chats::{Act, Open};
use crate::ui::settings::{Password, Wish};
use crate::ui::setup::Request;

impl App {
    /// Puts an account that was opened to use.
    pub(super) fn enter(
        &self,
        ctx: &Context,
    ) -> impl FnOnce(u8, Account) -> Stage + Send + 'static {
        let (net, config, ctx) = (self.net.clone(), self.config.clone(), ctx.clone());
        move |index, account| Stage::Open(Box::new(Open::start(index, account, net, &config, &ctx)))
    }

    pub(super) fn lock(&mut self, ctx: &Context) {
        if let Stage::Locked(login) = &mut self.stage {
            // Drops what was typed and a key that waits for Windows Hello.
            forget_typing(ctx);
            *login = Login::default();
            self.locked_again = self.work.is_some();
        }
        if self.screen() != Screen::Open {
            return;
        }
        forget_typing(ctx);
        let open = std::mem::replace(&mut self.stage, Stage::Locked(Login::default()));
        let (dir, hello) = (self.dir.clone(), self.hello.clone());
        self.start(ctx, move || {
            // Taking leave of the others can take a second.
            drop(open);
            Outcome::Go(begin(&dir, &hello))
        });
    }

    pub(super) fn act(&mut self, ctx: &Context, act: Act) {
        let Stage::Open(open) = &mut self.stage else {
            return;
        };
        let t = self.config.language.texts();
        let (dir, params) = (self.dir.clone(), self.params);
        match act {
            Act::Lock => self.lock(ctx),
            Act::Unlock(id, password) => {
                let account = open.account.clone();
                self.start(ctx, move || {
                    let mut account = match account.lock() {
                        Ok(account) => account,
                        Err(_) => return Outcome::Unlocked(id, Some(Refusal::NotOpened)),
                    };
                    let refusal = match account.unlock_chat(&id, &password) {
                        Ok(true) => None,
                        Ok(false) => Some(Refusal::Wrong),
                        Err(_) => Some(Refusal::NotChecked),
                    };
                    Outcome::Unlocked(id, refusal)
                });
            }
            Act::Setup(Request::Create(new)) => {
                let hello = self.hello.clone();
                self.start(ctx, move || {
                    let added = new.add(&dir, params, &*hello, t);
                    Outcome::Answered(added.map(|()| t.account_added))
                });
            }
            Act::Setup(request) => self.answer(ctx, request),
            Act::Wish(Wish::Configure(config)) => {
                if config.save(&dir).is_err() {
                    open.refuse(t.not_saved);
                }
                let ways = |config: &Config| (config.tor, config.bluetooth);
                if ways(&config) != ways(&self.config) {
                    open.connect(&config, ctx);
                }
                self.config = config;
                self.styled = false;
                ctx.request_repaint();
            }
            Act::Wish(Wish::AddAccount) => match free_index(&dir) {
                Some(_) => open.add_account(ctx, self.hello.clone()),
                None => open.refuse(t.accounts_full),
            },
            Act::Wish(Wish::ChangePassword {
                which,
                current,
                new,
            }) => {
                let index = open.index;
                self.start(ctx, move || {
                    let changed = change_password(&dir, index, which, &current, &new, t);
                    Outcome::Answered(changed.map(|()| t.password_changed))
                });
            }
        }
    }

    pub(super) fn answer(&mut self, ctx: &Context, request: Request) {
        match request {
            // Only for another account.
            Request::Cancel => {}
            Request::Identity { words, password } => self.start(ctx, move || {
                Outcome::Identity(keys::identity(&words, &password))
            }),
            Request::Create(new) => {
                let (dir, params) = (self.dir.clone(), self.params);
                let enter = self.enter(ctx);
                let (hello, t) = (self.hello.clone(), self.texts());
                self.start(ctx, move || {
                    // Another BirdNest may have been faster in the same folder.
                    if has_accounts(&dir) {
                        return Outcome::Go(begin(&dir, &hello));
                    }
                    match new.create(&dir, params, &*hello, t) {
                        Ok(account) => Outcome::Go(enter(0, account)),
                        Err(error) => Outcome::NotCreated(error),
                    }
                });
            }
        }
    }
}

/// The error says what to do.
fn change_password(
    dir: &Path,
    index: u8,
    which: Password,
    current: &str,
    new: &str,
    t: &'static Texts,
) -> Result<(), &'static str> {
    let Ok(Some(mut keys)) = KeyFile::load(dir) else {
        return Err(t.unreadable_text);
    };
    let key = match keys.open(current) {
        Ok(Some(Opened::Account { index: found, key })) if found == index => key,
        Ok(_) => return Err(t.wrong_password),
        Err(_) => return Err(t.not_checked),
    };
    let changed = match which {
        Password::Main => keys.change_account(index, &key, new),
        Password::Wipe => keys.set_wipe(new),
    };
    changed.map_err(|error| match error {
        KeyError::Taken => t.password_taken,
        KeyError::TooShort => t.too_short,
        _ => t.not_checked,
    })?;
    keys.save(dir).map_err(|_| t.not_saved)
}
