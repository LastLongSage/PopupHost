//! The JSON layout has two levels: vertical blocks and inline controls.
use crate::Create;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Document {
    pub title: String,
    pub icon: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub body: Vec<Block>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Block {
    Text(TextBox),
    #[serde(alias = "div")]
    Row {
        children: Vec<Inline>,
    },
}

#[derive(Deserialize, Serialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct TextBox {
    pub id: Option<String>,
    pub label: String,
    #[serde(alias = "content")]
    pub text: String,
    pub font_size: Option<u32>,
    pub weight: Option<u32>,
    pub selectable: Option<bool>,
    pub muted: bool,
    pub streaming: bool,
    pub follow: Option<bool>,
    #[serde(skip)]
    pub error: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Inline {
    Spacer,
    Button {
        label: String,
        action: Action,
        #[serde(default)]
        target: Option<String>,
        #[serde(default)]
        primary: bool,
    },
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Close,
    Copy,
}

impl Document {
    pub fn two_panes(c: Create) -> Self {
        Self {
            title: c.title,
            icon: c.icon,
            body: vec![
                Block::Text(TextBox {
                    id: Some("source".into()),
                    label: c.source_label,
                    text: c.source,
                    muted: true,
                    ..Default::default()
                }),
                Block::Text(TextBox {
                    id: Some("result".into()),
                    label: c.result_label,
                    streaming: true,
                    ..Default::default()
                }),
            ],
            ..Default::default()
        }
    }

    pub fn alert(title: String, message: String, icon: Option<String>) -> Self {
        Self {
            title,
            icon,
            width: Some(420),
            height: Some(192),
            body: vec![
                Block::Text(TextBox {
                    text: message,
                    ..Default::default()
                }),
                Block::Row {
                    children: vec![
                        Inline::Spacer,
                        Inline::Button {
                            label: "确定".into(),
                            action: Action::Close,
                            primary: true,
                            target: None,
                        },
                    ],
                },
            ],
        }
    }

    pub fn title(&self) -> &str {
        if self.title.trim().is_empty() {
            "PopupHost"
        } else {
            self.title.trim()
        }
    }

    pub fn remember_size(&self) -> bool {
        self.width.is_none() && self.height.is_none()
    }

    pub fn text(&self, id: &str) -> Option<&TextBox> {
        self.body.iter().find_map(|node| match node {
            Block::Text(t) if t.id.as_deref() == Some(id) => Some(t),
            _ => None,
        })
    }

    pub fn text_mut(&mut self, id: &str) -> Option<&mut TextBox> {
        self.body.iter_mut().find_map(|node| match node {
            Block::Text(t) if t.id.as_deref() == Some(id) => Some(t),
            _ => None,
        })
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.width.is_some_and(|w| !(300..=4096).contains(&w))
            || self.height.is_some_and(|h| !(160..=4096).contains(&h))
        {
            return Err("invalid window size");
        }
        if !(1..=32).contains(&self.body.len()) {
            return Err("body must contain 1 to 32 blocks");
        }
        let mut ids = HashSet::new();
        for block in &self.body {
            match block {
                Block::Text(t) => {
                    if let Some(id) = &t.id
                        && (id.trim().is_empty() || id.len() > 128 || !ids.insert(id))
                    {
                        return Err("empty, duplicate or long text id");
                    }
                    if t.streaming && t.id.is_none() {
                        return Err("streaming text requires id");
                    }
                    if t.font_size.is_some_and(|s| !(10..=64).contains(&s))
                        || t.weight.is_some_and(|w| !(1..=100).contains(&w))
                    {
                        return Err("invalid font_size or weight");
                    }
                }
                Block::Row { children } => {
                    if !(1..=8).contains(&children.len()) {
                        return Err("row must contain 1 to 8 controls");
                    }
                    for item in children {
                        if let Inline::Button {
                            label,
                            action,
                            target,
                            ..
                        } = item
                        {
                            if label.trim().is_empty() || label.chars().count() > 32 {
                                return Err("invalid button label");
                            }
                            match (action, target) {
                                (Action::Close, None) => {}
                                (Action::Copy, Some(id)) if self.text(id).is_some() => {}
                                _ => {
                                    return Err(
                                        "copy requires an existing text target; close takes no target",
                                    );
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn reject_invalid_trees() {
        for body in [
            json!([]),
            json!([{"type":"text","id":"x"},{"type":"text","id":"x"}]),
            json!([{"type":"text","weight":0}]),
            json!([{"type":"text","streaming":true}]),
            json!([{"type":"row","children":[{"type":"button","label":"copy","action":"copy","target":"missing"}]}]),
            json!([{"type":"row","children":[{"type":"text"}]}]),
            json!([{"type":"button","label":"close","action":"close"}]),
            json!([{"type":"div","children":[{"type":"button","label":"bad","action":"script"}]}]),
        ] {
            let doc = serde_json::from_value::<Document>(json!({"body":body}));
            assert!(!doc.is_ok_and(|d| d.validate().is_ok()), "{body}");
        }
    }
}
