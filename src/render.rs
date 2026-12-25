use crate::document::{Action, Block, Document, Inline, TextBox};
use cpui::Ui;

const ROW_HEIGHT: f32 = 56.;
pub const TITLE_HEIGHT: f32 = 42.;

pub fn body(ui: &mut Ui<'_>, doc: &Document, done: bool) {
    let mut rows = 0;
    let mut total = 0;
    for block in &doc.body {
        match block {
            Block::Text(t) => total += t.weight.unwrap_or(1),
            Block::Row { .. } => rows += 1,
        }
    }
    let space = ui.window_size().1 - TITLE_HEIGHT - 2. - ROW_HEIGHT * rows as f32;
    // Scroll the column only when the individual minimum heights exceed the window.
    ui.scroll().fill().children(|ui| {
        for (key, block) in doc.body.iter().enumerate() {
            ui.key(key, |ui| match block {
                Block::Text(t) => {
                    let height = space * t.weight.unwrap_or(1) as f32 / total as f32;
                    text_box(ui, t, height, done);
                }
                Block::Row { children } => row(ui, doc, children),
            });
        }
    });
}

fn text_box(ui: &mut Ui<'_>, t: &TextBox, height: f32, done: bool) {
    let font = t.font_size.unwrap_or(18);
    let min = font as f32 * 1.5 + if t.label.is_empty() { 24. } else { 48. };
    let pane = ui.column().w_fill().h(height.max(min)).px(18).py(10).gap(6);
    let pane = if t.muted {
        pane.bg_muted()
    } else {
        pane.bg_surface()
    };
    pane.children(|ui| {
        let pending = t.streaming && !done;
        if !t.label.is_empty() {
            ui.row().w_fill().items_center().gap(8).children(|ui| {
                let accent = ui.theme().accent;
                let label = ui.text(&t.label).text_size(13);
                if t.muted {
                    label.muted().truncate();
                } else {
                    label.text_color(accent).truncate();
                }
                if pending {
                    ui.text("···").muted();
                }
            });
        }
        let area = ui.scroll().fill();
        let area = if t.follow.unwrap_or(t.streaming) {
            area.stick_to_end()
        } else {
            area
        };
        area.children(|ui| {
            if pending && t.label.is_empty() && t.text.is_empty() {
                ui.text("···").muted();
            }
            let text = ui.text(&t.text).w_fill().text_size(font);
            if t.selectable.unwrap_or(true) {
                text.selectable();
            } else {
                drop(text);
            }
            if let Some(error) = &t.error {
                ui.text(error).w_fill().selectable();
            }
        });
    });
}

fn row(ui: &mut Ui<'_>, doc: &Document, items: &[Inline]) {
    ui.row()
        .w_fill()
        .min_h(ROW_HEIGHT)
        .px(18)
        .py(10)
        .gap(8)
        .items_center()
        .flex_wrap()
        .bg_surface()
        .children(|ui| {
            for item in items {
                match item {
                    Inline::Spacer => ui.spacer(),
                    Inline::Button {
                        label,
                        primary,
                        action,
                        target,
                    } => {
                        let button = ui.button(label);
                        let button = if label.chars().count() <= 3 {
                            button.w(80)
                        } else {
                            button
                        };
                        let button = if *primary {
                            button.primary()
                        } else {
                            button.outline()
                        };
                        if button.clicked() {
                            match action {
                                Action::Close => ui.request_close(),
                                Action::Copy => {
                                    if let Some(t) = target.as_deref().and_then(|id| doc.text(id)) {
                                        ui.copy_text(&t.text)
                                    }
                                }
                            }
                        }
                    }
                }
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn buttons_copy_current_text_and_close() {
        struct Example(Document);
        impl cpui::App for Example {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                ui.column().fill().bordered().children(|ui| {
                    ui.row().w_fill().h(TITLE_HEIGHT).children(|_| {});
                    body(ui, &self.0, true);
                });
            }
        }
        let mut app =
            Example(serde_json::from_str(include_str!("../examples/render.json")).unwrap());
        let mut ctx = cpui::Context::new(cpui::Theme::light());
        let mut target = cpui::Offscreen::new(460., 312., 1.).unwrap();
        ctx.frame(&mut target, &mut app);
        app.0.text_mut("result").unwrap().text = "updated".into();
        let mut click = |x| {
            ctx.input.pointer = Some((x, 280.));
            ctx.input.down = true;
            ctx.input.pressed = true;
            ctx.frame(&mut target, &mut app);
            ctx.input.down = false;
            ctx.input.released = true;
            ctx.frame(&mut target, &mut app)
        };
        assert_eq!(click(312.).clipboard.as_deref(), Some("updated"));
        assert!(click(400.).request_close);
    }
}
