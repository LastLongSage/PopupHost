#![windows_subsystem = "windows"]
#[path = "../api.rs"]
mod api;
#[path = "../settings.rs"]
mod settings;
#[path = "../tray.rs"]
mod tray;
use api::{Host, Sessions};
use cpui::{App, AppControl, IconName, Options, Ui};
use popuphost::address;
use std::{
    net::TcpListener,
    sync::{Arc, Mutex},
};

struct Desktop {
    access: api::Access,
    tray: Option<tray::Tray>,
    show_settings: bool,
    prefs: settings::Preferences,
    editor: Option<settings::Editor>,
    listener: Option<TcpListener>,
    sessions: Arc<Mutex<Sessions>>,
    size: (f32, f32),
}

impl App for Desktop {
    fn update(&mut self, app: &mut AppControl<'_>) {
        if let Some(listener) = self.listener.take() {
            self.tray = tray::Tray::new(app.waker());
            self.show_settings |= self.tray.is_none();
            let host = Host(self.sessions.clone(), app.waker());
            let access = self.access.clone();
            std::thread::spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                if runtime
                    .block_on(api::serve(listener, host, access))
                    .is_err()
                {
                    std::process::exit(1)
                }
            });
        }
        match tray::next() {
            Some(tray::Event::Quit) => {
                self.save_size();
                self.tray.take();
                app.quit();
                return;
            }
            Some(tray::Event::Settings) => self.show_settings = true,
            None => {}
        }
        if std::mem::take(&mut self.show_settings) {
            self.editor
                .get_or_insert_with(|| settings::Editor::new(&self.prefs));
            app.open_window(
                settings::window(),
                Options::new("PopupHost 设置")
                    .appearance(self.prefs.appearance())
                    .icon(cpui::Bitmap::from_png(popuphost::default_icon()).unwrap())
                    .size(540, 610)
                    .min_size(430, 380)
                    .centered(),
            );
        }
        self.sessions.lock().unwrap().panels.retain(|&window, p| {
            if p.opened {
                return app.windows().contains(&window);
            }
            p.opened = true;
            p.pinned = self.prefs.pinned;
            app.open_window(
                window,
                Options::new("PopupHost")
                    .appearance(self.prefs.appearance())
                    .decorations(false)
                    .focused(true)
                    .icon(p.icon.clone())
                    .size(self.size.0, self.size.1)
                    .min_size(320, 240)
                    .resizable(true)
                    .centered(),
            );
            app.focus_window(window);
            true
        });
    }

    fn ui(&mut self, ui: &mut Ui<'_>) {
        if ui.window() == settings::window() {
            if let Some(editor) = self.editor.as_mut()
                && editor.ui(ui, &mut self.prefs, &self.access)
            {
                if !self.prefs.remember || !editor.was_remembering {
                    self.size = self.prefs.initial_size();
                }
                ui.waker().wake();
            }
            return;
        }
        let mut sessions = self.sessions.lock().unwrap();
        let Some(p) = sessions.panels.get_mut(&ui.window()) else {
            return;
        };
        // CPUI renders once before showing the native window. Only a true
        // focused -> unfocused transition should dismiss an unpinned popup.
        let focused = ui.window_focused();
        let lost_focus = std::mem::replace(&mut p.was_focused, focused) && !focused;
        if lost_focus && !p.pinned {
            ui.request_close();
            return;
        }
        let size = ui.window_size();
        if !ui.window_maximized() && size.0 >= 320. && size.1 >= 240. && p.size != Some(size) {
            p.size = Some(size);
            if self.prefs.remember {
                self.size = size;
            }
        }
        ui.column().fill().bordered().children(|ui| {
            title_bar(ui, p);
            ui.column()
                .w_fill()
                .h(((size.1 - 42.) * self.prefs.split as f32 / 100.)
                    .clamp(76., (size.1 - 128.).max(76.)))
                .bg_muted()
                .px(18)
                .py(10)
                .gap(4)
                .children(|ui| {
                    ui.text(&p.content.source_label)
                        .text_size(13)
                        .muted()
                        .truncate();
                    ui.scroll().fill().children(|ui| {
                        ui.text(&p.content.source)
                            .w_fill()
                            .text_size(self.prefs.top_font)
                            .selectable();
                    });
                });
            ui.column()
                .fill()
                .bg_surface()
                .px(18)
                .py(14)
                .gap(8)
                .children(|ui| {
                    ui.row().w_fill().items_center().gap(8).children(|ui| {
                        let accent = ui.theme().accent;
                        ui.text(&p.content.result_label)
                            .text_size(13)
                            .text_color(accent);
                        if !p.done {
                            ui.text("···").muted();
                        }
                    });
                    ui.scroll().fill().stick_to_end().children(|ui| {
                        if !p.result.is_empty() {
                            ui.text(&p.result)
                                .w_fill()
                                .text_size(self.prefs.bottom_font)
                                .selectable();
                        }
                        if let Some(error) = &p.error {
                            ui.text(error).w_fill().selectable();
                        }
                    });
                });
        });
    }
    fn close_requested(&mut self, window: cpui::Window) -> bool {
        if window == settings::window() {
            self.editor = None;
            return true;
        }
        if !self.prefs.remember {
            return true;
        }
        if let Some(size) = self
            .sessions
            .lock()
            .unwrap()
            .panels
            .get(&window)
            .and_then(|p| p.size)
        {
            self.size = size;
        }
        self.save_size();
        true
    }
}
impl Desktop {
    fn save_size(&self) {
        if self.prefs.remember {
            let _ = settings::write_json(&settings::directory().join("size.json"), &self.size);
        }
    }
}
fn title_bar(ui: &mut Ui<'_>, panel: &mut api::Panel) {
    ui.row()
        .w_fill()
        .h(42)
        .pl(16)
        .pr(8)
        .gap(6)
        .items_center()
        .bg_muted()
        .drag_window()
        .children(|ui| {
            ui.image(&panel.icon).size(22, 22);
            ui.text("PopupHost").text_size(14);
            ui.spacer();
            let label = if panel.pinned {
                "取消固定"
            } else {
                "固定"
            };
            let pin = ui.button(label).icon(IconName::Pin).icon_only();
            let pin = if panel.pinned {
                pin.primary()
            } else {
                pin.ghost()
            };
            if pin.tooltip(label).clicked() {
                panel.pinned = !panel.pinned;
            }
            if ui
                .button("最小化")
                .icon(IconName::Minus)
                .icon_only()
                .ghost()
                .tooltip("最小化")
                .clicked()
            {
                ui.minimize_window();
            }
            if ui
                .button("关闭")
                .icon(IconName::Close)
                .icon_only()
                .ghost()
                .tooltip("关闭")
                .clicked()
            {
                ui.request_close();
            }
        });
}

