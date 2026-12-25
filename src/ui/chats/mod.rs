mod bubble;
mod chat;
mod conversation;
mod list;
mod opened;

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use anyhow::Result;
use chat::Chat;
use eframe::egui::{Context, Key, KeyboardShortcut, Modifiers, Response, Stroke, Ui};
use iroh::{EndpointAddr, EndpointId, SecretKey};
use list::Row;

use crate::chat::{Message, State};
use crate::config::Config;
use crate::i18n::{Lang, Texts};
use crate::keys::KeyError;
use crate::keys::hello::Hello;
use crate::net::{Net, NetEvent, NetOptions};
use crate::pair::PairEvent;
use crate::store::{Account, Contact, Mode};
use crate::ui::form::Secret;
use crate::ui::pairing::{Move, Pairing, Reached};
use crate::ui::settings::{Settings, Wish};
use crate::ui::setup::{Request, Setup};
use crate::ui::ways::Ways;
use crate::ui::{Refusal, forget_typing, theme};

const LOCK: KeyboardShortcut = KeyboardShortcut::new(Modifiers::COMMAND, Key::L);

/// What the app has to do.
pub(crate) enum Act {
    Lock,
    Unlock(EndpointId, Secret),
    Wish(Wish),
    Setup(Request),
}

/// An account in use. Dropping it leaves the network, which can take a second.
pub(crate) struct Open {
    pub(crate) index: u8,
    pub(crate) account: Arc<Mutex<Account>>,
    /// `None` if there was no way to start it.
    net: Option<Net>,
    events: Receiver<NetEvent>,
    own: EndpointId,
    name: String,
    mode: Mode,
    lang: Lang,
    rows: Vec<Row>,
    near: HashSet<EndpointId>,
    ways: Ways,
    search: String,
    chat: Option<Chat>,
    drafts: HashMap<EndpointId, Secret>,
    view: View,
    /// The account knows more than `rows` and `chat`.
    stale: bool,
}

enum View {
    Chat,
    Pairing(Pairing),
    Settings(Settings),
    Setup(Box<Setup>),
}

enum Choice {
    Chat(EndpointId),
    AddContact,
    Settings,
    Lock,
}

impl Open {
    pub(crate) fn start(
        index: u8,
        account: Account,
        options: NetOptions,
        config: &Config,
        ctx: &Context,
    ) -> Open {
        let mut open = Open {
            index,
            net: None,
            events: channel().1,
            own: account.secret_key().public(),
            name: account.profile().name.clone(),
            mode: account.profile().mode,
            lang: config.language,
            rows: Vec::new(),
            near: HashSet::new(),
            ways: Ways::new(options, account.profile().mode),
            search: String::new(),
            chat: None,
            drafts: HashMap::new(),
            view: View::Chat,
            stale: false,
            account: Arc::new(Mutex::new(account)),
        };
        // Before the network starts, so only what comes in from now on counts as new.
        let account = open.account.clone();
        open.load(&account.lock().unwrap_or_else(PoisonError::into_inner));
        open.connect(config, ctx);
        open
    }

    /// Again after a way was turned on or off. The old connections end first, which can
    /// take a second.
    pub(crate) fn connect(&mut self, config: &Config, ctx: &Context) {
        self.net = None;
        self.near.clear();
        let (sender, events) = channel();
        self.events = events;
        let ctx = ctx.clone();
        // Without a network the chats can still be read.
        let wake = move || ctx.request_repaint();
        let options = self.ways.options(config);
        self.net = Net::start(self.account.clone(), options, sender, wake).ok();
    }

    /// Something went wrong in the middle of a change, so the account has to be opened anew.
    pub(crate) fn is_broken(&self) -> bool {
        self.account.is_poisoned()
    }

