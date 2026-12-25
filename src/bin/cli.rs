use base64::prelude::*;
use popuphost::{Delta, Session, address, document::Document, state_dir};
use reqwest::blocking::Client;
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader},
    path::Path,
    process::{Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn credential_target(url: &str, name: &str) -> Result<String> {
    let url = reqwest::Url::parse(url)?;
    if !matches!(url.scheme(), "http" | "https")
        || name.is_empty()
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    {
        return Err("无效的模型地址或凭据名".into());
    }
    let host = url.host_str().ok_or("模型地址缺少主机名")?;
    let port = url.port_or_known_default().ok_or("模型地址缺少端口")?;
    Ok(format!("PopupHost/{host}:{port}/{name}"))
}

fn windows_token(target: &str) -> Result<String> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredFree, CredReadW};
    let name: Vec<_> = target.encode_utf16().chain([0]).collect();
    let mut cred = std::ptr::null_mut();
    // CredReadW owns the returned buffer until CredFree. cmdkey stores UTF-16LE.
    let token = unsafe {
        if CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut cred) == 0 {
            return Err(format!("无法读取 Windows 凭据 {target}").into());
        }
        let len = (*cred).CredentialBlobSize as usize;
        let ptr = (*cred).CredentialBlob;
        let value = if ptr.is_null() || !len.is_multiple_of(2) {
            None
        } else {
            let bytes = std::slice::from_raw_parts(ptr, len);
            let words: Vec<_> = bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect();
            String::from_utf16(&words).ok()
        };
        CredFree(cred.cast());
        value
    };
    token
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Windows 凭据为空或格式无效".into())
}

#[derive(Deserialize)]
struct Config {
    #[serde(default)]
    icon: Option<String>,
    title: Option<String>,
    template: Option<String>,
    url: String,
    #[serde(default)]
    tokenkey: String,
    model: String,
    #[serde(default)]
    parameters: Map<String, Value>,
    target_language: String,
    prompt: String,
}
impl Config {
    fn load(dir: &Path) -> Result<Self> {
        match fs::read_to_string(dir.join("cli.toml")) {
            Ok(s) => {
                // TOML's full error display can echo a line containing a credential.
                let s = s.trim_start_matches('\u{feff}');
                toml::from_str(s).map_err(|e| {
                    let line = e
                        .span()
                        .map(|span| 1 + s[..span.start].matches('\n').count())
                        .unwrap_or(1);
                    format!("cli.toml 格式或字段错误，请检查第 {line} 行附近").into()
                })
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let s = fs::read_to_string(dir.join("cli.conf"))
                    .map_err(|_| "找不到 cli.toml 或无法读取旧版 cli.conf")?;
                Ok(serde_json::from_str(s.trim_start_matches('\u{feff}'))?)
            }
            Err(e) => Err(format!("读取 cli.toml 失败：{e}").into()),
        }
    }

    fn token_env(&self) -> Option<&str> {
        self.tokenkey.strip_prefix("env:")
    }
    fn token(&self) -> Result<String> {
        if let Some(name) = self.tokenkey.strip_prefix("wincred:") {
            return windows_token(&credential_target(&self.url, name)?);
        }
        if let Some(name) = self.token_env() {
            return env::var(name)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| format!("未设置 API 密钥环境变量 {name}").into());
        }
        if self.tokenkey == "YOUR_API_KEY" {
            return Err("请先编辑 CLI 配置，填写 tokenkey；本地免鉴权模型可填空字符串。".into());
        }
        Ok(self.tokenkey.clone())
    }
    fn request(&self, input: &str) -> Value {
        let mut body = Value::Object(self.parameters.clone());
        let mut prompt = self
            .prompt
            .replace("{target_language}", &self.target_language);
        if !self.prompt.contains("{target_language}") {
            prompt.push_str(&format!("\n目标语言：{}", self.target_language))
        }
        body["model"] = json!(self.model);
        body["stream"] = json!(true);
        body["messages"] =
            json!([{"role":"system","content":prompt},{"role":"user","content":input}]);
        body
    }
}
fn translation_layout(template: &str, input: &str, language: &str) -> Result<Document> {
    let template = template.trim_start_matches('\u{feff}').trim_start();
    let mut doc: Document = if template.starts_with('{') {
        serde_json::from_str(template).map_err(|e| format!("JSON 模板格式错误：{e}"))?
    } else {
        toml::from_str(template).map_err(|e| format!("TOML 模板格式错误：{e}"))?
    };
    doc.validate().map_err(|e| format!("模板布局无效：{e}"))?;
    doc.text_mut("source").ok_or("模板缺少 source 文本框")?.text = input.to_owned();
    let result = doc.text_mut("result").ok_or("模板缺少 result 文本框")?;
    result.text.clear();
    result.label = result.label.replace("{target_language}", language);
    Ok(doc)
}

