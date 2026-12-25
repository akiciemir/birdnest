use eframe::egui::{Align, Event, Id, Key, Popup, ScrollArea, SetOpenCommand, Ui};

use super::bubble::bubble;
use super::chat::{Chat, Deed, Place};
use super::{is_readable, opened};
use crate::chat::{MAX_CHARS, State};
use crate::i18n::Texts;
use crate::ui::form::{Secret, field, focus};
use crate::ui::theme;
use crate::ui::when::Moment;

impl Chat {
    pub(super) fn composer(&mut self, ui: &mut Ui, t: &Texts, draft: &mut Secret) -> Option<Deed> {
        const BUTTON: f32 = 110.0;
        let danger = theme::colors(ui).danger;
        let excess = excess(draft);
        if excess > 0 {
            let text = t.too_long.replace("{n}", &excess.to_string());
            ui.colored_label(danger, text);
        } else if self.unsaved {
            ui.colored_label(danger, t.not_saved);
        }
        let mut send = false;
        ui.horizontal(|ui| {
            let width = ui.available_width() - BUTTON - ui.spacing().item_spacing.x;
            // Each chat keeps its own cursor and its own steps to undo.
            let area = ScrollArea::vertical().id_salt(self.id.as_bytes());
            let area = area.max_height(150.0).max_width(width);
            area.show(ui, |ui| {
                let field = field(t.message, excess > 0, f32::INFINITY);
                let id = Id::unique(("message", self.id.as_bytes()));
                let field = field.show_message(ui, id, draft);
                focus(&field, std::mem::take(&mut self.fresh));
                send = field.has_focus() && ui.input(|i| i.events.iter().any(is_enter));
            });
            send |= theme::main_button(ui, t.send, BUTTON).clicked();
        });
        send.then_some(Deed::Send)
    }

    pub(super) fn conversation(&mut self, ui: &mut Ui, place: &Place) -> Option<Deed> {
        let t = place.t;
        if self.unreadable {
            ui.add_space(20.0);
            ui.colored_label(theme::colors(ui).danger, t.chat_failed);
            return None;
        }
        let mut deed = None;
        let room = ui.available_height();
        let mut area = ScrollArea::vertical()
            .id_salt(self.id.as_bytes())
            .auto_shrink(false)
            .stick_to_bottom(true);
        let spare = (room - self.height).max(0.0);
        if spare > 0.0 {
            // Or it would follow a new message before the space above has made room.
            area = area.vertical_scroll_offset(0.0);
        }
        let area = area.show(ui, |ui| {
            ui.add_space(spare);
            let top = ui.cursor().top();
            ui.add_space(20.0);
            if self.has_older {
                ui.vertical_centered(|ui| {
                    if theme::quiet_button(ui, t.older).clicked() {
                        deed = Some(Deed::ShowOlder);
                    }
                });
            }
            deed = self.lines(ui, place).or(deed.take());
            if self.follow {
                ui.scroll_to_cursor(Some(Align::BOTTOM));
            }
            ui.min_rect().bottom() - top
        });
        let height = area.inner;
        if (height - self.height).abs() < 0.5 {
            self.follow = false;
            self.anchor = None;
        } else {
            self.height = height;
            ui.ctx().request_discard("the messages take another height");
            ui.ctx().request_repaint();
        }
        deed
    }

    /// Returns a message to delete or to read.
    fn lines(&mut self, ui: &mut Ui, place: &Place) -> Option<Deed> {
        let now = Moment::now();
        let muted = theme::colors(ui).muted;
        let mut deed = None;
        let mut day: Option<Moment> = None;
        for message in &self.messages {
            let at = Moment::of(message.at).filter(|_| is_readable(message));
            let clock = at.as_ref().map_or(String::new(), Moment::clock);
            if let (Some(at), Some(now)) = (at, &now)
                && !day.as_ref().is_some_and(|day| day.is_same_day(&at))
            {
                ui.vertical_centered(|ui| {
                    ui.label(theme::small(&at.day(now, place.lang), muted));
                });
                day = Some(at);
            }
            let opened = opened::find(&self.opened, message.id);
            let covered = message.once && message.state == State::Received && opened.is_none();
            let bubble = bubble(ui, place.t, message, &clock, opened);
            if self.anchor == Some(message.id) {
                bubble.scroll_to_me(Some(Align::TOP));
            }
            // What is being read is deleted already.
            if opened.is_some() {
                continue;
            }
            if covered && bubble.clicked() {
                deed = Some(Deed::Reveal(message.id));
            }
            let wanted = (!covered && bubble.clicked()) || bubble.secondary_clicked();
            let open = wanted.then_some(SetOpenCommand::Bool(true));
            Popup::menu(&bubble).open_memory(open).show(|ui| {
                if theme::menu_item(ui, place.t.delete_message) {
                    deed = Some(Deed::DeleteMessage(message.id));
                }
            });
        }
        deed
    }
}

fn is_enter(event: &Event) -> bool {
    matches!(event, Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if !modifiers.any())
}

/// How many characters are too many.
pub(super) fn excess(text: &str) -> usize {
    text.trim().chars().count().saturating_sub(MAX_CHARS)
}
