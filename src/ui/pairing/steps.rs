use eframe::egui::{Align, Button, Label, Layout, RichText, Ui, vec2};
use iroh::EndpointId;

use super::{Choice, Form};
use crate::i18n::Texts;
use crate::pair::Nearby;
use crate::ui::form::{FIELD, entered, field, focus};
use crate::ui::theme::{self, Field};

pub(super) fn wait(
    ui: &mut Ui,
    t: &Texts,
    with: &EndpointId,
    title: &str,
    text: &str,
) -> Option<Choice> {
    let mut choice = None;
    theme::centered(ui, vec2(440.0, 280.0), |ui| {
        theme::person(ui, with, 74.0);
        ui.add_space(12.0);
        ui.label(theme::bold(title).size(26.0));
        ui.label(RichText::new(text).color(theme::colors(ui).muted));
        ui.add_space(12.0);
        if theme::quiet_button(ui, t.cancel).clicked() {
            choice = Some(Choice::Cancel);
        }
    });
    choice
}

pub(super) fn compare(
    ui: &mut Ui,
    t: &Texts,
    own: EndpointId,
    with: &Nearby,
    number: [u16; 3],
) -> Option<Choice> {
    const EGG: f32 = 74.0;
    const BUTTON: f32 = 130.0;
    let mut choice = None;
    let width = ui.available_width().min(520.0);
    theme::centered(ui, vec2(width, 420.0), |ui| {
        let pair = [(own, t.you), (with.id, &*with.name)];
        ui.allocate_ui(vec2(320.0, 0.0), |ui| {
            ui.columns(2, |sides| {
                for (ui, (id, name)) in sides.iter_mut().zip(pair) {
                    ui.vertical_centered(|ui| {
                        theme::person(ui, &id, EGG);
                        ui.add(Label::new(theme::bold(name)).truncate());
                    });
                }
            });
        });
        ui.add_space(14.0);
        ui.label(theme::bold(t.number_question).size(26.0));
        let number = number.map(|part| part.to_string()).join("  ");
        ui.label(RichText::new(number).font(theme::bold_font(60.0)));
        ui.label(RichText::new(t.number_question_text).color(theme::colors(ui).muted));
        ui.add_space(14.0);
        let gap = ui.spacing().item_spacing.x;
        let row = vec2(2.0 * BUTTON + gap, theme::HEIGHT);
        ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
            if theme::main_button(ui, t.same, BUTTON).clicked() {
                choice = Some(Choice::Same);
            }
            let different = Button::new(theme::bold(t.different));
            if ui.add_sized([BUTTON, theme::HEIGHT], different).clicked() {
                choice = Some(Choice::Different);
            }
        });
    });
    choice
}

impl Form {
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        t: &'static Texts,
        with: &Nearby,
        busy: bool,
    ) -> Option<Choice> {
        let (title, text) = if self.exists {
            (t.old_chat_password_title, t.old_chat_password_text)
        } else {
            (t.new_chat_password_title, t.new_chat_password_text)
        };
        let mut choice = None;
        theme::column(ui, vec2(FIELD, 400.0), |ui| {
            let muted = theme::colors(ui).muted;
            ui.label(theme::bold(title).size(26.0));
            ui.label(RichText::new(text.replace("{name}", &with.name)).color(muted));
            ui.add_space(12.0);
            let (wrong, fresh) = (self.error.is_some(), !busy && self.fresh);
            self.fresh &= busy;
            let done = ui.add_enabled_ui(!busy, |ui| {
                if !self.exists {
                    return self.password.show(ui, t, wrong, fresh);
                }
                let field = Field {
                    secret: true,
                    ..field(t.chat_password, wrong, FIELD)
                };
                let field = field.show_below_label(ui, &mut self.password.first);
                focus(&field, fresh);
                entered(ui, &field)
            });
            if done.inner {
                choice = Some(Choice::Password);
            }
            if let Some(error) = self.error {
                ui.colored_label(theme::colors(ui).danger, error);
            }
            ui.add_space(12.0);
            let row = vec2(FIELD, theme::HEIGHT);
            ui.allocate_ui_with_layout(row, Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let label = if busy { t.working } else { t.next };
                    if theme::main_button(ui, label, 130.0).clicked() {
                        choice = Some(Choice::Password);
                    }
                });
                if theme::quiet_button(ui, t.cancel).clicked() {
                    choice = Some(Choice::Cancel);
                }
            });
        });
        choice
    }
}
