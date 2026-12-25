use eframe::egui::epaint::PathShape;
use eframe::egui::{
    Button, Color32, Painter, Pos2, Rect, Response, Stroke, StrokeKind, Ui, Vec2, vec2,
};

use super::{HEIGHT, colors};

#[derive(Clone, Copy)]
pub enum Icon {
    Lock,
    Settings,
    More,
}

/// Drawn on a square of 24.
pub fn paint_icon(painter: &Painter, icon: Icon, min: Pos2, size: f32, color: Color32) {
    let scale = size / 24.0;
    let at = |x: f32, y: f32| min + vec2(x, y) * scale;
    let stroke = Stroke::new(1.8 * scale, color);
    let line = |from: (f32, f32), to: (f32, f32)| {
        painter.line_segment([at(from.0, from.1), at(to.0, to.1)], stroke);
    };
    match icon {
        Icon::Lock => {
            let body = Rect::from_min_max(at(5.0, 11.0), at(19.0, 20.0));
            painter.rect_stroke(body, 2.0 * scale, stroke, StrokeKind::Middle);
            let half = (0..=12).map(|i| std::f32::consts::PI * (1.0 + i as f32 / 12.0));
            let bow = half.map(|angle| at(12.0 + 4.0 * angle.cos(), 8.0 + 4.0 * angle.sin()));
            let legs = [at(8.0, 11.0), at(16.0, 11.0)];
            let points = [legs[0]].into_iter().chain(bow).chain([legs[1]]);
            painter.add(PathShape::line(points.collect(), stroke));
        }
        Icon::Settings => {
            line((4.0, 7.0), (14.0, 7.0));
            line((18.0, 7.0), (20.0, 7.0));
            line((4.0, 17.0), (6.0, 17.0));
            line((10.0, 17.0), (20.0, 17.0));
            painter.circle_stroke(at(16.0, 7.0), 2.0 * scale, stroke);
            painter.circle_stroke(at(8.0, 17.0), 2.0 * scale, stroke);
        }
        Icon::More => {
            for y in [6.0, 12.0, 18.0] {
                painter.circle_filled(at(12.0, y), 1.5 * scale, color);
            }
        }
    }
}

/// Square, without an outline until it is used.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str) -> Response {
    const ICON: f32 = 22.0;
    let button = ui.scope(|ui| {
        let muted = colors(ui).muted;
        let widgets = &mut ui.style_mut().visuals.widgets;
        widgets.inactive.bg_stroke = Stroke::NONE;
        let button = ui.add_sized(Vec2::splat(HEIGHT), Button::new(""));
        let corner = button.rect.center() - Vec2::splat(ICON / 2.0);
        paint_icon(ui.painter(), icon, corner, ICON, muted);
        button
    });
    let id = button.inner.id;
    ui.ctx()
        .accesskit_node_builder(id, |node| node.set_label(name));
    button.inner.on_hover_text(name)
}
