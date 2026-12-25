mod egg;
mod field;
mod icon;

use std::sync::Arc;

use eframe::egui::text::{LayoutJob, TextWrapping};
use eframe::egui::{
    Align, Button, Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId,
    Galley, Layout, Rect, Response, RichText, Stroke, Style, TextStyle, ThemePreference, Ui,
    UiBuilder, Vec2, Visuals, vec2,
};

use crate::config::Theme;

pub use egg::{egg, egg_size, paint_person, person};
pub use field::Field;
pub use icon::{Icon, icon_button, paint_icon};

pub struct Colors {
    pub bg: Color32,
    pub list: Color32,
    pub field: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub danger: Color32,
    pub row: Color32,
    pub mine: Color32,
    pub theirs: Color32,
    pub wait: Color32,
}

static DARK: Colors = Colors {
    bg: Color32::from_rgb(0x16, 0x24, 0x2b),
    list: Color32::from_rgb(0x1b, 0x2c, 0x34),
    field: Color32::from_rgb(0x24, 0x38, 0x42),
    line: Color32::from_rgb(0x2f, 0x48, 0x53),
    text: Color32::from_rgb(0xe8, 0xef, 0xef),
    muted: Color32::from_rgb(0x9d, 0xb2, 0xb7),
    accent: Color32::from_rgb(0x6c, 0xc6, 0xcf),
    on_accent: Color32::from_rgb(0x0e, 0x20, 0x24),
    danger: Color32::from_rgb(0xee, 0x9c, 0x8a),
    row: Color32::from_rgb(0x26, 0x40, 0x49),
    mine: Color32::from_rgb(0x2a, 0x55, 0x60),
    theirs: Color32::from_rgb(0x22, 0x36, 0x3f),
    wait: Color32::from_rgb(0xe3, 0xbc, 0x6a),
};

static LIGHT: Colors = Colors {
    bg: Color32::from_rgb(0xf2, 0xf6, 0xf5),
    list: Color32::from_rgb(0xe3, 0xeb, 0xea),
    field: Color32::from_rgb(0xff, 0xff, 0xff),
    line: Color32::from_rgb(0xbf, 0xd0, 0xcf),
    text: Color32::from_rgb(0x16, 0x24, 0x2b),
    muted: Color32::from_rgb(0x4b, 0x61, 0x66),
    accent: Color32::from_rgb(0x14, 0x70, 0x7f),
    on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
    danger: Color32::from_rgb(0xa3, 0x3a, 0x26),
    row: Color32::from_rgb(0xcd, 0xdd, 0xdc),
    mine: Color32::from_rgb(0xc4, 0xe2, 0xe4),
    theirs: Color32::from_rgb(0xff, 0xff, 0xff),
    wait: Color32::from_rgb(0x76, 0x53, 0x00),
};

const BODY: f32 = 17.0;
pub const HEIGHT: f32 = 44.0;

pub fn colors(ui: &Ui) -> &'static Colors {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

/// Takes effect with the next pass.
pub fn install(ctx: &Context, theme: Theme) {
    ctx.set_theme(match theme {
        Theme::System => ThemePreference::System,
        Theme::Light => ThemePreference::Light,
        Theme::Dark => ThemePreference::Dark,
    });
    ctx.set_fonts(fonts());
    ctx.style_mut_of(eframe::egui::Theme::Dark, |s| style(s, &DARK));
    ctx.style_mut_of(eframe::egui::Theme::Light, |s| style(s, &LIGHT));
}

fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let regular = include_bytes!("../../../assets/fonts/AlegreyaSans-Regular.ttf");
    let bold = include_bytes!("../../../assets/fonts/AlegreyaSans-Bold.ttf");
    for (name, bytes) in [("regular", &regular[..]), ("bold", &bold[..])] {
        let data = FontData::from_static(bytes);
        fonts.font_data.insert(name.into(), data.into());
    }
    // egui's own fonts stay behind ours for what they lack.
    let others = fonts.families[&FontFamily::Proportional].clone();
    for (family, name) in [
        (FontFamily::Proportional, "regular"),
        (bold_family(), "bold"),
    ] {
        let mut names = vec![name.to_owned()];
        names.extend(others.iter().cloned());
        fonts.families.insert(family, names);
    }
    fonts
}

