use eframe::egui::{Align, Frame, Layout, Margin, RichText, Ui, vec2};

use super::{Setup, Step};
use crate::i18n::Texts;
use crate::keys::check_number;
use crate::pair::MAX_NAME;
use crate::store::Mode;
use crate::ui::form::{FIELD, entered, field, focus, text_width};
use crate::ui::theme::{self, Field};

impl Setup {
    /// Returns whether Enter was pressed in the last field.
    pub(super) fn content(&mut self, ui: &mut Ui, t: &'static Texts) -> bool {
        let (title, text) = match self.step {
            Step::Name => (t.name_title, t.name_text),
            Step::Words if self.recovering => (t.words_type_title, t.words_type_text),
            Step::Words => (t.words_title, t.words_text),
            Step::Recovery if self.recovering => (t.recovery_type_title, t.recovery_type_text),
            Step::Recovery => (t.recovery_title, t.recovery_text),
            Step::Number if self.recovering => (t.number_compare_title, t.number_compare_text),
            Step::Number => (t.number_title, t.number_text),
            Step::Main if self.another => (t.main_title, t.another_main_text),
            Step::Main => (t.main_title, t.main_text),
            Step::Wipe => (t.wipe_title, t.wipe_text),
        };
        let muted = theme::colors(ui).muted;
        ui.heading(title);
        ui.add_space(4.0);
        ui.scope(|ui| {
            ui.set_max_width(text_width(ui));
            ui.label(RichText::new(text).color(muted));
        });
        ui.add_space(16.0);

        let fresh = std::mem::take(&mut self.fresh);
        let wrong = self.error.is_some();
        let done = match self.step {
            Step::Name => self.name_and_mode(ui, t, fresh),
            Step::Words if self.recovering => {
                let field = field(t.words_label, wrong, text_width(ui));
                focus(&field.show_tall(ui, &mut self.typed_words), fresh);
                false
            }
            Step::Words => {
                word_grid(ui, &self.new_words);
                false
            }
            Step::Recovery if self.recovering => self.old_recovery(ui, t, fresh),
            Step::Recovery => self.recovery.show(ui, t, wrong, fresh),
            Step::Number => {
                if let Some(secret) = &self.secret {
                    let number = format!("{:04}", check_number(&secret.public()));
                    ui.label(theme::bold(&number).size(60.0));
                }
                false
            }
            Step::Main => self.main.show(ui, t, wrong, fresh),
            Step::Wipe => self.wipe.show(ui, t, wrong, fresh),
        };
        if let Some(error) = self.error {
            ui.add_space(4.0);
            ui.colored_label(theme::colors(ui).danger, error);
        }
        done
    }

    fn name_and_mode(&mut self, ui: &mut Ui, t: &Texts, fresh: bool) -> bool {
        let field = field(t.name_label, self.error.is_some(), FIELD);
        let name = field.show_below_label(ui, &mut self.name);
        focus(&name, fresh);
        if let Some((end, _)) = self.name.char_indices().nth(MAX_NAME) {
            self.name.truncate(end);
        }
        // A small window has no room for all three texts, so only the chosen one is told.
        let short = ui.clip_rect().height() < 500.0;
        ui.add_space(if short { 6.0 } else { 20.0 });
        ui.label(t.mode_label);
        ui.add_space(4.0);
        // The usual outline is too faint for a circle.
        ui.visuals_mut().widgets.inactive.bg_stroke.color = theme::colors(ui).muted;
        let ready = self.hello_ready(ui.ctx());
        for (mode, label, text) in [
            (Mode::Normal, t.mode_normal, t.mode_normal_text),
            (Mode::Safe, t.mode_safe, t.mode_safe_text),
            (Mode::Secret, t.mode_secret, t.secret.mode_text),
        ] {
            let secret = mode == Mode::Secret;
            ui.add_enabled_ui(!secret || ready == Some(true), |ui| {
                ui.radio_value(&mut self.mode, mode, theme::bold(label));
            });
            let off = secret && ready == Some(false);
            let below_label = Margin {
                left: 24,
                ..Margin::ZERO
            };
            Frame::new().inner_margin(below_label).show(ui, |ui| {
                ui.set_max_width(text_width(ui));
                if !short || self.mode == mode {
                    let muted = theme::colors(ui).muted;
                    ui.label(RichText::new(text).color(muted));
                }
                if off {
                    ui.label(t.secret.mode_off);
                }
            });
            ui.add_space(if short { 2.0 } else { 6.0 });
        }
        entered(ui, &name)
    }

    fn old_recovery(&mut self, ui: &mut Ui, t: &Texts, fresh: bool) -> bool {
        let wrong = self.error.is_some();
        let password = Field {
            secret: true,
            ..field(t.password, wrong, FIELD)
        }
        .show_below_label(ui, &mut self.recovery.first);
        focus(&password, fresh);
        ui.add_space(8.0);
        let number = field(t.number_label, wrong, 120.0);
        let number = number.show_below_label(ui, &mut self.typed_number);
        focus(&number, entered(ui, &password));
        entered(ui, &number)
    }
}

fn word_grid(ui: &mut Ui, words: &str) {
    let colors = theme::colors(ui);
    ui.spacing_mut().item_spacing.x = 28.0;
    ui.columns(4, |columns| {
        for (i, word) in words.split(' ').enumerate() {
            let ui = &mut columns[i % 4];
            let row = ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.set_height(30.0);
                let right = Layout::right_to_left(Align::Center);
                ui.allocate_ui_with_layout(vec2(22.0, 30.0), right, |ui| {
                    ui.label(theme::small(&(i + 1).to_string(), colors.muted));
                });
                ui.label(RichText::new(word).size(19.0));
            });
            let line = row.response.rect.bottom() + 4.0;
            let stroke = ui.visuals().widgets.noninteractive.bg_stroke;
            ui.painter().hline(ui.max_rect().x_range(), line, stroke);
        }
    });
}