struct Popup {
    client: Client,
    url: String,
    token: String,
}
impl Popup {
    fn open(dir: &Path, content: Document, token_env: Option<&str>) -> Result<Self> {
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(3))
            .build()?;
        let url = format!("http://{}/v1", address());
        for attempt in 0..100 {
            if let Ok(token) = fs::read_to_string(state_dir().join("token"))
                && let Ok(resp) = client
                    .get(format!("{url}/health"))
                    .bearer_auth(&token)
                    .send()
                && resp.status().is_success()
                && resp.text()? == "PopupHost"
            {
                let session = client
                    .post(format!("{url}/render"))
                    .bearer_auth(&token)
                    .json(&content)
                    .send()?
                    .error_for_status()?
                    .json::<Session>()?;
                return Ok(Self {
                    client,
                    url: format!("{url}/sessions/{}", session.id),
                    token,
                });
            }
            if attempt == 0 {
                let mut host = Command::new(dir.join("popuphost.exe"));
                if let Some(name) = token_env {
                    host.env_remove(name);
                }
                host.arg("--background")
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()?;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("无法连接 PopupHost，请检查本机端口和同目录的 popuphost.exe".into())
    }
    fn send(&self, op: &str, text: &str) -> Result<()> {
        let mut req = self
            .client
            .post(format!("{}/{op}", self.url))
            .bearer_auth(&self.token);
        if op != "complete" {
            req = req.json(&Delta {
                id: Some("result".into()),
                text: text.into(),
            });
        }
        req.send()?.error_for_status()?;
        Ok(())
    }
}

fn stream(reader: impl BufRead, mut append: impl FnMut(&str) -> Result<()>) -> Result<String> {
    let mut output = String::new();
    let mut finished = false;
    let mut sent = 0;
    let mut last = Instant::now();
    for line in reader.lines() {
        let line = line?;
        let Some(data) = line.strip_prefix("data:") else {
            continue;
        };
        let data = data.trim();
        if data == "[DONE]" {
            finished = true;
            break;
        }
        if data.is_empty() {
            continue;
        }
        let event: Value = serde_json::from_str(data)?;
        if event["error"].is_object() {
            return Err("模型返回错误".into());
        }
        let choice = &event["choices"][0];
        if let Some(reason) = choice["finish_reason"].as_str() {
            if reason != "stop" {
                return Err(format!("生成提前结束：{reason}").into());
            }
            finished = true;
        }
        if let Some(text) = choice["delta"]["content"].as_str() {
            output.push_str(text);
            if output.len() > sent && (sent == 0 || last.elapsed() >= Duration::from_millis(35)) {
                append(&output[sent..])?;
                sent = output.len();
                last = Instant::now();
            }
        }
    }
    if !finished || output.trim().is_empty() {
        return Err("未收到完整译文，请检查模型和流式接口".into());
    }
    if sent < output.len() {
        append(&output[sent..])?
    }
    Ok(output)
}

fn lookup(db: &mut Connection, input: &str, settings: &str) -> Result<Option<String>> {
    // Serialize schema migration and expiry, never hold a lock during network I/O.
    let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS translations(
        input TEXT PRIMARY KEY, settings TEXT NOT NULL, output TEXT NOT NULL,
        last_access INTEGER NOT NULL DEFAULT (unixepoch()))",
    )?;
    if !tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM pragma_table_info('translations') WHERE name='last_access')",
        [],
        |row| row.get::<_, bool>(0),
    )? {
        tx.execute_batch(
            "ALTER TABLE translations ADD COLUMN last_access INTEGER NOT NULL DEFAULT 0;
                          UPDATE translations SET last_access=unixepoch();",
        )?;
    }
    tx.execute_batch(
        "CREATE INDEX IF NOT EXISTS translations_access ON translations(last_access);
                      DELETE FROM translations WHERE last_access < unixepoch() - 604800;",
    )?;
    let cached = tx.query_row(
        "UPDATE translations SET last_access=unixepoch() WHERE input=? AND settings=? RETURNING output",
        params![input, settings],
        |row| row.get(0),
    ).optional()?;
    tx.commit()?;
    Ok(cached)
}