    /// Takes in what the network has done. Returns whether messages have arrived.
    pub(crate) fn poll(&mut self, ctx: &Context) -> bool {
        while let Ok(event) = self.events.try_recv() {
            self.stale = true;
            match event {
                NetEvent::Online(id) => {
                    self.near.insert(id);
                }
                NetEvent::Offline(id) => {
                    self.near.remove(&id);
                }
                NetEvent::Changed(_) => {}
                NetEvent::Way(way, state) => {
                    self.ways.heard(way, state);
                }
                NetEvent::Pair(event) => self.paired(ctx, event),
            }
        }
        if !self.stale {
            return false;
        }
        let account = self.account.clone();
        // Checking a password holds it for a while.
        let Ok(account) = account.try_lock() else {
            ctx.request_repaint_after(Duration::from_millis(50));
            return false;
        };
        self.load(&account)
    }

    fn paired(&mut self, ctx: &Context, event: PairEvent) {
        let View::Pairing(pairing) = &mut self.view else {
            return;
        };
        if let PairEvent::Done(id) = event {
            self.turn_to(ctx, View::Chat);
            self.chat = Some(Chat::new(id));
        } else {
            pairing.heard(event, self.lang.texts());
        }
    }

    /// Returns whether messages have arrived.
    fn load(&mut self, account: &Account) -> bool {
        self.stale = false;
        let Ok(contacts) = account.contacts() else {
            return false;
        };
        let known = |id| self.rows.iter().find(|row| row.contact.id == id);
        let before = |id| known(id).map_or(0, |row| row.contact.unread);
        let arrived = contacts.iter().any(|c| c.unread > before(c.id));

        // Whoever hides now is not near any more.
        for hidden in contacts.iter().filter(|c| c.hidden) {
            self.near.remove(&hidden.id);
        }

        let rows = contacts.into_iter().map(|contact| {
            let last = account.newest_messages(&contact.id, 1);
            let last = last.ok().and_then(|mut last| last.pop());
            Row { contact, last }
        });
        self.rows = rows.collect();
        // Nothing tells when the messages for a locked chat came, so they go first.
        self.rows.sort_by(|a, b| {
            let rank = |c: &Contact| (c.locked && c.unread > 0, c.newest);
            let (a, b) = (&a.contact, &b.contact);
            let by_name = || self.lang.order(&a.name, &b.name);
            rank(b).cmp(&rank(a)).then_with(by_name)
        });

        if let Some(chat) = &mut self.chat {
            match self.rows.iter().find(|row| row.contact.id == chat.id) {
                Some(row) => chat.load(account, row.contact.locked),
                None => self.chat = None,
            }
        }
        arrived
    }

    /// Changes the account and shows the result.
    fn change<T>(&mut self, change: impl FnOnce(&mut Account) -> Result<T>) -> Option<T> {
        let account = self.account.clone();
        let mut account = account.lock().unwrap_or_else(PoisonError::into_inner);
        let done = change(&mut account);
        self.load(&account);
        if let Some(chat) = &mut self.chat {
            chat.unsaved = done.is_err();
        }
        done.ok()
    }

    fn row(&self, id: &EndpointId) -> Option<&Row> {
        self.rows.iter().find(|row| row.contact.id == *id)
    }

    /// Leaves the screen that is open now.
    fn turn_to(&mut self, ctx: &Context, view: View) {
        let is_pairing = matches!(view, View::Pairing(_));
        if let Some(net) = &self.net
            && (is_pairing || matches!(self.view, View::Pairing(_)))
        {
            net.pairing(is_pairing);
        }
        if let Some(chat) = &mut self.chat {
            chat.close_opened();
        }
        forget_typing(ctx);
        self.view = view;
    }

    /// Returns to the settings with an answer to a wish.
    pub(crate) fn tell(&mut self, ctx: &Context, notice: &'static str) {
        self.turn_to(ctx, View::Settings(Settings::with_notice(notice)));
    }

    /// The wish could not be fulfilled, so what was typed stays.
    pub(crate) fn refuse(&mut self, error: &'static str) {
        match &mut self.view {
            View::Settings(settings) => settings.refuse(error),
            View::Setup(setup) => setup.failed(error),
            View::Chat | View::Pairing(_) => {}
        }
    }

    pub(crate) fn addr(&self) -> Option<EndpointAddr> {
        self.net.as_ref().and_then(Net::addr)
    }

    /// Also while a Secret account is being added.
    pub(crate) fn is_secret(&self) -> bool {
        self.mode == Mode::Secret || matches!(&self.view, View::Setup(s) if s.is_secret())
    }

