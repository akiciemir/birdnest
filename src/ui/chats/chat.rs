use eframe::egui::{
    Align, CentralPanel, Frame, Label, Layout, Margin, Modal, Panel, Popup, RichText, Stroke, Ui,
    UiBuilder, pos2, vec2,
};
use iroh::EndpointId;

use super::conversation::excess;
use super::list::Row;
use super::opened::{self, Opened};
use super::{Act, Open};
use crate::chat::{Message, MessageId};
use crate::i18n::{Lang, Texts};
use crate::store::{Account, Contact, Mode};
use crate::ui::form::{Secret, entered, field, focus};
use crate::ui::theme::{self, Field, Icon};
use crate::ui::{Refusal, forget_typing, page};

/// So many messages are shown at first, and as many more on request.
const PAGE: u32 = 200;

/// The conversation on the right.
pub(super) struct Chat {
    pub(super) id: EndpointId,
    pub(super) messages: Vec<Message>,
    limit: u32,
    pub(super) has_older: bool,
    /// The first message before older ones were added, to stay where the user was.
    pub(super) anchor: Option<MessageId>,
    /// Height of all messages, to put a few of them at the bottom.
    pub(super) height: f32,
    /// Scrolls to the end once.
    pub(super) follow: bool,
    /// Just opened, so its field gets the focus.
    pub(super) fresh: bool,
    password: Secret,
    pub(super) refusal: Option<Refusal>,
    question: Option<Question>,
    pub(super) unreadable: bool,
    pub(super) unsaved: bool,
    /// `once` messages being read. Their text exists nowhere else.
    pub(super) opened: Vec<Opened>,
}

#[derive(Clone, Copy)]
enum Question {
    DeleteChat,
    RemoveContact,
}

pub(super) enum Deed {
    Send,
    ShowOlder,
    DeleteMessage(MessageId),
    Reveal(MessageId),
    LockChat,
    DeleteChat,
    RemoveContact,
    Unlock(Secret),
}

/// What a chat needs to know to show itself.
pub(super) struct Place<'a> {
    pub(super) t: &'static Texts,
    pub(super) lang: Lang,
    contact: &'a Contact,
    near: bool,
    mode: Mode,
    busy: bool,
}

impl Open {
    pub(super) fn show_chat(&mut self, ui: &mut Ui, t: &'static Texts, busy: bool) -> Option<Act> {
        self.mark_read(ui);
        let row = |id| self.rows.iter().find(|row| row.contact.id == id);
        let open = self.chat.as_mut();
        let Some((chat, row)) = open.and_then(|chat| row(chat.id).map(|row| (chat, row))) else {
            self.welcome(ui, t);
            return None;
        };
        let id = chat.id;
        let draft = self.drafts.entry(id).or_default();
        let near = self.near.contains(&id);
        let place = Place {
            t,
            lang: self.lang,
            contact: &row.contact,
            near,
            mode: self.mode,
            busy,
        };
        let deed = chat.show(ui, &place, draft)?;
        match deed {
            Deed::Unlock(password) => return Some(Act::Unlock(id, password)),
            Deed::Send => self.send(id),
            Deed::ShowOlder => {
                chat.anchor = chat.messages.first().map(|message| message.id);
                chat.limit += PAGE;
                self.stale = true;
                ui.ctx().request_repaint();
            }
            Deed::LockChat => {
                self.drafts.remove(&id);
                forget_typing(ui.ctx());
                self.change(|account| {
                    account.lock_chat(&id);
                    Ok(())
                });
                self.chat = Some(Chat::new(id));
            }
            Deed::DeleteMessage(message) => {
                self.change(|account| account.delete_message(&id, message));
                self.flush(id);
            }
            Deed::Reveal(message) => {
                // Listed first, so that reloading keeps the message in its place.
                chat.opened.push(Opened::new(message));
                let text = self.change(|account| account.reveal(&id, message));
                if let Some(chat) = &mut self.chat {
                    opened::read(&mut chat.opened, message, text);
                }
                self.flush(id);
                ui.ctx().request_repaint();
            }
            Deed::DeleteChat => {
                chat.opened.clear();
                self.change(|account| account.delete_chat(&id));
                self.flush(id);
            }
            Deed::RemoveContact => {
                if self.change(|account| account.remove_contact(&id)).is_some() {
                    self.drafts.remove(&id);
                    forget_typing(ui.ctx());
                }
                self.flush(id);
            }
        }
        None
    }

