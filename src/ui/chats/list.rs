use eframe::egui::accesskit::Role;
use eframe::egui::{
    Button, CentralPanel, Color32, Context, FontId, Frame, Margin, Panel, Rect, Response, RichText,
    ScrollArea, Sense, StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use iroh::EndpointId;

use super::chat::Chat;
use super::{Choice, Open, View, focus_outline, is_readable};
use crate::chat::{Message, State};
use crate::i18n::Texts;
use crate::store::Contact;
use crate::ui::form::field;
use crate::ui::page;
use crate::ui::theme::{self, Icon};
use crate::ui::when::Moment;

pub(super) struct Row {
    pub(super) contact: Contact,
    /// `None` also for a locked chat.
    pub(super) last: Option<Message>,
}

impl Open {
    pub(super) fn select(&mut self, ctx: &Context, id: EndpointId) {
        let is_open = self.chat.as_ref().is_some_and(|chat| chat.id == id);
        if is_open && matches!(self.view, View::Chat) {
            return;
        }
        self.turn_to(ctx, View::Chat);
        self.chat = Some(Chat::new(id));
        self.stale = true;
        self.poll(ctx);
    }

    pub(super) fn contacts(&mut self, ui: &mut Ui, t: &Texts) -> Option<Choice> {
        let mut choice = None;
        let list = theme::colors(ui).list;
        let column = Panel::left("contacts")
            .exact_size(316.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(list).inner_margin(14));
        column.show(ui, |ui| {
            let above = Margin {
                top: 8,
                ..Margin::ZERO
            };
            let buttons = Panel::bottom("contact buttons")
                .show_separator_line(false)
                .frame(Frame::new().inner_margin(above));
            buttons.show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if self.net.is_none() {
                    let danger = theme::colors(ui).danger;
                    ui.label(theme::small(t.no_network, danger));
                } else {
                    self.ways.show(ui, t);
                }
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 2.0 * (theme::HEIGHT + 4.0);
                    let add = Button::new(theme::bold(t.add_contact));
                    if ui.add_sized([width, theme::HEIGHT], add).clicked() {
                        choice = Some(Choice::AddContact);
                    }
                    if theme::icon_button(ui, Icon::Settings, t.settings).clicked() {
                        choice = Some(Choice::Settings);
                    }
                    if theme::icon_button(ui, Icon::Lock, t.lock).clicked() {
                        choice = Some(Choice::Lock);
                    }
                });
            });
            let rest = CentralPanel::default().frame(Frame::NONE);
            rest.show(ui, |ui| {
                field(t.find_contact, false, f32::INFINITY).show(ui, &mut self.search);
                ui.add_space(4.0);
                ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    if let Some(id) = self.rows(ui, t) {
                        choice = Some(Choice::Chat(id));
                    }
                });
            });
        });
        choice
    }

    pub(super) fn rows(&self, ui: &mut Ui, t: &Texts) -> Option<EndpointId> {
        let now = Moment::now();
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut chosen = None;
        let mut found = false;
        for row in &self.rows {
            let id = row.contact.id;
            if !self.lang.finds(self.search.trim(), &row.contact.name) {
                continue;
            }
            found = true;
            let is_open = self.chat.as_ref().is_some_and(|chat| chat.id == id)
                && matches!(self.view, View::Chat);
            let at = row.last.as_ref().and_then(|last| Moment::of(last.at));
            let at = at.filter(|_| row.last.as_ref().is_some_and(is_readable));
            let time = at.zip(now.as_ref());
            let time = time.map_or(String::new(), |(at, now)| at.short(now, self.lang));
            if row
                .show(ui, t, self.near.contains(&id), is_open, time)
                .clicked()
            {
                chosen = Some(id);
            }
        }
        if !found && !self.rows.is_empty() {
            ui.weak(t.nobody_found);
        }
        chosen
    }

    pub(super) fn welcome(&self, ui: &mut Ui, t: &Texts) {
        page(ui, |ui| {
            theme::centered(ui, vec2(340.0, 260.0), |ui| {
                theme::person(ui, &self.own, 74.0);
                ui.add_space(12.0);
                ui.heading(&self.name);
                ui.add_space(8.0);
                let muted = theme::colors(ui).muted;
                if self.rows.is_empty() {
                    ui.label(t.no_contacts);
                    ui.label(RichText::new(t.no_contacts_text).color(muted));
                } else {
                    ui.label(RichText::new(t.choose_chat).color(muted));
                }
            });
        });
    }
}

