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
            return Err("请先编辑 cli.conf，填写 tokenkey；本地免鉴权模型可填空字符串。".into());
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
    let mut doc: Document = serde_json::from_str(template.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("translation.json 格式错误：{e}"))?;
    doc.validate()
        .map_err(|e| format!("translation.json 布局无效：{e}"))?;
    doc.text_mut("source")
        .ok_or("translation.json 缺少 source 文本框")?
        .text = input.to_owned();
    let result = doc
        .text_mut("result")
        .ok_or("translation.json 缺少 result 文本框")?;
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

fn translate(dir: &Path, c: &Config, input: &str, popup: &Popup) -> Result<()> {
    let db = Connection::open(dir.join("cache.sqlite"))?;
    db.busy_timeout(Duration::from_secs(5))?;
    db.execute_batch("CREATE TABLE IF NOT EXISTS translations(input TEXT PRIMARY KEY, settings TEXT NOT NULL, output TEXT NOT NULL)")?;
    let settings = json!([c.url, c.model, c.parameters, c.target_language, c.prompt]).to_string();
    let cached: Option<String> = db
        .query_row(
            "SELECT output FROM translations WHERE input=? AND settings=?",
            params![input, settings],
            |row| row.get(0),
        )
        .optional()?;
    if let Some(text) = cached {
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
        "INSERT OR REPLACE INTO translations(input,settings,output) VALUES(?,?,?)",
        params![input, settings, text],
    )?;
    Ok(())
}
fn run() -> Result<()> {
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.len() != 2 || args[0] != "-i" || args[1].trim().is_empty() {
        return Err("用法：cli.exe -i \"Hello world\"".into());
    }
    let dir = env::current_exe()?.parent().unwrap().to_owned();
    let data =
        fs::read_to_string(dir.join("cli.conf")).map_err(|e| format!("读取 cli.conf 失败：{e}"))?;
    let config: Config = serde_json::from_str(data.trim_start_matches('\u{feff}'))?;
    let template = match fs::read_to_string(dir.join("translation.json")) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            include_str!("../../translation.json").to_owned()
        }
        Err(e) => return Err(format!("读取 translation.json 失败：{e}").into()),
    };
    let mut doc = translation_layout(&template, &args[1], &config.target_language)?;
    doc.icon = Some(match config.icon.as_deref().filter(|s| !s.is_empty()) {
        Some(path) => BASE64_STANDARD
            .encode(fs::read(dir.join(path)).map_err(|e| format!("无法读取图标 {path}：{e}"))?),
        None => doc
            .icon
            .take()
            .unwrap_or_else(|| BASE64_STANDARD.encode(popuphost::default_icon())),
    });
    let popup = Popup::open(&dir, doc, config.token_env())?;
    if let Err(e) = translate(&dir, &config, &args[1], &popup) {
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
    fn translation_binds_data_to_nodes() {
        let input = "原文\n\"{target_language}\"";
        let doc =
            translation_layout(include_str!("../../translation.json"), input, "日语").unwrap();
        let wire = serde_json::to_vec(&doc).unwrap();
        let received: Document = serde_json::from_slice(&wire).unwrap();
        received.validate().unwrap();
        assert_eq!(received.text("source").unwrap().text, input);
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
