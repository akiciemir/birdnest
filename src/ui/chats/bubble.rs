use eframe::egui::accesskit::Role;
use eframe::egui::{
    Color32, CornerRadius, FontId, Rect, Response, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2,
    vec2,
};

use super::{focus_outline, is_readable};
use crate::chat::{Message, State};
use crate::i18n::Texts;
use crate::ui::form::text_width;
use crate::ui::theme;

const BUBBLE: f32 = 440.0;

/// `opened` is the text of a `once` message being read, and the seconds it has left.
pub(super) fn bubble(
    ui: &mut Ui,
    t: &Texts,
    message: &Message,
    clock: &str,
    opened: Option<(&str, u64)>,
) -> Response {
    const SIDE: f32 = 14.0;
    const ABOVE: f32 = 8.0;
    const BELOW: f32 = 7.0;
    const GAP: f32 = 14.0;
    let colors = theme::colors(ui);
    let state = message.state;
    let mine = matches!(state, State::Waiting | State::Delivered);
    let (fill, edge, note_color, note) = match state {
        State::Waiting => (Color32::TRANSPARENT, colors.wait, colors.wait, t.waiting),
        State::Delivered => (colors.mine, colors.mine, colors.text, t.delivered),
        State::Received | State::Unreadable => (colors.theirs, colors.theirs, colors.muted, ""),
    };
    let (text, color) = match opened {
        Some((text, _)) => (text, colors.text),
        None if message.once && state == State::Received => (t.secret_covered, colors.muted),
        None if is_readable(message) => (message.text.as_str(), colors.text),
        None => (t.unreadable, colors.muted),
    };
    let left = opened.map(|(_, left)| t.disappears.replace("{n}", &left.to_string()));
    let note = left.as_deref().unwrap_or(note);
    let note = format!("{clock} {note}").trim().to_owned();
    let label = format!("{text}\n{note}");

    let room = text_width(ui).min(BUBBLE) - 2.0 * SIDE;
    let painter = ui.painter();
    let body = painter.layout(text.to_owned(), FontId::proportional(17.0), color, room);
    let note = painter.layout_no_wrap(note, FontId::proportional(14.0), note_color);
    // The time sits beside the last line if there is room, else below it.
    let last = body.rows.last().map_or(0.0, |row| row.rect().width());
    let together = last + GAP + note.size().x;
    let (width, below) = if together <= room {
        (body.size().x.max(together), 0.0)
    } else {
        (body.size().x.max(note.size().x), note.size().y)
    };
    let size = vec2(width + 2.0 * SIDE, body.size().y + below + ABOVE + BELOW);

    let row = vec2(ui.available_width(), size.y);
    let (row, _) = ui.allocate_exact_size(row, Sense::hover());
    let left = if mine {
        row.right() - size.x
    } else {
        row.left()
    };
    let rect = Rect::from_min_size(pos2(left, row.top()), size);
    let response = ui.interact(rect, ui.scope_id().with(message.id), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let (near, far) = (4, 16);
    let corners = CornerRadius {
        nw: far,
        ne: far,
        sw: if mine { far } else { near },
        se: if mine { near } else { far },
    };
    let mut outline = Stroke::new(1.5, edge);
    if response.has_focus() {
        outline = focus_outline(ui, &response);
    }
    let painter = ui.painter();
    painter.rect(rect, corners, fill, outline, StrokeKind::Inside);
    painter.galley(rect.min + vec2(SIDE, ABOVE), body, color);
    let corner = rect.max - vec2(SIDE, BELOW) - note.size();
    painter.galley(corner, note, note_color);
    response
}