    /// What is on the screen while the user is here.
    fn mark_read(&mut self, ui: &Ui) {
        let Some(id) = self.chat.as_ref().map(|chat| chat.id) else {
            return;
        };
        let unread = |row: &Row| !row.contact.locked && row.contact.unread > 0;
        if self.row(&id).is_some_and(unread) && ui.input(|i| i.raw.focused) {
            self.change(|account| account.mark_read(&id));
        }
    }

    pub(super) fn send(&mut self, id: EndpointId) {
        let Some(text) = self.drafts.get(&id).map(|draft| draft.trim()) else {
            return;
        };
        if text.is_empty() || excess(text) > 0 {
            return;
        }
        let text = Secret::new(text.into());
        if self.change(|account| account.send(&id, &text)).is_some() {
            self.drafts.remove(&id);
            if let Some(chat) = &mut self.chat {
                chat.follow = true;
            }
            self.flush(id);
        }
    }

    fn flush(&self, id: EndpointId) {
        if let Some(net) = &self.net {
            net.flush(id);
        }
    }
}

impl Chat {
    pub(super) fn new(id: EndpointId) -> Chat {
        Chat {
            id,
            messages: Vec::new(),
            limit: PAGE,
            has_older: false,
            anchor: None,
            height: 0.0,
            follow: false,
            fresh: true,
            password: Secret::default(),
            refusal: None,
            question: None,
            unreadable: false,
            unsaved: false,
            opened: Vec::new(),
        }
    }

    pub(super) fn load(&mut self, account: &Account, locked: bool) {
        let before = std::mem::take(&mut self.messages);
        self.unreadable = false;
        if locked {
            self.opened.clear();
            return;
        }
        match account.newest_messages(&self.id, self.limit + 1) {
            Ok(messages) => self.messages = messages,
            Err(_) => self.unreadable = true,
        }
        self.has_older = self.messages.len() > self.limit as usize;
        if self.has_older {
            self.messages.remove(0);
        }
        opened::keep(&self.opened, before, &mut self.messages);
    }

    pub(super) fn show(&mut self, ui: &mut Ui, place: &Place, draft: &mut Secret) -> Option<Deed> {
        opened::expire(&mut self.opened, &mut self.messages, ui.ctx());
        let mut deed = self.header(ui, place);
        if place.contact.locked {
            page(ui, |ui| deed = self.lock_form(ui, place).or(deed.take()));
        } else {
            let bg = theme::colors(ui).bg;
            let frame = Frame::new().fill(bg);
            let below =
                Panel::bottom("composer")
                    .show_separator_line(false)
                    .frame(frame.inner_margin(Margin {
                        left: 24,
                        right: 24,
                        top: 8,
                        bottom: 18,
                    }));
            below.show(ui, |ui| {
                deed = self.composer(ui, place.t, draft).or(deed.take())
            });
            let rest = CentralPanel::default().frame(frame.inner_margin(Margin::symmetric(24, 0)));
            rest.show(ui, |ui| deed = self.conversation(ui, place).or(deed.take()));
        }
        self.ask(ui, place).or(deed)
    }