    pub(crate) fn add_account(&mut self, ctx: &Context, hello: Arc<dyn Hello>) {
        self.turn_to(ctx, View::Setup(Box::new(Setup::new(true, hello))));
    }

    pub(crate) fn identified(
        &mut self,
        ctx: &Context,
        t: &'static Texts,
        secret: Result<SecretKey, KeyError>,
    ) {
        if let View::Setup(setup) = &mut self.view {
            setup.identified(ctx, t, secret);
        }
    }

    /// The answer to `Act::Unlock`.
    pub(crate) fn unlocked(&mut self, id: EndpointId, refusal: Option<Refusal>) {
        self.stale = true;
        if let View::Pairing(pairing) = &mut self.view {
            if pairing.unlocked(id, refusal, self.lang.texts())
                && let Some(net) = &self.net
            {
                net.pair_confirm(id, None);
            }
        } else if let Some(chat) = self.chat.as_mut().filter(|chat| chat.id == id) {
            chat.refusal = refusal;
            chat.fresh = true;
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        t: &'static Texts,
        config: &Config,
        busy: bool,
    ) -> Option<Act> {
        self.lang = config.language;
        if ui.input_mut(|i| i.consume_shortcut(&LOCK)) {
            return Some(Act::Lock);
        }
        if let View::Setup(setup) = &mut self.view {
            return match setup.show(ui, t, busy)? {
                Request::Cancel => {
                    self.turn_to(ui.ctx(), View::Settings(Settings::default()));
                    None
                }
                request => Some(Act::Setup(request)),
            };
        }
        // The number is all that counts while it is there.
        let whole_window = matches!(&self.view, View::Pairing(p) if p.needs_whole_window());
        if !whole_window && let Some(choice) = self.contacts(ui, t) {
            match choice {
                Choice::Lock => return Some(Act::Lock),
                Choice::AddContact => {
                    if !matches!(self.view, View::Pairing(_)) {
                        self.turn_to(ui.ctx(), View::Pairing(Pairing::default()));
                    }
                }
                Choice::Settings => {
                    self.turn_to(ui.ctx(), View::Settings(Settings::default()));
                }
                Choice::Chat(id) => self.select(ui.ctx(), id),
            }
        }
        match &mut self.view {
            View::Chat => self.show_chat(ui, t, busy),
            View::Pairing(pairing) => {
                let known = |id| {
                    let row = self.rows.iter().find(|row| row.contact.id == id);
                    row.map(|row| row.contact.locked)
                };
                let net = self.net.as_ref();
                let reached = Reached {
                    lan: net.is_some_and(|net| net.addr().is_some()),
                    code: net.and_then(Net::code).cloned(),
                };
                let go = pairing.show(ui, t, (self.own, self.mode), &reached, known, busy)?;
                self.pair(ui.ctx(), go)
            }
            View::Settings(settings) => {
                let who = (&self.own, self.name.as_str(), self.mode);
                let wish = settings.show(ui, t, who, &self.ways, config, busy);
                wish.map(Act::Wish)
            }
            View::Setup(_) => None,
        }
    }

    fn pair(&mut self, ctx: &Context, go: Move) -> Option<Act> {
        match (go, &self.net) {
            (Move::Unlock(id, password), _) => return Some(Act::Unlock(id, password)),
            (Move::Close, _) => self.turn_to(ctx, View::Chat),
            (Move::Call(id), Some(net)) => net.pair_with(id),
            (Move::CallFar(code), Some(net)) => net.pair_far(code),
            (Move::Confirm(id, password), Some(net)) => {
                net.pair_confirm(id, password.map(|p| p.to_string()));
            }
            (Move::Cancel, Some(net)) => net.pair_cancel(),
            (_, None) => {}
        }
        None
    }
}

fn is_readable(message: &Message) -> bool {
    message.state != State::Unreadable
}

fn focus_outline(ui: &Ui, response: &Response) -> Stroke {
    if response.has_focus() {
        Stroke::new(2.0, theme::colors(ui).accent)
    } else {
        Stroke::NONE
    }
}
