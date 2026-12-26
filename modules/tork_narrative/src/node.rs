//! Parsing inklecate's compiled JSON into a container tree.
//!
//! Format recap (Ink runtime JSON, `inkVersion` 19–21): the story is
//! `{"inkVersion":21, "root": <container>, "listDefs": {...}}`. A container
//! is a JSON array of content nodes; if its last element is an object whose
//! values are arrays (plus optional `#f` flags / `#n` name), that object
//! holds the named sub-containers (knots, stitches, gathers `g-0`, choice
//! bodies `c-0`, `global decl`, ...).
//!
//! Nodes: `"^text"`, `"\n"`, `"<>"` (glue), numbers/bools (literals),
//! control strings (`ev`, `/ev`, `out`, `pop`, `du`, `str`, `/str`, `nop`,
//! `choiceCnt`, `turn`, `turns`, `readc`, `rnd`, `srnd`, `visit`, `seq`,
//! `thread`, `done`, `end`), and single-key objects: `{"->": path}` divert
//! (with optional `"c":true` conditional / `"var":true` variable divert),
//! `{"->t->": path}` tunnel, `{"f()": path}` function call,
//! `{"x()": name, "exArgs": n}` external call, `{"*": path, "flg": n}`
//! choice point, `{"VAR?": name}`, `{"CNT?": path}`, `{"VAR=": name}` /
//! `{"temp=": name}` assignment, `{"f^": op}` native call, `{"#": tag}`,
//! `{"^->": path}` divert-target value, `{"list": ...}` list value.
//! Unknown nodes become [`Node::Unsupported`] so a story still loads and
//! only fails if execution actually reaches the unsupported part.

use crate::error::{NarrativeError, Result};
use crate::value::Value;
use serde_json::Value as Json;
use std::collections::HashMap;

/// Choice-point flag bits (Ink `ChoicePoint` flags).
pub mod choice_flags {
    pub const HAS_CONDITION: u32 = 1;
    pub const HAS_START_CONTENT: u32 = 2;
    pub const HAS_CHOICE_ONLY_CONTENT: u32 = 4;
    pub const IS_INVISIBLE_DEFAULT: u32 = 8;
    pub const ONCE_ONLY: u32 = 16;
}

#[derive(Clone, Debug, PartialEq)]
pub enum DivertKind {
    Normal,
    Tunnel,
    Function,
    External { args: usize },
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    Newline,
    Glue,
    Literal(Value),
    Control(String),
    Divert {
        target: String,
        conditional: bool,
        variable: bool,
        kind: DivertKind,
    },
    ChoicePoint {
        target: String,
        flags: u32,
    },
    VarRef(String),
    ReadCount(String),
    Assign {
        name: String,
        is_temp: bool,
    },
    NativeFn(String),
    Tag(String),
    DivertTargetValue(String),
    Unsupported(String),
}

#[derive(Clone, Debug, Default)]
pub struct Container {
    pub content: Vec<Node>,
    pub named: HashMap<String, Container>,
    /// Ink container flags (`#f`): 1 = visits counted, 2 = turns counted,
    /// 4 = count start only. Parsed and kept; this runtime always counts.
    pub flags: u32,
    pub name: Option<String>,
}

impl Container {
    pub fn child(&self, name: &str) -> Option<&Container> {
        self.named.get(name)
    }

    /// Look up a container by absolute path components (empty = self).
    pub fn at_path(&self, path: &[String]) -> Option<&Container> {
        let mut current = self;
        for component in path {
            current = current.named.get(component)?;
        }
        Some(current)
    }
}

/// A parsed story file.
pub struct StoryFile {
    pub ink_version: u64,
    pub root: Container,
    /// Names of declared lists (`listDefs` keys). List *values* are
    /// outside the supported subset; see README.
    pub list_defs: Vec<String>,
}

pub fn parse_story(json: &str) -> Result<StoryFile> {
    let value: Json = serde_json::from_str(json)
        .map_err(|e| NarrativeError::Parse(format!("invalid JSON: {e}")))?;
    let object = value
        .as_object()
        .ok_or_else(|| NarrativeError::Parse("top level is not an object".to_string()))?;
    let ink_version = object
        .get("inkVersion")
        .and_then(Json::as_u64)
        .ok_or_else(|| NarrativeError::Parse("missing inkVersion".to_string()))?;
    if ink_version > 21 {
        return Err(NarrativeError::Parse(format!(
            "inkVersion {ink_version} is newer than this runtime supports (21)"
        )));
    }
    let root_json = object
        .get("root")
        .ok_or_else(|| NarrativeError::Parse("missing root container".to_string()))?;
    let root = parse_container(root_json)?;
    let list_defs = object
        .get("listDefs")
        .and_then(Json::as_object)
        .map(|defs| defs.keys().cloned().collect())
        .unwrap_or_default();
    Ok(StoryFile {
        ink_version,
        root,
        list_defs,
    })
}