fn main() -> Result<(), cpui::Error> {
    let show_settings = !std::env::args().any(|a| a == "--background");
    let Ok(listener) = TcpListener::bind(address()) else {
        if show_settings {
            tray::activate_existing();
        }
        return Ok(());
    };
    let prefs = settings::Preferences::load();
    let access = api::Access::default();
    if access.rotate().is_err() {
        return Ok(());
    }
    let size = prefs.initial_size();
    cpui::run_in_background(
        Options::new("PopupHost").appearance(prefs.appearance()),
        Desktop {
            access,
            prefs,
            editor: None,
            show_settings,
            tray: None,
            listener: Some(listener),
            sessions: Default::default(),
            size,
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use cpui::{Context, Offscreen, Theme, Window};

    #[test]
    fn pin_toggle_controls_blur_only() {
        let mut app = Desktop {
            access: Default::default(),
            tray: None,
            show_settings: false,
            prefs: Default::default(),
            editor: None,
            listener: None,
            sessions: Default::default(),
            size: (540., 360.),
        };
        app.sessions.lock().unwrap().panels.insert(
            Window::MAIN,
            api::Panel {
                icon: cpui::Bitmap::from_png(popuphost::default_icon()).unwrap(),
                content: popuphost::Create {
                    source: "Test".into(),
                    icon: None,
                    source_label: String::new(),
                    result_label: String::new(),
                },
                result: String::new(),
                error: None,
                done: false,
                opened: true,
                pinned: false,
                was_focused: false,
                size: None,
            },
        );
        let mut ctx = Context::new(Theme::light());
        let mut target = Offscreen::new(540., 360., 1.).unwrap();
        ctx.set_window_focused(false);
        assert!(!ctx.frame(&mut target, &mut app).request_close);
        for pinned in [true, false] {
            ctx.set_window_focused(true);
            ctx.frame(&mut target, &mut app);
            for down in [true, false] {
                ctx.input.pointer = Some((440., 21.));
                ctx.input.pressed = down;
                ctx.input.down = down;
                ctx.input.released = !down;
                ctx.frame(&mut target, &mut app);
            }
            assert_eq!(
                app.sessions.lock().unwrap().panels[&Window::MAIN].pinned,
                pinned
            );
            ctx.set_window_focused(false);
            assert_eq!(ctx.frame(&mut target, &mut app).request_close, !pinned);
        }
    }
}
