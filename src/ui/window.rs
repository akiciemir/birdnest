use eframe::egui::{Context, Ui, ViewportCommand, Visuals};

use super::{App, Screen};
use crate::{instance, tray};

impl App {
    fn heed_window(&mut self, ctx: &Context) {
        match tray::take_action() {
            Some(tray::Action::Open) => instance::show(ctx),
            Some(tray::Action::Lock) => self.lock(ctx),
            Some(tray::Action::Quit) => {
                self.quitting = true;
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            None => {}
        }
        if !ctx.input(|i| i.viewport().close_requested()) {
            return;
        }
        self.remember_size(ctx);
        // Only an open account receives messages, so nothing else has to stay.
        if !self.quitting && self.screen() == Screen::Open && tray::is_running() {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            ctx.send_viewport_cmd(ViewportCommand::Visible(false));
        }
    }

    fn remember_size(&mut self, ctx: &Context) {
        let window = ctx.input(|i| i.viewport().clone());
        let is_plain = window.maximized != Some(true) && window.minimized != Some(true);
        if let Some(rect) = window.inner_rect.filter(|_| is_plain)
            && matches!(self.screen(), Screen::Open | Screen::Locked)
        {
            self.config.window = rect.size().into();
            // The next window has the usual size then.
            let _ = self.config.save(&self.dir);
        }
    }
}

impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        self.tick(ctx);
        self.heed_window(ctx);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn clear_color(&self, visuals: &Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}
