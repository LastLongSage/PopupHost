use cpui::{Ui, Window};
use popuphost::state_dir;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

use crate::api::Access;

// A deployed host configuration opts in to storing preferences next to the executable.
// The API token remains in the per-user state directory.
pub fn directory() -> std::path::PathBuf {
    if std::env::var_os("POPUPHOST_HOME").is_none()
        && let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
        && (dir.join("popuphost.toml").is_file() || dir.join("settings.json").is_file())
    {
        return dir.to_owned();
    }
    state_dir()
}
#[derive(Serialize, Deserialize, Copy, Clone, Default, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

pub fn window() -> Window {
    Window::named("popuphost.settings")
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Preferences {
    theme: Theme,
    pub pinned: bool,
    pub remember: bool,
    pub width: u32,
    pub height: u32,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            pinned: false,
            remember: true,
            width: 540,
            height: 360,
        }
    }
}

fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_added_extension("tmp");
    fs::write(&tmp, bytes)?;
    fs::rename(tmp, path)
}

fn decode_size(bytes: &[u8]) -> Option<(f32, f32)> {
    if bytes.len() != 12 || !bytes.starts_with(b"PHS1") {
        return None;
    }
    Some((
        f32::from_le_bytes(bytes[4..8].try_into().ok()?),
        f32::from_le_bytes(bytes[8..].try_into().ok()?),
    ))
}

pub fn save_size(dir: &Path, (w, h): (f32, f32)) -> io::Result<()> {
    let bytes = [*b"PHS1", w.to_le_bytes(), h.to_le_bytes()].concat();
    write_atomic(&dir.join("popuphost.state"), &bytes)
}

impl Preferences {
    fn save(&self) -> io::Result<()> {
        let data = toml::to_string_pretty(self).map_err(io::Error::other)?;
        write_atomic(&directory().join("popuphost.toml"), data.as_bytes())
    }

