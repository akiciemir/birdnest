use eframe::egui::{
    Id, Key, KeyboardShortcut, Margin, Modifiers, Response, RichText, TextEdit, TextStyle, Ui, vec2,
};

use super::{HEIGHT, colors};

pub struct Field<'a> {
    pub label: &'a str,
    pub secret: bool,
    pub wrong: bool,
    pub width: f32,
}

impl Field<'_> {
    /// Shows the label inside while it is empty.
    pub fn show(&self, ui: &mut Ui, text: &mut String) -> Response {
        let hint = RichText::new(self.label).text_style(TextStyle::Body);
        self.add(ui, self.id(), TextEdit::singleline(text).hint_text(hint))
    }

    pub fn show_below_label(&self, ui: &mut Ui, text: &mut String) -> Response {
        ui.label(self.label);
        self.add(ui, self.id(), TextEdit::singleline(text))
    }

    /// The one that egui makes changes when something appears above, and with it goes the
    /// focus. No screen has two fields with the same label.
    fn id(&self) -> Id {
        Id::unique(("field", self.label))
    }

    /// Grows with the text. Enter is left to the caller, Shift+Enter starts a new line.
    pub fn show_message(&self, ui: &mut Ui, id: Id, text: &mut String) -> Response {
        let new_line = KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter);
        let hint = RichText::new(self.label).text_style(TextStyle::Body);
        let edit = TextEdit::multiline(text).desired_rows(1).hint_text(hint);
        self.add(ui, id, edit.return_key(new_line))
    }

    pub fn show_tall(&self, ui: &mut Ui, text: &mut String) -> Response {
        ui.label(self.label);
        self.add(ui, self.id(), TextEdit::multiline(text).desired_rows(5))
    }

    fn add(&self, ui: &mut Ui, id: Id, edit: TextEdit<'_>) -> Response {
        let danger = colors(ui).danger;
        let field = ui.scope(|ui| {
            if self.wrong {
                let widgets = &mut ui.style_mut().visuals.widgets;
                widgets.inactive.bg_stroke.color = danger;
                widgets.hovered.bg_stroke.color = danger;
            }
            // The dots of our own font are hard to see.
            let font = if self.secret {
                TextStyle::Monospace
            } else {
                TextStyle::Body
            };
            ui.add(
                edit.id(id)
                    .password(self.secret)
                    .font(font)
                    .desired_width(self.width)
                    .min_size(vec2(0.0, HEIGHT))
                    .margin(Margin::symmetric(14, 11)),
            )
        });
        let id = field.inner.id;
        ui.ctx()
            .accesskit_node_builder(id, |node| node.set_label(self.label));
        field.inner
    }
}
