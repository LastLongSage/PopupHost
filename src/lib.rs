use serde::{Deserialize, Serialize};
use std::path::PathBuf;
pub mod document;

// The single entry in the Windows ICO is a PNG starting after the directory.
pub fn default_icon() -> &'static [u8] {
    let ico = include_bytes!("../assets/popup.ico");
    let offset = u32::from_le_bytes(ico[18..22].try_into().unwrap()) as usize;
    &ico[offset..]
}

pub fn state_dir() -> PathBuf {
    std::env::var_os("POPUPHOST_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("PopupHost")
        })
}
pub fn address() -> String {
    let port = std::env::var("POPUPHOST_PORT")
        .ok()
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(17680);
    format!("127.0.0.1:{port}")
}
#[derive(Serialize, Deserialize)]
pub struct Create {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub icon: Option<String>,
    pub source: String,
    #[serde(default)]
    pub source_label: String,
    #[serde(default)]
    pub result_label: String,
}
#[derive(Serialize, Deserialize)]
pub struct Session {
    pub id: u64,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Delta {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub text: String,
}
