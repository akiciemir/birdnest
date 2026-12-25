use anyhow::Result;
use eframe::egui::{Key, Response, Ui};
use zeroize::Zeroizing;

use crate::i18n::Texts;
use crate::keys::{long_enough, long_enough_secret};
use crate::ui::theme::Field;

pub(super) type Secret = Zeroizing<String>;
pub(super) const FIELD: f32 = 380.0;
const TEXT: f32 = 620.0;

/// A new password is typed twice.
#[derive(Default)]
pub(super) struct NewPassword {
    pub(super) first: Secret,
    again: Secret,
    /// The chat password of a Secret account.
    longer: bool,
}

impl NewPassword {
    pub(super) fn of_chat(longer: bool) -> NewPassword {
        NewPassword {
            longer,
            ..NewPassword::default()
        }
    }

    pub(super) fn show(&mut self, ui: &mut Ui, t: &Texts, wrong: bool, fresh: bool) -> bool {
        let secret = |label| Field {
            secret: true,
            ..field(label, wrong, FIELD)
        };
        let label = if self.longer {
            t.new_password_secret
        } else {
            t.new_password
        };
        let first = secret(label).show_below_label(ui, &mut self.first);
        focus(&first, fresh);
        ui.add_space(8.0);
        let again = secret(t.again).show_below_label(ui, &mut self.again);
        focus(&again, entered(ui, &first));
        entered(ui, &again)
    }

    pub(super) fn check(&self, t: &'static Texts) -> Result<(), &'static str> {
        if self.longer {
            long_enough_secret(&self.first).map_err(|_| t.too_short_secret)?;
        } else {
            long_enough(&self.first).map_err(|_| t.too_short)?;
        }
        if self.first != self.again {
            return Err(t.not_repeated);
        }
        Ok(())
    }
}

/// A wider text would push everything beside it out of a small window.
pub(super) fn text_width(ui: &Ui) -> f32 {
    ui.available_width().min(TEXT)
}

pub(super) fn field(label: &str, wrong: bool, width: f32) -> Field<'_> {
    Field {
        label,
        secret: false,
        wrong,
        width,
    }
}

pub(super) fn focus(field: &Response, wanted: bool) {
    if wanted {
        field.request_focus();
    }
}

pub(crate) fn entered(ui: &Ui, field: &Response) -> bool {
    field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter))
}