fn translate(dir: &Path, c: &Config, input: &str, popup: &Popup) -> Result<()> {
    let mut db = Connection::open(dir.join("cache.sqlite"))?;
    db.busy_timeout(Duration::from_secs(5))?;
    let settings = json!([c.url, c.model, c.parameters, c.target_language, c.prompt]).to_string();
    if let Some(text) = lookup(&mut db, input, &settings)? {
        return popup.send("replace", &text);
    }
    let token = c.token()?;
    let mut req = Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(180))
        .build()?
        .post(&c.url)
        .json(&c.request(input));
    if !token.is_empty() {
        req = req.bearer_auth(&token)
    }
    let response = req.send()?.error_for_status()?;
    let text = if response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.starts_with("application/json"))
    {
        let data = response.json::<Value>()?;
        let choice = &data["choices"][0];
        if choice["finish_reason"]
            .as_str()
            .is_some_and(|r| r != "stop")
        {
            return Err("模型返回的译文不完整".into());
        }
        let text = choice["message"]["content"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .ok_or("模型没有返回译文")?;
        popup.send("replace", text)?;
        text.to_owned()
    } else {
        stream(BufReader::new(response), |s| popup.send("append", s))?
    };
    db.execute(
        "INSERT OR REPLACE INTO translations(input,settings,output,last_access) VALUES(?,?,?,unixepoch())",
        params![input, settings, text],
    )?;
    Ok(())
}
#[derive(Default)]
struct Args {
    input: String,
    template: Option<String>,
    title: Option<String>,
}
fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args> {
    let mut opts = Args::default();
    let usage = "用法：cli.exe -i \"Hello world\" [--template layout.json] [--title 标题]";
    while let Some(flag) = args.next() {
        let value = args.next().filter(|v| !v.trim().is_empty()).ok_or(usage)?;
        match flag.as_str() {
            "-i" if opts.input.is_empty() => opts.input = value,
            "--template" if opts.template.is_none() => opts.template = Some(value),
            "--title" if opts.title.is_none() => opts.title = Some(value),
            _ => return Err(usage.into()),
        }
    }
    if opts.input.is_empty() {
        return Err(usage.into());
    }
    Ok(opts)
}
fn run() -> Result<()> {
    let args = parse_args(env::args().skip(1))?;
    let dir = env::current_exe()?.parent().unwrap().to_owned();
    let config = Config::load(&dir)?;
    let name = args
        .template
        .or(config.template.clone().filter(|v| !v.trim().is_empty()));
    let path = match name.as_deref() {
        Some(path) => dir.join(path),
        None if !dir.join("translation.toml").try_exists()? => dir.join("translation.json"),
        None => dir.join("translation.toml"),
    };
    let template = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if name.is_none() && e.kind() == std::io::ErrorKind::NotFound => {
            include_str!("../../translation.toml").to_owned()
        }
        Err(e) => return Err(format!("读取 {} 失败：{e}", path.display()).into()),
    };
    let mut doc = translation_layout(&template, &args.input, &config.target_language)
        .map_err(|e| format!("{}：{e}", path.display()))?;
    if let Some(title) = args
        .title
        .or(config.title.clone().filter(|v| !v.trim().is_empty()))
    {
        doc.title = title;
    }
    doc.icon = Some(match config.icon.as_deref().filter(|s| !s.is_empty()) {
        Some(path) => BASE64_STANDARD
            .encode(fs::read(dir.join(path)).map_err(|e| format!("无法读取图标 {path}：{e}"))?),
        None => doc
            .icon
            .take()
            .unwrap_or_else(|| BASE64_STANDARD.encode(popuphost::default_icon())),
    });
    let popup = Popup::open(&dir, doc, config.token_env())?;
    if let Err(e) = translate(&dir, &config, &args.input, &popup) {
        let _ = popup.send("error", &e.to_string());
        return Err(e);
    }
    popup.send("complete", "")
}
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn migrate_refresh_and_expire() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE translations(input TEXT PRIMARY KEY, settings TEXT NOT NULL, output TEXT NOT NULL);
            INSERT INTO translations VALUES('a','s','A'),('b','s','B'),('c','s','C');").unwrap();
        assert_eq!(lookup(&mut db, "a", "s").unwrap().as_deref(), Some("A"));
        db.execute_batch("UPDATE translations SET last_access=unixepoch()-500000")
            .unwrap();
        assert_eq!(lookup(&mut db, "a", "s").unwrap().as_deref(), Some("A"));
        assert_eq!(lookup(&mut db, "b", "other").unwrap(), None);
        db.execute_batch("UPDATE translations SET last_access=last_access-200000")
            .unwrap();
        assert_eq!(lookup(&mut db, "b", "s").unwrap(), None);
        assert_eq!(
            db.query_row("SELECT count(*) FROM translations", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(lookup(&mut db, "a", "s").unwrap().as_deref(), Some("A"));
    }
    #[test]
    fn example_config_and_legacy_layout() {
        let c: Config = toml::from_str(include_str!("../../cli.toml.example")).unwrap();
        assert_eq!(c.parameters["temperature"], 0.2);
        assert_eq!(c.template.as_deref(), Some("translation.toml"));
        let doc =
            translation_layout(include_str!("../../examples/translation.json"), "x", "en").unwrap();
        assert_eq!(doc.text("source").unwrap().text, "x");
    }

    #[test]
    fn translation_binds_data_to_nodes() {
        let input = "原文\n\"{target_language}\"";
        let doc =
            translation_layout(include_str!("../../translation.toml"), input, "日语").unwrap();
        let wire = serde_json::to_vec(&doc).unwrap();
        let received: Document = serde_json::from_slice(&wire).unwrap();
        received.validate().unwrap();
        assert_eq!(received.text("source").unwrap().text, input);
        assert_eq!(received.text("source").unwrap().font_size, Some(16));
        assert_eq!(received.text("result").unwrap().weight, Some(58));
        assert_eq!(received.text("result").unwrap().label, "译文  ·  日语");
        assert!(received.text("result").unwrap().streaming);
        assert!(
            translation_layout(r#"{"body":[{"type":"text","id":"source"}]}"#, "x", "en").is_err()
        );
    }
    #[test]
    fn windows_credential_scope() {
        assert_eq!(
            credential_target("http://localhost:3000/v1/chat/completions", "local").unwrap(),
            "PopupHost/localhost:3000/local"
        );
        assert!(credential_target("http://localhost", "bad/name").is_err());
    }
    #[test]
    fn streaming() {
        let input = "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"好\"}}]}\n\n";
        assert!(stream(input.as_bytes(), |_| Ok(())).is_err());
        let mut chunks = vec![];
        let out = stream(format!("{input}data: [DONE]\n").as_bytes(), |s| {
            chunks.push(s.to_owned());
            Ok(())
        })
        .unwrap();
        assert_eq!(out, "你好");
        assert_eq!(chunks, ["你", "好"]);
    }
}
