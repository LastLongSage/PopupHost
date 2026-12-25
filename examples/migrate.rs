//! Convert a legacy deployment into a new staging directory, without modifying the source.
use serde_json::Value;
use std::{env, fs, io, path::PathBuf};

fn main() -> io::Result<()> {
    let mut args = env::args_os().skip(1).map(PathBuf::from);
    let (Some(src), Some(dst), None) = (args.next(), args.next(), args.next()) else {
        return Err(io::Error::other("usage: migrate SOURCE NEW_DIRECTORY"));
    };
    let read = |name: &str| -> io::Result<Value> {
        let data = fs::read_to_string(src.join(name))?;
        serde_json::from_str(data.trim_start_matches('\u{feff}')).map_err(io::Error::other)
    };
    let mut cli = read("cli.conf")?;
    if cli
        .get("template")
        .and_then(Value::as_str)
        .is_none_or(|s| s.is_empty() || s == "translation.json")
    {
        cli["template"] = "translation.toml".into();
    }
    let layout = read("translation.json")?;
    let prefs = read("settings.json")?;
    let (w, h): (f32, f32) =
        serde_json::from_value(read("size.json")?).map_err(io::Error::other)?;
    fs::create_dir(&dst)?;
    for (name, value) in [
        ("cli.toml", cli),
        ("popuphost.toml", prefs),
        ("translation.toml", layout),
    ] {
        let text = toml::to_string_pretty(&value)
            .map_err(|_| io::Error::other(format!("Cannot convert {name}")))?;
        if toml::from_str::<Value>(&text).ok().as_ref() != Some(&value) {
            return Err(io::Error::other(format!("Round trip failed for {name}")));
        }
        fs::write(dst.join(name), text)?;
    }
    fs::write(
        dst.join("popuphost.state"),
        [*b"PHS1", w.to_le_bytes(), h.to_le_bytes()].concat(),
    )
}
