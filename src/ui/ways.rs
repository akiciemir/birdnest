use std::collections::HashMap;

use eframe::egui::{RichText, Ui};

use crate::config::Config;
use crate::i18n::Texts;
use crate::net::{NetOptions, Way, WayState};
use crate::store::Mode;
use crate::ui::theme;

/// What the screens know of the ways besides the local network.
pub(crate) struct Ways {
    /// Everything this computer can do, whether it is used or not.
    all: NetOptions,
    mode: Mode,
    states: HashMap<Way, WayState>,
}

impl Ways {
    pub(crate) fn new(all: NetOptions, mode: Mode) -> Ways {
        Ways {
            all,
            mode,
            states: HashMap::new(),
        }
    }

    pub(crate) fn heard(&mut self, way: Way, state: WayState) {
        self.states.insert(way, state);
    }

    fn has(&self, way: Way) -> bool {
        self.all.far.iter().any(|(one, _)| *one == way)
    }

    fn is_wanted(&self, way: Way, config: &Config) -> bool {
        match way {
            Way::Tor => config.tor || self.mode == Mode::Secret,
            Way::Bluetooth => config.bluetooth && self.mode != Mode::Secret,
        }
    }

    /// For a new start of the network.
    pub(crate) fn options(&mut self, config: &Config) -> NetOptions {
        self.states.clear();
        let mut options = self.all.clone();
        options.far.retain(|(way, _)| self.is_wanted(*way, config));
        options
    }

    /// Only what keeps messages from people far away. All is well without a text.
    pub(crate) fn show(&self, ui: &mut Ui, t: &Texts) {
        let colors = theme::colors(ui);
        let (text, color) = match self.states.get(&Way::Tor) {
            Some(WayState::Starting(percent)) => {
                let text = t.far.starting.replace("{n}", &percent.to_string());
                (text, colors.muted)
            }
            Some(WayState::Failed) => (t.far.failed.into(), colors.wait),
            _ if self.mode == Mode::Secret && !self.has(Way::Tor) => {
                (t.far.tor_missing.into(), colors.wait)
            }
            Some(WayState::Ready) | None => return,
        };
        ui.label(theme::small(&text, color));
    }

    pub(crate) fn settings(&self, ui: &mut Ui, t: &Texts, config: &mut Config) {
        let muted = theme::colors(ui).muted;
        if self.mode == Mode::Secret {
            ui.label(RichText::new(t.far.tor_always).color(muted));
            return;
        }
        for (way, on, label, text, missing) in [
            (
                Way::Tor,
                &mut config.tor,
                t.far.tor,
                t.far.tor_text,
                t.far.tor_missing,
            ),
            (
                Way::Bluetooth,
                &mut config.bluetooth,
                t.far.bluetooth,
                t.far.bluetooth_text,
                t.far.bluetooth_missing,
            ),
        ] {
            let has = self.has(way);
            ui.add_enabled_ui(has, |ui| ui.checkbox(on, theme::bold(label)));
            let text = if has { text } else { missing };
            ui.label(RichText::new(text).color(muted));
            ui.add_space(6.0);
        }
    }
}
