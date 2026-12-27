#![windows_subsystem = "windows"]
#[path = "../api.rs"]
mod api;
#[path = "../render.rs"]
mod render;
#[path = "../settings.rs"]
mod settings;
#[path = "../tray.rs"]
mod tray;
use api::{Host, PinMode, Sessions};
use cpui::{App, AppControl, Bitmap, IconName, IconSource, Key, Options, Shortcut, Ui};
use popuphost::{address, document};
use std::{
    net::TcpListener,
    sync::{Arc, LazyLock, Mutex},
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
            if self.prefs.pinned {
                p.pin = PinMode::Fixed;
            }
            let options = Options::new(p.content.title())
                .appearance(self.prefs.appearance())
                .decorations(false)
                .focused(true)
                .icon(p.icon.clone())
                .resizable(true)
                .centered();
            let options = if p.content.remember_size() {
                options.size(self.size.0, self.size.1).min_size(320, 240)
            } else {
                options
                    .size(
                        p.content.width.map_or(self.size.0, |v| v as f32),
                        p.content.height.map_or(self.size.1, |v| v as f32),
                    )
                    .min_size(300, 160)
            };
            app.open_window(window, options);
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
        let was_focused = std::mem::replace(&mut p.was_focused, focused);
        if was_focused && !focused && p.pin == PinMode::AutoClose {
            ui.request_close();
            return;
        }
        if focused {
            if !was_focused {
                filter_escape_repeats(ui);
            }
            let presses = ui
                .input()
                .shortcuts
                .iter()
                .filter(|&&s| s == Shortcut::new(Key::Escape))
                .count();
            for _ in 0..presses {
                match p.pin {
                    PinMode::Topmost => {
                        p.pin = PinMode::Fixed;
                        ui.set_always_on_top(false);
                    }
                    PinMode::Fixed => p.pin = PinMode::AutoClose,
                    PinMode::AutoClose => {
                        ui.request_close();
                        return;
                    }
                }
            }
        }
        let size = ui.window_size();
        if p.content.remember_size()
            && !ui.window_maximized()
            && size.0 >= 320.
            && size.1 >= 240.
            && p.size != Some(size)
        {
            p.size = Some(size);
            if self.prefs.remember {
                self.size = size;
            }
        }
        ui.column().fill().bordered().children(|ui| {
            title_bar(ui, p);
            render::body(ui, &p.content, p.done);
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
            self.save_size();
        }
        true
    }
}
impl Desktop {
    fn save_size(&self) {
        if self.prefs.remember {
            let _ = settings::save_size(&settings::directory(), self.size);
        }
    }
}
// CPUI exposes presses but drops the native auto-repeat flag. Filter only
// repeated Esc messages on this popup's HWND before CPUI receives them.
fn filter_escape_repeats(ui: &Ui<'_>) {
    use cpui::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::{
        Foundation::*,
        UI::{
            Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
            WindowsAndMessaging::{WM_KEYDOWN, WM_NCDESTROY},
        },
    };
    unsafe extern "system" fn filter(
        hwnd: HWND,
        msg: u32,
        key: WPARAM,
        flags: LPARAM,
        id: usize,
        _: usize,
    ) -> LRESULT {
        const ESC: WPARAM = 0x1b;
        if msg == WM_KEYDOWN && key == ESC && flags & (1 << 30) != 0 {
            return 0;
        }
        unsafe {
            if msg == WM_NCDESTROY {
                RemoveWindowSubclass(hwnd, Some(filter), id);
            }
            DefSubclassProc(hwnd, msg, key, flags)
        }
    }
    if let Ok(handle) = ui.window_handle()
        && let RawWindowHandle::Win32(win) = handle.as_raw()
    {
        // Same-thread installation. Reusing the callback/id pair is idempotent.
        unsafe {
            SetWindowSubclass(win.hwnd.get() as HWND, Some(filter), 1, 0);
        }
    }
}

fn tilted_pin(ui: &Ui<'_>) -> IconSource {
    static WHITE: LazyLock<Bitmap> = LazyLock::new(|| {
        Bitmap::from_png(include_bytes!("../../assets/pin-tilted-white.png")).unwrap()
    });
    static BLACK: LazyLock<Bitmap> = LazyLock::new(|| {
        Bitmap::from_png(include_bytes!("../../assets/pin-tilted-black.png")).unwrap()
    });
    let bitmap = if ui.theme().accent_foreground.r > 0.5 {
        &*WHITE
    } else {
        &*BLACK
    };
    bitmap.into()
}

