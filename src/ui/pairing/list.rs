use eframe::egui::{Align, Label, Layout, RichText, ScrollArea, Ui};
use iroh::EndpointId;

use super::{Choice, Pairing, Reached};
use crate::i18n::Texts;
use crate::ui::form::{FIELD, entered, field, text_width};
use crate::ui::theme;

impl Pairing {
    pub(super) fn list(
        &mut self,
        ui: &mut Ui,
        t: &Texts,
        reached: &Reached,
        is_known: impl Fn(EndpointId) -> bool,
    ) -> Option<Choice> {
        let mut choice = None;
        let muted = theme::colors(ui).muted;
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if theme::quiet_button(ui, t.close).clicked() {
                choice = Some(Choice::Close);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.heading(t.add_contact);
                if reached.lan {
                    ui.label(RichText::new(t.nearby_text).color(muted));
                }
            });
        });
        if let Some(notice) = self.notice {
            let colors = theme::colors(ui);
            let is_good = notice == t.far.copied;
            let color = if is_good {
                colors.accent
            } else {
                colors.danger
            };
            ui.colored_label(color, notice);
        }
        ui.add_space(8.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            if reached.lan {
                choice = self.nearby(ui, t, is_known).or(choice.take());
                ui.add_space(28.0);
            }
            choice = self.far_away(ui, t, reached).or(choice.take());
        });
        choice
    }

    fn nearby(
        &self,
        ui: &mut Ui,
        t: &Texts,
        is_known: impl Fn(EndpointId) -> bool,
    ) -> Option<Choice> {
        let mut choice = None;
        ui.label(theme::bold(t.nearby_title).size(19.0));
        if self.nearby.is_empty() {
            ui.label(t.nobody_nearby);
        }
        for peer in &self.nearby {
            ui.horizontal(|ui| {
                theme::person(ui, &peer.id, 40.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if is_known(peer.id) {
                        t.add_again
                    } else {
                        t.add
                    };
                    if theme::quiet_button(ui, label).clicked() {
                        choice = Some(Choice::Call(peer.clone()));
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        let name = theme::bold(&peer.name).size(19.0);
                        ui.add(Label::new(name).truncate());
                    });
                });
            });
            ui.separator();
        }
        ui.scope(|ui| {
            ui.set_max_width(text_width(ui));
            let muted = theme::colors(ui).muted;
            ui.label(theme::small(t.not_seen_text, muted));
        });
        choice
    }

    fn far_away(&mut self, ui: &mut Ui, t: &Texts, reached: &Reached) -> Option<Choice> {
        let mut choice = None;
        let muted = theme::colors(ui).muted;
        ui.label(theme::bold(t.far.add_title).size(19.0));
        ui.set_max_width(text_width(ui));
        if reached.code.is_none() {
            ui.label(RichText::new(t.far.add_needs_tor).color(muted));
            return None;
        }
        ui.label(RichText::new(t.far.add_text).color(muted));
        ui.add_space(4.0);
        if theme::quiet_button(ui, t.far.copy_code).clicked() {
            choice = Some(Choice::CopyCode);
        }
        ui.add_space(8.0);
        let field = field(t.far.their_code, self.code_error.is_some(), FIELD);
        let field = field.show_below_label(ui, &mut self.their_code);
        if field.changed() {
            self.code_error = None;
        }
        let done = entered(ui, &field);
        if let Some(error) = self.code_error {
            ui.colored_label(theme::colors(ui).danger, error);
        }
        ui.add_space(4.0);
        let call = |ui: &mut Ui| theme::main_button(ui, t.far.call, 130.0).clicked();
        if ui.horizontal(call).inner || done {
            choice = Some(Choice::CallFar);
        }
        choice
    }
}