fn style(style: &mut Style, colors: &Colors) {
    style.text_styles.extend([
        (TextStyle::Body, FontId::proportional(BODY)),
        (TextStyle::Button, FontId::new(BODY, bold_family())),
        (TextStyle::Heading, FontId::new(30.0, bold_family())),
        (TextStyle::Small, FontId::proportional(15.0)),
        (TextStyle::Monospace, FontId::monospace(BODY)),
    ]);
    style.spacing.item_spacing = vec2(12.0, 8.0);
    style.spacing.button_padding = vec2(20.0, 8.0);
    style.spacing.icon_width = 20.0;
    style.spacing.icon_width_inner = 10.0;
    // The recovery words must not end up in the clipboard.
    style.interaction.selectable_labels = false;

    let mut visuals = if style.visuals.dark_mode {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.panel_fill = colors.bg;
    visuals.window_fill = colors.bg;
    visuals.window_stroke = Stroke::new(1.0, colors.line);
    visuals.extreme_bg_color = colors.field;
    visuals.text_edit_bg_color = Some(colors.field);
    visuals.weak_text_color = Some(colors.muted);
    visuals.selection.bg_fill = colors.row;
    visuals.selection.stroke = Stroke::new(2.0, colors.accent);
    let widgets = &mut visuals.widgets;
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, colors.text);
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, colors.line);
    for (state, fill, outline) in [
        (&mut widgets.inactive, Color32::TRANSPARENT, colors.line),
        (&mut widgets.hovered, colors.row, colors.line),
        // Also what has the keyboard focus.
        (&mut widgets.active, colors.row, colors.accent),
    ] {
        state.weak_bg_fill = fill;
        state.bg_fill = colors.field;
        state.bg_stroke = Stroke::new(1.0, outline);
        state.fg_stroke = Stroke::new(1.5, colors.text);
        state.corner_radius = CornerRadius::same(8);
        state.expansion = 0.0;
    }
    visuals.widgets.active.bg_stroke.width = 2.0;
    style.visuals = visuals;
}

pub fn bold(text: &str) -> RichText {
    RichText::new(text).family(bold_family())
}

pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, bold_family())
}

/// One line that ends with "…" where the room ends.
pub fn line(ui: &Ui, text: String, font: FontId, color: Color32, width: f32) -> Arc<Galley> {
    let mut job = LayoutJob::simple_singleline(text, font, color);
    job.wrap = TextWrapping::truncate_at_width(width);
    ui.painter().layout_job(job)
}

/// Returns whether it was chosen.
pub fn menu_item(ui: &mut Ui, label: &str) -> bool {
    ui.spacing_mut().button_padding = vec2(14.0, 9.0);
    let item = ui.button(RichText::new(label).text_style(TextStyle::Body));
    if item.clicked() {
        // Only a mouse click closes it by itself.
        ui.close();
    }
    item.clicked()
}

pub fn quiet_button(ui: &mut Ui, label: &str) -> Response {
    ui.add(Button::new(bold(label)).min_size(vec2(0.0, HEIGHT)))
}

/// The one thing to do next on a screen.
pub fn main_button(ui: &mut Ui, label: &str, width: f32) -> Response {
    let colors = colors(ui);
    ui.scope(|ui| {
        let widgets = &mut ui.style_mut().visuals.widgets;
        for (state, outline) in [
            (&mut widgets.inactive, colors.accent),
            (&mut widgets.hovered, colors.text),
            (&mut widgets.active, colors.text),
        ] {
            state.weak_bg_fill = colors.accent;
            state.fg_stroke.color = colors.on_accent;
            state.bg_stroke.color = outline;
        }
        ui.add(Button::new(bold(label)).min_size(vec2(width, HEIGHT)))
    })
    .inner
}

pub fn small(text: &str, color: Color32) -> RichText {
    RichText::new(text).small().color(color)
}

/// Room for a column of this size in the middle.
pub fn centered(ui: &mut Ui, size: Vec2, add: impl FnOnce(&mut Ui)) {
    column(ui, size, |ui| {
        ui.vertical_centered(add);
    });
}

/// The same with everything at the left edge of the column.
pub fn column(ui: &mut Ui, size: Vec2, add: impl FnOnce(&mut Ui)) {
    let rect = Rect::from_center_size(ui.max_rect().center(), size);
    let place = UiBuilder::new()
        .max_rect(rect)
        .layout(Layout::top_down(Align::Min));
    ui.scope_builder(place, add);
}
