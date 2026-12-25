use eframe::egui::{RichText, ScrollArea, Ui};
use iroh::EndpointId;

use crate::config::{Config, Theme};
use crate::i18n::{Lang, Texts};
use crate::keys::too_similar;
use crate::store::Mode;
use crate::ui::form::{FIELD, NewPassword, Secret, entered, field, focus, text_width};
use crate::ui::theme::{self, Field};
use crate::ui::ways::Ways;
use crate::ui::{forget_typing, page};

/// What the app has to do.
pub(crate) enum Wish {
    Configure(Config),
    AddAccount,
    ChangePassword {
        which: Password,
        current: Secret,
        new: Secret,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Password {
    Main,
    Wipe,
}

#[derive(Default)]
pub(crate) struct Settings {
    form: Option<Form>,
    /// What the last wish has led to.
    notice: Option<&'static str>,
}

struct Form {
    which: Password,
    current: Secret,
    new: NewPassword,
    error: Option<&'static str>,
    fresh: bool,
}

impl Settings {
    pub(crate) fn with_notice(notice: &'static str) -> Settings {
        Settings {
            form: None,
            notice: Some(notice),
        }
    }

    pub(crate) fn refuse(&mut self, error: &'static str) {
        match &mut self.form {
            Some(form) => form.error = Some(error),
            None => self.notice = Some(error),
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        t: &'static Texts,
        who: (&EndpointId, &str, Mode),
        ways: &Ways,
        config: &Config,
        busy: bool,
    ) -> Option<Wish> {
        let mut wish = None;
        page(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_max_width(text_width(ui));
                if self.form.is_some() {
                    wish = self.password_form(ui, t, busy);
                } else {
                    wish = self.overview(ui, t, who, ways, config);
                }
            });
        });
        wish
    }

    fn overview(
        &mut self,
        ui: &mut Ui,
        t: &Texts,
        (id, name, mode): (&EndpointId, &str, Mode),
        ways: &Ways,
        config: &Config,
    ) -> Option<Wish> {
        let muted = theme::colors(ui).muted;
        let mut changed = config.clone();
        let mut wish = None;
        ui.heading(t.settings);
        if let Some(notice) = self.notice {
            ui.colored_label(theme::colors(ui).accent, notice);
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            theme::person(ui, id, 40.0);
            ui.vertical(|ui| {
                ui.label(theme::bold(name).size(19.0));
                let mode = match mode {
                    Mode::Normal => t.mode_normal,
                    Mode::Safe => t.mode_safe,
                    Mode::Secret => t.mode_secret,
                };
                ui.label(theme::small(mode, muted));
            });
        });

        ui.scope(|ui| {
            // The usual outline is too faint for a circle or a small box.
            ui.visuals_mut().widgets.inactive.bg_stroke.color = muted;
            title(ui, t.far.title);
            ways.settings(ui, t, &mut changed);
            title(ui, t.language);
            ui.horizontal(|ui| {
                // Everybody finds the name of the own language.
                for (language, name) in [(Lang::En, "English"), (Lang::Tr, "Türkçe")] {
                    ui.radio_value(&mut changed.language, language, name);
                }
            });
            title(ui, t.theme);
            ui.horizontal(|ui| {
                for (theme, name) in [
                    (Theme::System, t.theme_system),
                    (Theme::Light, t.theme_light),
                    (Theme::Dark, t.theme_dark),
                ] {
                    ui.radio_value(&mut changed.theme, theme, name);
                }
            });
        });

        title(ui, t.passwords);
        ui.horizontal_wrapped(|ui| {
            for (which, label) in [
                (Password::Main, t.change_main),
                (Password::Wipe, t.change_wipe),
            ] {
                if theme::quiet_button(ui, label).clicked() {
                    self.form = Some(Form::new(which));
                }
            }
        });

        title(ui, t.another_account);
        ui.label(RichText::new(t.another_account_text).color(muted));
        if theme::quiet_button(ui, t.new_account).clicked() {
            wish = Some(Wish::AddAccount);
        }
        ui.add_space(24.0);
        if changed != *config {
            wish = Some(Wish::Configure(changed));
        }
        wish
    }

    fn password_form(&mut self, ui: &mut Ui, t: &'static Texts, busy: bool) -> Option<Wish> {
        let form = self.form.as_mut()?;
        let (heading, text) = match form.which {
            Password::Main => (t.change_main, t.change_main_text),
            Password::Wipe => (t.change_wipe, t.wipe_text),
        };
        ui.heading(heading);
        ui.label(RichText::new(text).color(theme::colors(ui).muted));
        ui.add_space(16.0);
        let (mut save, mut cancel) = (false, false);
        ui.add_enabled_ui(!busy, |ui| {
            let wrong = form.error.is_some() && !busy;
            let current = Field {
                secret: true,
                ..field(t.current_password, wrong, FIELD)
            };
            let current = current.show_below_label(ui, &mut form.current);
            focus(&current, std::mem::take(&mut form.fresh));
            ui.add_space(8.0);
            save = form.new.show(ui, t, wrong, entered(ui, &current));
            if let Some(error) = form.error.filter(|_| !busy) {
                ui.colored_label(theme::colors(ui).danger, error);
            }
            ui.add_space(16.0);
            ui.horizontal(|ui| {
                let label = if busy { t.working } else { t.save };
                save |= theme::main_button(ui, label, 130.0).clicked();
                cancel = theme::quiet_button(ui, t.cancel).clicked();
            });
        });
        if cancel {
            forget_typing(ui.ctx());
            *self = Settings::default();
            return None;
        }
        if !save || busy {
            return None;
        }
        form.error = form.check(t).err();
        form.error.is_none().then(|| Wish::ChangePassword {
            which: form.which,
            current: form.current.clone(),
            new: form.new.first.clone(),
        })
    }
}

impl Form {
    fn new(which: Password) -> Form {
        Form {
            which,
            current: Secret::default(),
            new: NewPassword::default(),
            error: None,
            fresh: true,
        }
    }

    fn check(&self, t: &'static Texts) -> Result<(), &'static str> {
        if self.current.is_empty() {
            return Err(t.wrong_password);
        }
        self.new.check(t)?;
        if self.which == Password::Wipe && too_similar(&self.new.first, &self.current) {
            return Err(t.like_main);
        }
        Ok(())
    }
}

fn title(ui: &mut Ui, text: &str) {
    ui.add_space(20.0);
    ui.label(theme::bold(text).size(19.0));
}