fn is_named_dict(value: &Json) -> bool {
    match value.as_object() {
        Some(object) => {
            !object.is_empty()
                && object.iter().all(|(key, v)| {
                    key == "#f" || key == "#n" || v.is_array()
                })
                && object
                    .iter()
                    .any(|(key, v)| key == "#f" || key == "#n" || v.is_array())
        }
        None => false,
    }
}

fn parse_container(value: &Json) -> Result<Container> {
    let array = value
        .as_array()
        .ok_or_else(|| NarrativeError::Parse("container is not an array".to_string()))?;
    let mut container = Container::default();
    let mut content_len = array.len();
    if let Some(last) = array.last() {
        if is_named_dict(last) {
            content_len -= 1;
            for (key, child) in last.as_object().unwrap() {
                match key.as_str() {
                    "#f" => container.flags = child.as_u64().unwrap_or(0) as u32,
                    "#n" => container.name = child.as_str().map(str::to_string),
                    name => {
                        container
                            .named
                            .insert(name.to_string(), parse_container(child)?);
                    }
                }
            }
        }
    }
    for item in &array[..content_len] {
        container.content.push(parse_node(item)?);
    }
    Ok(container)
}

const CONTROL_TOKENS: &[&str] = &[
    "ev", "/ev", "out", "pop", "du", "str", "/str", "nop", "choiceCnt", "turn",
    "turns", "readc", "rnd", "srnd", "visit", "seq", "thread", "done", "end",
    "->->", "void",
];

fn parse_node(value: &Json) -> Result<Node> {
    match value {
        Json::String(text) => Ok(parse_string_node(text)),
        Json::Number(number) => {
            if let Some(int) = number.as_i64() {
                Ok(Node::Literal(Value::Int(int)))
            } else if let Some(float) = number.as_f64() {
                Ok(Node::Literal(Value::Float(float)))
            } else {
                Err(NarrativeError::Parse(format!("bad number {number}")))
            }
        }
        Json::Bool(b) => Ok(Node::Literal(Value::Bool(*b))),
        Json::Null => Ok(Node::Literal(Value::Void)),
        Json::Object(object) => Ok(parse_object_node(object)),
        Json::Array(_) => Ok(Node::Unsupported(
            "bare nested container in content".to_string(),
        )),
    }
}

fn parse_string_node(text: &str) -> Node {
    if let Some(rest) = text.strip_prefix('^') {
        return Node::Text(rest.to_string());
    }
    match text {
        "\n" => Node::Newline,
        "<>" => Node::Glue,
        "void" => Node::Literal(Value::Void),
        token if CONTROL_TOKENS.contains(&token) => Node::Control(token.to_string()),
        other => Node::Unsupported(format!("unknown token {other:?}")),
    }
}

fn parse_object_node(object: &serde_json::Map<String, Json>) -> Node {
    let get_str = |key: &str| object.get(key).and_then(Json::as_str).map(str::to_string);
    let conditional = object.get("c").and_then(Json::as_bool).unwrap_or(false);
    let variable = object.get("var").and_then(Json::as_bool).unwrap_or(false);

    if let Some(target) = get_str("->") {
        return Node::Divert {
            target,
            conditional,
            variable,
            kind: DivertKind::Normal,
        };
    }
    if let Some(target) = get_str("->t->") {
        return Node::Divert {
            target,
            conditional,
            variable,
            kind: DivertKind::Tunnel,
        };
    }
    if let Some(target) = get_str("f()") {
        return Node::Divert {
            target,
            conditional,
            variable,
            kind: DivertKind::Function,
        };
    }
    if let Some(name) = get_str("x()") {
        let args = object.get("exArgs").and_then(Json::as_u64).unwrap_or(0) as usize;
        return Node::Divert {
            target: name,
            conditional,
            variable: false,
            kind: DivertKind::External { args },
        };
    }
    if let Some(target) = get_str("*") {
        let flags = object.get("flg").and_then(Json::as_u64).unwrap_or(0) as u32;
        return Node::ChoicePoint { target, flags };
    }
    if let Some(name) = get_str("VAR?") {
        return Node::VarRef(name);
    }
    if let Some(path) = get_str("CNT?") {
        return Node::ReadCount(path);
    }
    if let Some(name) = get_str("VAR=") {
        return Node::Assign {
            name,
            is_temp: false,
        };
    }
    if let Some(name) = get_str("temp=") {
        return Node::Assign {
            name,
            is_temp: true,
        };
    }
    if let Some(op) = get_str("f^") {
        return Node::NativeFn(op);
    }
    if let Some(tag) = get_str("#") {
        return Node::Tag(tag);
    }
    if let Some(path) = get_str("^->") {
        return Node::DivertTargetValue(path);
    }
    if object.contains_key("list") {
        return Node::Unsupported("list value".to_string());
    }
    if object.contains_key("^var") {
        return Node::Unsupported("variable pointer (^var)".to_string());
    }
    let keys: Vec<&str> = object.keys().map(String::as_str).collect();
    Node::Unsupported(format!("unknown node object with keys {keys:?}"))
}