    pub fn appearance(&self) -> cpui::Appearance {
        match self.theme {
            Theme::System => cpui::Appearance::System,
            Theme::Light => cpui::Appearance::Light,
            Theme::Dark => cpui::Appearance::Dark,
        }
    }
    pub fn load() -> Self {
        let dir = directory();
        let mut p: Self = match fs::read_to_string(dir.join("popuphost.toml")) {
            Ok(data) => toml::from_str(data.trim_start_matches('\u{feff}')).unwrap_or_default(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::read(dir.join("settings.json"))
                .ok()
                .and_then(|data| serde_json::from_slice(&data).ok())
                .unwrap_or_default(),
            Err(_) => Self::default(),
        };
        p.width = p.width.clamp(320, 1600);
        p.height = p.height.clamp(240, 1200);
        p
    }
    pub fn initial_size(&self) -> (f32, f32) {
        self.size_from(&directory())
    }
    fn size_from(&self, dir: &Path) -> (f32, f32) {
        let fallback = (self.width as f32, self.height as f32);
        if !self.remember {
            return fallback;
        }
        match fs::read(dir.join("popuphost.state")) {
            Ok(bytes) => decode_size(&bytes),
            Err(e) if e.kind() == io::ErrorKind::NotFound => fs::read(dir.join("size.json"))
                .ok()
                .and_then(|b| serde_json::from_slice(&b).ok()),
            Err(_) => None,
        }
        .filter(|&(w, h)| (320.0..=8192.0).contains(&w) && (240.0..=8192.0).contains(&h))
        .unwrap_or(fallback)
    }
    fn behavior(&mut self, ui: &mut Ui<'_>) {
        ui.heading("窗口");
        ui.switch(&mut self.pinned, "新弹窗默认固定");
        ui.switch(&mut self.remember, "记住上次调整的窗口大小");
        if !self.remember {
            slider(ui, "初始宽度", &mut self.width, 320..=1600, "px");
            slider(ui, "初始高度", &mut self.height, 240..=1200, "px");
        }
        ui.text(
            "每次请求都打开新窗口。点击图钉依次切换：失焦关闭 → 固定 → 固定并置顶 → 失焦关闭。",
        )
        .w_fill()
        .muted();
    }
    fn form(&mut self, ui: &mut Ui<'_>) {
        ui.heading("主题");
        ui.segmented(&mut self.theme).w_fill().children(|g| {
            g.item(Theme::System, "跟随系统");
            g.item(Theme::Light, "浅色");
            g.item(Theme::Dark, "深色");
        });
    }
}

fn slider(
    ui: &mut Ui<'_>,
    name: &str,
    value: &mut u32,
    range: std::ops::RangeInclusive<u32>,
    unit: &str,
) {
    ui.row().w_fill().items_center().gap(12).children(|ui| {
        ui.text(name).w(80);
        ui.slider(value, range).w_fill();
        ui.text(format!("{value} {unit}")).w(64).muted();
    });
}

#[derive(Default)]
pub struct Editor {
    tab: u8,
    pub was_remembering: bool,
    confirming: bool,
    pub draft: Preferences,
    message: String,
}

impl Editor {
    pub fn new(p: &Preferences) -> Self {
        Self {
            draft: p.clone(),
            was_remembering: p.remember,
            ..Default::default()
        }
    }
    fn service(&mut self, ui: &mut Ui<'_>, access: &Access) {
        ui.heading("本机 HTTP API");
        let url = format!("http://{}/v1", popuphost::address());
        ui.row().w_fill().items_center().children(|ui| {
            ui.text(&url).selectable();
            ui.spacer();
            if ui.button("复制地址").clicked() {
                ui.copy_text(&url);
                self.message = "已复制地址".into();
            }
        });
        ui.heading("Bearer Token");
        ui.text("仅监听本机。所有客户端共享一个令牌，服务每次启动时自动更新。")
            .w_fill()
            .muted();
        ui.row().gap(10).children(|ui| {
            if ui.button("复制令牌").clicked() {
                ui.copy_text(access.token());
                self.message = "已复制令牌".into();
            }
            if ui.button("重置令牌…").outline().clicked() {
                self.confirming = true;
            }
        });
        if self.confirming {
            ui.text("重置立即生效，旧令牌将失效，正在接收的内容可能中断。")
                .w_fill();
            ui.row().gap(10).children(|ui| {
                if ui.button("返回").clicked() {
                    self.confirming = false;
                }
                if ui.button("确认重置").clicked() {
                    self.message = match access.rotate() {
                        Ok(()) => "令牌已重置".into(),
                        Err(_) => "重置失败，请检查目录权限".into(),
                    };
                    self.confirming = false;
                }
            });
        }
    }
    pub fn ui(&mut self, ui: &mut Ui<'_>, active: &mut Preferences, access: &Access) -> bool {
        let mut saved = false;
        ui.column().fill().children(|ui| {
            ui.row()
                .w_fill()
                .px(22)
                .py(16)
                .items_center()
                .gap(10)
                .children(|ui| {
                    ui.title("PopupHost");
                    ui.spacer();
                    ui.text(popuphost::address()).muted().text_size(13);
                });
            ui.row().w_fill().px(20).children(|ui| {
                if ui
                    .tabs(
                        &mut self.tab,
                        &[(0, "外观"), (1, "窗口行为"), (2, "接口与认证")],
                    )
                    .changed()
                {
                    self.message.clear();
                    self.confirming = false;
                }
            });
            ui.scroll().fill().children(|ui| {
                ui.column()
                    .w_fill()
                    .px(24)
                    .py(12)
                    .gap(14)
                    .children(|ui| match self.tab {
                        0 => self.draft.form(ui),
                        1 => self.draft.behavior(ui),
                        _ => self.service(ui, access),
                    });
            });
            ui.row()
                .w_fill()
                .bg_muted()
                .px(18)
                .py(12)
                .gap(10)
                .items_center()
                .children(|ui| {
                    if self.tab != 2 && ui.button("恢复默认").ghost().clicked() {
                        self.draft = Preferences::default();
                        self.message.clear();
                    }
                    ui.spacer();
                    ui.text(&self.message).muted().truncate();
                    if ui.button("取消").ghost().clicked() {
                        ui.request_close()
                    }
                    if ui.button("保存").primary().clicked() {
                        match self.draft.save() {
                            Ok(()) => {
                                *active = self.draft.clone();
                                ui.set_appearance(active.appearance());
                                saved = true;
                                ui.request_close();
                            }
                            Err(e) => self.message = format!("保存失败：{e}"),
                        }
                    }
                });
        });
        saved
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn binary_state_and_legacy_size() {
        let dir = std::env::temp_dir().join(format!("popuphost-size-test-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let mut prefs: Preferences =
            toml::from_str(include_str!("../popuphost.toml.example")).unwrap();
        fs::write(dir.join("size.json"), "[600,300]").unwrap();
        assert_eq!(prefs.size_from(&dir), (600., 300.));
        save_size(&dir, (547.5, 315.)).unwrap();
        assert_eq!(prefs.size_from(&dir), (547.5, 315.));
        prefs.remember = false;
        assert_eq!(prefs.size_from(&dir), (540., 360.));
        prefs.remember = true;
        for bytes in [&b"PHS1"[..], b"PHS2abcdefgh", b"PHS1abcdefgh"] {
            fs::write(dir.join("popuphost.state"), bytes).unwrap();
            assert_eq!(prefs.size_from(&dir), (540., 360.));
        }
        fs::remove_file(dir.join("size.json")).unwrap();
        fs::remove_file(dir.join("popuphost.state")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn theme_and_tabs() {
        #[derive(Default)]
        struct Form(Editor, Preferences, Access);
        impl cpui::App for Form {
            fn ui(&mut self, ui: &mut Ui<'_>) {
                self.0.ui(ui, &mut self.1, &self.2);
            }
        }
        let mut target = cpui::Offscreen::new(540., 610., 1.).unwrap();
        let mut ctx = cpui::Context::new(cpui::Theme::light());
        let mut form = Form::default();
        ctx.frame(&mut target, &mut form);
        let mut click = |x, y, form: &mut Form| {
            for down in [true, false] {
                ctx.input.pointer = Some((x, y));
                ctx.input.pressed = down;
                ctx.input.down = down;
                ctx.input.released = !down;
                ctx.frame(&mut target, form);
            }
        };
        click(430., 161., &mut form);
        assert_eq!(form.0.draft.theme, Theme::Dark);
        assert_eq!(form.1.theme, Theme::System);
        click(115., 80., &mut form);
        assert_eq!(form.0.tab, 1);
        click(210., 80., &mut form);
        assert_eq!(form.0.tab, 2);
    }
}
