use crate::document::{Block, Document};
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, Request, State},
    http::StatusCode as Status,
    middleware::{self, Next},
    routing::{get, post},
};
use base64::prelude::*;
use cpui::{Bitmap, Waker, Window};
use popuphost::{Create, Delta as Change, Session, state_dir};
use std::{
    collections::HashMap,
    fs,
    sync::{Arc, Mutex},
};

#[derive(Default)]
pub struct Sessions {
    next: u64,
    pub panels: HashMap<Window, Panel>,
}
#[derive(serde::Deserialize)]
struct Alert {
    #[serde(default)]
    title: String,
    message: String,
    icon: Option<String>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PinMode {
    AutoClose,
    Fixed,
    Topmost,
}

pub struct Panel {
    pub icon: Bitmap,
    pub content: Document,
    pub done: bool,
    pub opened: bool,
    pub pin: PinMode,
    pub was_focused: bool,
    pub size: Option<(f32, f32)>,
}
#[derive(Clone)]
pub struct Host(pub Arc<Mutex<Sessions>>, pub Waker);

fn decode_icon(value: Option<&str>) -> Result<Bitmap, Status> {
    let decoded;
    let bytes = if let Some(s) = value {
        let s = s.strip_prefix("data:image/png;base64,").unwrap_or(s);
        if s.len() > 350_000 {
            return Err(Status::PAYLOAD_TOO_LARGE);
        }
        decoded = BASE64_STANDARD.decode(s).map_err(|_| Status::BAD_REQUEST)?;
        decoded.as_slice()
    } else {
        popuphost::default_icon()
    };
    // Bound dimensions before the decoder allocates a pixel buffer.
    if bytes.len() < 24 || &bytes[12..16] != b"IHDR" {
        return Err(Status::BAD_REQUEST);
    }
    let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
    let height = u32::from_be_bytes(bytes[20..24].try_into().unwrap());
    if !(1..=256).contains(&width) || height != width {
        return Err(Status::BAD_REQUEST);
    }
    Bitmap::from_png(bytes).map_err(|_| Status::BAD_REQUEST)
}

async fn create(
    State(host): State<Host>,
    Json(content): Json<Create>,
) -> Result<Json<Session>, Status> {
    open_panel(host, Document::two_panes(content), false)
}

async fn render(
    State(host): State<Host>,
    Json(doc): Json<Document>,
) -> Result<Json<Session>, (Status, &'static str)> {
    doc.validate().map_err(|msg| (Status::BAD_REQUEST, msg))?;
    open_panel(host, doc, false).map_err(|status| (status, "cannot open panel"))
}

async fn alert(
    State(host): State<Host>,
    Json(alert): Json<Alert>,
) -> Result<Json<Session>, Status> {
    if alert.message.trim().is_empty() {
        return Err(Status::BAD_REQUEST);
    }
    let title = match alert.title.trim() {
        "" => "提示".to_owned(),
        t => t.to_owned(),
    };
    open_panel(
        host,
        Document::alert(title, alert.message, alert.icon),
        true,
    )
}

fn open_panel(host: Host, mut content: Document, done: bool) -> Result<Json<Session>, Status> {
    let icon = decode_icon(content.icon.take().as_deref())?;
    let mut sessions = host.0.lock().unwrap();
    if sessions.panels.len() >= 32 {
        return Err(Status::TOO_MANY_REQUESTS);
    }
    let id = sessions
        .next
        .checked_add(1)
        .ok_or(Status::SERVICE_UNAVAILABLE)?;
    sessions.next = id;
    sessions.panels.insert(
        Window::named(id),
        Panel {
            icon,
            content,
            done,
            opened: false,
            pin: PinMode::AutoClose,
            was_focused: false,
            size: None,
        },
    );
    drop(sessions);
    host.1.wake();
    Ok(Json(Session { id }))
}

async fn complete(State(host): State<Host>, Path(id): Path<u64>) -> Status {
    update(host, id, "complete", None)
}

async fn change(
    State(host): State<Host>,
    Path((id, op)): Path<(u64, String)>,
    body: Json<Change>,
) -> Status {
    update(host, id, &op, Some(body))
}

fn update(host: Host, id: u64, op: &str, body: Option<Json<Change>>) -> Status {
    let mut sessions = host.0.lock().unwrap();
    let Some(p) = sessions.panels.get_mut(&Window::named(id)) else {
        return Status::NOT_FOUND;
    };
    if p.done {
        return Status::CONFLICT;
    }
    if op == "complete" {
        p.done = true;
    } else {
        let Some(Json(change)) = body else {
            return Status::BAD_REQUEST;
        };
        let id = change.id.as_deref().unwrap_or("result");
        let Some(field) = p.content.text(id) else {
            return Status::NOT_FOUND;
        };
        let used = p
            .content
            .body
            .iter()
            .map(|b| match b {
                Block::Text(t) => t.text.len(),
                _ => 0,
            })
            .sum::<usize>();
        let removed = if op == "replace" { field.text.len() } else { 0 };
        if used - removed + change.text.len() > 2_000_000 {
            return Status::PAYLOAD_TOO_LARGE;
        }
        let field = p.content.text_mut(id).unwrap();
        match op {
            "append" => field.text.push_str(&change.text),
            "replace" => field.text = change.text,
            "error" => {
                field.error = Some(change.text);
                p.done = true;
            }
            _ => return Status::BAD_REQUEST,
        }
    }
    drop(sessions);
    host.1.wake();
    Status::NO_CONTENT
}

#[derive(Clone, Default)]
pub struct Access(Arc<Mutex<String>>);
impl Access {
    pub fn rotate(&self) -> std::io::Result<()> {
        self.rotate_in(&state_dir())
    }
    fn rotate_in(&self, dir: &std::path::Path) -> std::io::Result<()> {
        let mut bytes = [0u8; 16];
        getrandom::fill(&mut bytes).map_err(|_| std::io::Error::other("random"))?;
        let token = format!("{:032x}", u128::from_le_bytes(bytes));
        fs::create_dir_all(dir)?;
        let mut current = self.0.lock().unwrap();
        let path = dir.join("token");
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, &token)?;
        fs::rename(tmp, path)?;
        *current = token;
        Ok(())
    }
    pub fn token(&self) -> String {
        self.0.lock().unwrap().clone()
    }
    fn accepts(&self, req: &Request) -> bool {
        let token = self.0.lock().unwrap();
        !token.is_empty()
            && req
                .headers()
                .get("authorization")
                .and_then(|h| h.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                == Some(token.as_str())
    }
}

pub async fn serve(
    listener: std::net::TcpListener,
    host: Host,
    access: Access,
) -> std::io::Result<()> {
    listener.set_nonblocking(true)?;
    let listener = tokio::net::TcpListener::from_std(listener)?;
    let app = Router::new()
        .route("/v1/health", get(|| async { "PopupHost" }))
        .route("/v1/alert", post(alert))
        .route("/v1/render", post(render))
        .route("/v1/sessions", post(create))
        .route("/v1/sessions/{id}/complete", post(complete))
        .route("/v1/sessions/{id}/{op}", post(change))
        .layer(DefaultBodyLimit::max(1024 * 1024))
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let ok = access.accepts(&req);
            async move {
                if ok {
                    Ok(next.run(req).await)
                } else {
                    Err(Status::UNAUTHORIZED)
                }
            }
        }))
        .with_state(host);
    axum::serve(listener, app).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn session_ids_are_not_recycled() {
        let host = Host(Default::default(), Waker::new(|| {}));
        let open = || {
            open_panel(
                host.clone(),
                Document::alert("test".into(), "ok".into(), None),
                true,
            )
        };
        assert_eq!(open().unwrap().id, 1);
        host.0.lock().unwrap().panels.clear();
        assert_eq!(open().unwrap().id, 2);
        host.0.lock().unwrap().next = u64::MAX;
        assert_eq!(open().err(), Some(Status::SERVICE_UNAVAILABLE));
    }

    #[test]
    fn update_by_element_id() {
        let host = Host(Default::default(), Waker::new(|| {}));
        let doc: Document = serde_json::from_str(include_str!("../examples/render.json")).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let id = rt
            .block_on(render(State(host.clone()), Json(doc)))
            .unwrap()
            .id;
        let change = |op, field: &str, text: &str| {
            update(
                host.clone(),
                id,
                op,
                Some(Json(Change {
                    id: Some(field.to_owned()),
                    text: text.to_owned(),
                })),
            )
        };
        assert_eq!(change("replace", "summary", "Done"), Status::NO_CONTENT);
        assert_eq!(change("replace", "result", "A"), Status::NO_CONTENT);
        assert_eq!(change("append", "result", "B"), Status::NO_CONTENT);
        assert_eq!(change("append", "unknown", "C"), Status::NOT_FOUND);
        assert_eq!(
            update(host.clone(), id, "complete", None),
            Status::NO_CONTENT
        );
        assert_eq!(change("append", "result", "C"), Status::CONFLICT);
        let guard = host.0.lock().unwrap();
        let doc = &guard.panels[&Window::named(id)].content;
        assert_eq!(doc.text("summary").unwrap().text, "Done");
        assert_eq!(doc.text("result").unwrap().text, "AB");
    }
    #[test]
    fn alert_is_complete_on_creation() {
        let host = Host(Default::default(), Waker::new(|| {}));
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let send = |message: &str| {
            rt.block_on(alert(
                State(host.clone()),
                Json(Alert {
                    title: String::new(),
                    message: message.into(),
                    icon: None,
                }),
            ))
            .map(|s| s.id)
        };
        assert_eq!(send("  "), Err(Status::BAD_REQUEST));
        let id = send("任务完成").unwrap();
        assert_ne!(id, send("任务完成").unwrap());
        assert_eq!(
            host.0.lock().unwrap().panels[&Window::named(id)]
                .content
                .title(),
            "提示"
        );
        assert_eq!(update(host, id, "complete", None), Status::CONFLICT);
    }
    #[test]
    fn reset_rejects_old_bearer() {
        let dir = std::env::temp_dir().join(format!("PopupHost-test-{}", std::process::id()));
        let access = Access::default();
        let reader = access.clone();
        let request = || {
            Request::builder()
                .header("authorization", format!("Bearer {}", access.token()))
                .body(axum::body::Body::empty())
                .unwrap()
        };
        access.rotate_in(&dir).unwrap();
        let old = request();
        assert!(reader.accepts(&old));
        access.rotate_in(&dir).unwrap();
        assert!(!reader.accepts(&old));
        assert!(reader.accepts(&request()));
        assert!(fs::read_to_string(dir.join("token")).unwrap() == reader.token());
        fs::remove_file(dir.join("token")).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn independent_streams() {
        let host = Host(Default::default(), Waker::new(|| {}));
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let open = || {
            rt.block_on(create(
                State(host.clone()),
                Json(Create {
                    title: String::new(),
                    source: "a".into(),
                    icon: None,
                    source_label: String::new(),
                    result_label: String::new(),
                }),
            ))
            .map(|r| r.id)
        };
        let a = open().unwrap();
        let b = open().unwrap();
        let append = |id, text: &str| {
            update(
                host.clone(),
                id,
                "append",
                Some(Json(Change {
                    id: None,
                    text: text.into(),
                })),
            )
        };
        assert_eq!(append(a, "A"), Status::NO_CONTENT);
        assert_eq!(append(b, "B"), Status::NO_CONTENT);
        assert_eq!(
            update(host.clone(), b, "complete", None),
            Status::NO_CONTENT
        );
        assert_eq!(append(b, "!"), Status::CONFLICT);
        assert_eq!(append(a, "!"), Status::NO_CONTENT);
        {
            let s = host.0.lock().unwrap();
            assert_eq!(
                s.panels[&Window::named(a)]
                    .content
                    .text("result")
                    .unwrap()
                    .text,
                "A!"
            );
            assert_eq!(
                s.panels[&Window::named(b)]
                    .content
                    .text("result")
                    .unwrap()
                    .text,
                "B"
            );
        }
        for _ in 2..32 {
            open().unwrap();
        }
        assert_eq!(open(), Err(Status::TOO_MANY_REQUESTS));
    }
}