    fn header(&mut self, ui: &mut Ui, place: &Place) -> Option<Deed> {
        let colors = theme::colors(ui);
        let t = place.t;
        let header = Panel::top("chat header").exact_size(72.0).frame(
            Frame::new().fill(colors.bg).inner_margin(Margin {
                left: 24,
                right: 12,
                ..Margin::ZERO
            }),
        );
        let mut deed = None;
        header.show(ui, |ui| {
            let rect = ui.max_rect();
            let egg = theme::egg_size(32.0);
            let corner = pos2(rect.left(), rect.center().y - egg.y / 2.0);
            theme::paint_person(ui.painter(), &self.id, corner, egg.x);

            let mut beside = rect;
            beside.min += vec2(egg.x + 14.0, 13.0);
            beside.max.x -= theme::HEIGHT + 8.0;
            let beside = UiBuilder::new()
                .max_rect(beside)
                .layout(Layout::top_down(Align::Min));
            ui.scope_builder(beside, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let name = theme::bold(&place.contact.name).size(20.0);
                ui.add(Label::new(name).truncate());
                let (text, color) = if place.contact.hidden || place.mode == Mode::Secret {
                    (t.goes_when_you_meet, colors.muted)
                } else if place.near {
                    (t.is_near, colors.accent)
                } else {
                    (t.is_away, colors.muted)
                };
                ui.label(theme::small(text, color));
            });

            let right = UiBuilder::new()
                .max_rect(rect)
                .layout(Layout::right_to_left(Align::Center));
            ui.scope_builder(right, |ui| {
                let menu = theme::icon_button(ui, Icon::More, t.chat_menu);
                Popup::menu(&menu).show(|ui| {
                    if place.mode.has_chat_passwords()
                        && !place.contact.locked
                        && theme::menu_item(ui, t.lock_chat)
                    {
                        deed = Some(Deed::LockChat);
                    }
                    if theme::menu_item(ui, t.delete_chat) {
                        self.question = Some(Question::DeleteChat);
                    }
                    if theme::menu_item(ui, t.remove_contact) {
                        self.question = Some(Question::RemoveContact);
                    }
                });
            });
        });
        deed
    }

    fn lock_form(&mut self, ui: &mut Ui, place: &Place) -> Option<Deed> {
        let (t, busy) = (place.t, place.busy);
        let mut tried = false;
        theme::column(ui, vec2(340.0, 330.0), |ui| {
            let muted = theme::colors(ui).muted;
            ui.label(theme::bold(t.locked_title).size(26.0));
            let unread = place.contact.unread;
            // One label either way: the field below must not lose the focus when a
            // message arrives.
            let text = if unread > 0 {
                let count = t.new_messages.replace("{n}", &unread.to_string());
                format!("{count}. {}", t.locked_text)
            } else {
                t.locked_text.into()
            };
            ui.label(RichText::new(text).color(muted));
            ui.add_space(6.0);
            let field = Field {
                secret: true,
                ..field(t.chat_password, self.refusal.is_some() && !busy, 340.0)
            };
            let field = ui.add_enabled_ui(!busy, |ui| field.show(ui, &mut self.password));
            let field = field.inner;
            tried = entered(ui, &field);
            focus(&field, !busy && std::mem::take(&mut self.fresh));
            let label = if busy { t.working } else { t.open_chat };
            ui.vertical_centered(|ui| {
                let button = |ui: &mut Ui| theme::main_button(ui, label, 340.0);
                tried |= ui.add_enabled_ui(!busy, button).inner.clicked();
            });
            if let Some(refusal) = self.refusal.filter(|_| !busy) {
                ui.colored_label(theme::colors(ui).danger, refusal.text(t));
            }
            ui.add_space(4.0);
            ui.label(theme::small(t.chat_forgotten, muted));
        });
        if !tried || busy || self.password.is_empty() {
            return None;
        }
        self.refusal = None;
        forget_typing(ui.ctx());
        Some(Deed::Unlock(std::mem::take(&mut self.password)))
    }

    /// Both sides lose the messages, so this needs a second click.
    fn ask(&mut self, ui: &mut Ui, place: &Place) -> Option<Deed> {
        let t = place.t;
        let question = self.question?;
        let (title, text, yes) = match question {
            Question::DeleteChat => (t.delete_chat_title, t.delete_chat_text, t.delete_chat),
            Question::RemoveContact => (
                t.remove_contact_title,
                t.remove_contact_text,
                t.remove_contact,
            ),
        };
        let bg = theme::colors(ui).bg;
        let line = theme::colors(ui).line;
        let frame = Frame::new()
            .fill(bg)
            .stroke(Stroke::new(1.0, line))
            .corner_radius(12)
            .inner_margin(24);
        let mut deed = None;
        let modal = Modal::new(ui.scope_id().with("question")).frame(frame);
        let modal = modal.show(ui.ctx(), |ui| {
            ui.set_width(400.0);
            ui.label(theme::bold(title).size(22.0));
            ui.label(text.replace("{name}", &place.contact.name));
            ui.add_space(12.0);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if theme::main_button(ui, yes, 0.0).clicked() {
                    deed = Some(match question {
                        Question::DeleteChat => Deed::DeleteChat,
                        Question::RemoveContact => Deed::RemoveContact,
                    });
                }
                if theme::quiet_button(ui, t.cancel).clicked() {
                    ui.close();
                }
            });
        });
        if deed.is_some() || modal.should_close() {
            self.question = None;
        }
        deed
    }
}