fn title_bar(ui: &mut Ui<'_>, panel: &mut api::Panel) {
    ui.row()
        .w_fill()
        .h(render::TITLE_HEIGHT)
        .pl(16)
        .pr(8)
        .gap(6)
        .items_center()
        .bg_muted()
        .drag_window()
        .children(|ui| {
            ui.image(&panel.icon).size(22, 22);
            ui.text(panel.content.title())
                .text_size(14)
                .w_fill()
                .truncate();
            let (icon, label, next) = match panel.pin {
                PinMode::AutoClose => (IconName::Pin.into(), "失焦关闭 · 点击固定", PinMode::Fixed),
                PinMode::Fixed => (IconName::Pin.into(), "已固定 · 点击置顶", PinMode::Topmost),
                PinMode::Topmost => (
                    tilted_pin(ui),
                    "已置顶 · 点击恢复失焦关闭",
                    PinMode::AutoClose,
                ),
            };
            let pin = ui.button(label).icon(icon).icon_only();
            let pin = if panel.pin == PinMode::AutoClose {
                pin.ghost()
            } else {
                pin.primary()
            };
            if pin.tooltip(label).clicked() {
                panel.pin = next;
                ui.set_always_on_top(next == PinMode::Topmost);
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

    fn test_desktop() -> Desktop {
        let app = Desktop {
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
                content: document::Document::two_panes(popuphost::Create {
                    title: String::new(),
                    source: "Test".into(),
                    icon: None,
                    source_label: String::new(),
                    result_label: String::new(),
                }),
                done: false,
                opened: true,
                pin: PinMode::AutoClose,
                was_focused: false,
                size: None,
            },
        );
        app
    }

    #[test]
    fn escape_steps_down_only_when_focused() {
        let mut app = test_desktop();
        app.sessions
            .lock()
            .unwrap()
            .panels
            .get_mut(&Window::MAIN)
            .unwrap()
            .pin = PinMode::Topmost;
        let mut ctx = Context::new(Theme::light());
        let mut target = Offscreen::new(540., 360., 1.).unwrap();
        for (focused, mode, top, close) in [
            (false, PinMode::Topmost, None, false),
            (true, PinMode::Fixed, Some(false), false),
            (false, PinMode::Fixed, None, false),
            (true, PinMode::AutoClose, None, false),
            (true, PinMode::AutoClose, None, true),
        ] {
            ctx.set_window_focused(focused);
            ctx.input.push_shortcut(Shortcut::new(Key::Escape));
            let frame = ctx.frame(&mut target, &mut app);
            assert_eq!(frame.request_close, close);
            assert_eq!(frame.always_on_top, top);
            assert_eq!(app.sessions.lock().unwrap().panels[&Window::MAIN].pin, mode);
        }
    }

    #[test]
    fn pin_cycles_through_three_modes() {
        let mut app = test_desktop();
        let mut ctx = Context::new(Theme::light());
        let mut target = Offscreen::new(540., 360., 1.).unwrap();
        ctx.set_window_focused(false);
        assert!(!ctx.frame(&mut target, &mut app).request_close);
        for mode in [PinMode::Fixed, PinMode::Topmost, PinMode::AutoClose] {
            ctx.set_window_focused(true);
            ctx.frame(&mut target, &mut app);
            for down in [true, false] {
                ctx.input.pointer = Some((440., 21.));
                ctx.input.pressed = down;
                ctx.input.down = down;
                ctx.input.released = !down;
                let frame = ctx.frame(&mut target, &mut app);
                if !down {
                    assert_eq!(frame.always_on_top, Some(mode == PinMode::Topmost));
                }
            }
            assert_eq!(app.sessions.lock().unwrap().panels[&Window::MAIN].pin, mode);
            ctx.set_window_focused(false);
            assert_eq!(
                ctx.frame(&mut target, &mut app).request_close,
                mode == PinMode::AutoClose
            );
        }
    }
}