impl Row {
    fn show(&self, ui: &mut Ui, t: &Texts, near: bool, is_open: bool, time: String) -> Response {
        let colors = theme::colors(ui);
        let contact = &self.contact;
        let count = |text: &str, n: u32| text.replace("{n}", &n.to_string());
        let (text, color) = if contact.locked && contact.unread > 0 {
            (count(t.new_messages, contact.unread), colors.accent)
        } else if contact.locked {
            (t.is_locked.into(), colors.muted)
        } else if contact.waiting > 0 && !near {
            (count(t.waiting_messages, contact.waiting), colors.wait)
        } else {
            let text = self.last.as_ref().map_or(String::new(), |last| {
                if last.once && last.state == State::Received {
                    t.secret_message.into()
                } else if is_readable(last) {
                    let start = last.text.trim_start().chars().take(80);
                    start.map(|c| if c == '\n' { ' ' } else { c }).collect()
                } else {
                    t.unreadable.into()
                }
            });
            let color = if contact.unread > 0 {
                colors.text
            } else {
                colors.muted
            };
            (text, color)
        };

        let size = vec2(ui.available_width(), 62.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        let label = format!("{}, {text}", contact.name);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_open, &label));
        if !ui.is_rect_visible(rect) {
            return response;
        }
        let fill = if is_open {
            colors.row
        } else if response.hovered() {
            colors.row.gamma_multiply(0.5)
        } else {
            Color32::TRANSPARENT
        };
        let outline = focus_outline(ui, &response);
        let painter = ui.painter();
        painter.rect(rect, 10, fill, outline, StrokeKind::Inside);
        let egg = theme::egg_size(34.0);
        let top = rect.center().y - egg.y / 2.0;
        theme::paint_person(painter, &contact.id, pos2(rect.left() + 12.0, top), egg.x);

        let left = rect.left() + 60.0;
        let mut right = rect.right() - 12.0;
        let small = FontId::proportional(14.0);
        let time = painter.layout_no_wrap(time, small.clone(), colors.muted);
        let width = right - left - time.size().x - 8.0;
        let name = contact.name.clone();
        let name = theme::line(ui, name, theme::bold_font(17.0), colors.text, width);
        painter.galley(pos2(left, rect.top() + 9.0), name, colors.text);
        let at = pos2(right - time.size().x, rect.top() + 12.0);
        painter.galley(at, time, colors.muted);

        let line = rect.top() + 42.0;
        if contact.unread > 0 && !contact.locked {
            let count = contact.unread.to_string();
            let count = painter.layout_no_wrap(count, small, colors.on_accent);
            let size = vec2((count.size().x + 12.0).max(20.0), 20.0);
            let corner = pos2(right - size.x, line - size.y / 2.0);
            let badge = Rect::from_min_size(corner, size);
            painter.rect_filled(badge, 10, colors.accent);
            painter.galley(badge.center() - count.size() / 2.0, count, colors.on_accent);
            right -= size.x + 8.0;
        }
        let mut left = left;
        if contact.locked {
            const ICON: f32 = 16.0;
            let corner = pos2(left, line - ICON / 2.0);
            theme::paint_icon(painter, Icon::Lock, corner, ICON, color);
            left += ICON + 6.0;
        }
        let text = theme::line(ui, text, FontId::proportional(16.0), color, right - left);
        painter.galley(pos2(left, line - text.size().y / 2.0), text, color);
        response
    }
}
