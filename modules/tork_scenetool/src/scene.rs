//! Line-based scene text: parser and tree model.
//!
//! Format rules (kept small on purpose):
//!
//! - One node per line: `node <Name> key=value key="quoted value"`.
//! - Indentation is exactly 2 spaces per depth level. Tabs are an
//!   error (mixed indentation is how scene files rot).
//! - `#` starts a comment line; blank lines are ignored.
//! - Node names: letters, digits, `_`, `-`, `.` — no spaces, no
//!   `/` (the path separator). Sibling names must be unique, since
//!   paths identify nodes in diffs.
//! - Values: `true`/`false`, integers, floats, or bare strings
//!   (no spaces); quote strings that contain spaces. A value like
//!   `0,1,0` stays a string — vector syntax is the game's business,
//!   the diff only needs stable comparison.
//! - Exactly one root node (depth 0).

use std::collections::BTreeMap;
use std::fmt;

/// A typed property value.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl Value {
    /// Parse a bare (unquoted) token into a typed value.
    pub fn parse_bare(token: &str) -> Value {
        match token {
            "true" => return Value::Bool(true),
            "false" => return Value::Bool(false),
            _ => {}
        }
        if let Ok(i) = token.parse::<i64>() {
            return Value::Int(i);
        }
        // Floats must look like floats (contain '.' or 'e') so
        // strings like "1e" or version "1.2.3" stay strings, and
        // NaN/inf spellings never become float values.
        let looks_float = token.contains('.') || token.contains('e') || token.contains('E');
        if looks_float {
            if let Ok(f) = token.parse::<f64>() {
                if f.is_finite() {
                    return Value::Float(f);
                }
            }
        }
        Value::Str(token.to_string())
    }

    /// Stable human rendering for diffs and summaries.
    pub fn render(&self) -> String {
        match self {
            Value::Bool(b) => b.to_string(),
            Value::Int(i) => i.to_string(),
            Value::Float(f) => {
                if f.fract() == 0.0 && f.abs() < 1e15 {
                    format!("{f:.1}")
                } else {
                    format!("{f}")
                }
            }
            Value::Str(s) => {
                // Quote when bare rendering would reparse as a
                // different value (e.g. the string "100" or "true").
                let needs_quotes = s.is_empty()
                    || s.chars().any(|c| c.is_whitespace() || c == '"')
                    || Value::parse_bare(s) != Value::Str(s.clone());
                if needs_quotes {
                    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
                } else {
                    s.clone()
                }
            }
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.render())
    }
}

/// One scene node.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub name: String,
    /// Properties sorted by key (BTreeMap) for stable output.
    pub properties: BTreeMap<String, Value>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn new(name: &str) -> Node {
        Node {
            name: name.to_string(),
            properties: BTreeMap::new(),
            children: Vec::new(),
        }
    }

    pub fn child(&self, name: &str) -> Option<&Node> {
        self.children.iter().find(|c| c.name == name)
    }

    /// Total nodes in this subtree, including self.
    pub fn subtree_count(&self) -> usize {
        1 + self.children.iter().map(|c| c.subtree_count()).sum::<usize>()
    }
}

/// A parsed scene: one root node.
#[derive(Debug, Clone, PartialEq)]
pub struct Scene {
    pub root: Node,
}

impl Scene {
    /// Every node as `(path, node)`, depth-first, paths like
    /// `/Root/Player/Camera`. Sorted by path for diff stability.
    pub fn flatten(&self) -> Vec<(String, &Node)> {
        let mut out = Vec::new();
        fn walk<'a>(node: &'a Node, prefix: &str, out: &mut Vec<(String, &'a Node)>) {
            let path = format!("{prefix}/{}", node.name);
            out.push((path.clone(), node));
            for child in &node.children {
                walk(child, &path, out);
            }
        }
        walk(&self.root, "", &mut out);
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Node at a `/Root/Child` path, if it exists.
    pub fn node_at(&self, path: &str) -> Option<&Node> {
        let mut parts = path.split('/').filter(|p| !p.is_empty());
        if parts.next()? != self.root.name {
            return None;
        }
        let mut node = &self.root;
        for part in parts {
            node = node.child(part)?;
        }
        Some(node)
    }

    pub fn node_count(&self) -> usize {
        self.root.subtree_count()
    }

    /// Render back to scene text. Round-trips: parsing the output
    /// yields an equal scene.
    pub fn to_text(&self) -> String {
        let mut out = String::new();
        fn write(node: &Node, depth: usize, out: &mut String) {
            out.push_str(&"  ".repeat(depth));
            out.push_str("node ");
            out.push_str(&node.name);
            for (key, value) in &node.properties {
                out.push(' ');
                out.push_str(key);
                out.push('=');
                out.push_str(&value.render());
            }
            out.push('\n');
            for child in &node.children {
                write(child, depth + 1, out);
            }
        }
        write(&self.root, 0, &mut out);
        out
    }
}

/// Why scene text was rejected. Lines are 1-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

fn err(line: usize, message: impl Into<String>) -> ParseError {
    ParseError {
        line,
        message: message.into(),
    }
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
}

/// Split a node line's tail into `key=value` tokens, honouring
/// double-quoted values with `\"` and `\\` escapes.
fn tokenise_properties(rest: &str, line: usize) -> Result<Vec<(String, Value)>, ParseError> {
    let mut out = Vec::new();
    let chars: Vec<char> = rest.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        while i < chars.len() && chars[i] == ' ' {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        // Key up to '='.
        let key_start = i;
        while i < chars.len() && chars[i] != '=' && chars[i] != ' ' {
            i += 1;
        }
        if i >= chars.len() || chars[i] != '=' {
            return Err(err(line, "expected key=value property"));
        }
        let key: String = chars[key_start..i].iter().collect();
        if key.is_empty()
            || !key
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.'))
        {
            return Err(err(line, format!("invalid property key '{key}'")));
        }
        i += 1; // '='
        if i < chars.len() && chars[i] == '"' {
            i += 1;
            let mut value = String::new();
            let mut closed = false;
            while i < chars.len() {
                match chars[i] {
                    '"' => {
                        closed = true;
                        i += 1;
                        break;
                    }
                    '\\' if i + 1 < chars.len() => {
                        value.push(chars[i + 1]);
                        i += 2;
                    }
                    c => {
                        value.push(c);
                        i += 1;
                    }
                }
            }
            if !closed {
                return Err(err(line, "unterminated quoted value"));
            }
            out.push((key, Value::Str(value)));
        } else {
            let value_start = i;
            while i < chars.len() && chars[i] != ' ' {
                i += 1;
            }
            if value_start == i {
                return Err(err(line, format!("missing value for '{key}'")));
            }
            let token: String = chars[value_start..i].iter().collect();
            out.push((key, Value::parse_bare(&token)));
        }
    }
    Ok(out)
}

/// Parse scene text into a [`Scene`].
pub fn parse_scene(text: &str) -> Result<Scene, ParseError> {
    // Stack of (depth, node) under construction.
    let mut stack: Vec<(usize, Node)> = Vec::new();
    let mut root: Option<Node> = None;

    // Attach a finished node to its parent (or as root).
    fn attach(
        stack: &mut Vec<(usize, Node)>,
        root: &mut Option<Node>,
        depth: usize,
        node: Node,
        line: usize,
    ) -> Result<(), ParseError> {
        if depth == 0 {
            if root.is_some() {
                return Err(err(line, "scene must have exactly one root node"));
            }
            *root = Some(node);
            return Ok(());
        }
        let parent = stack
            .last_mut()
            .ok_or_else(|| err(line, "indented node with no parent"))?;
        if parent.0 != depth - 1 {
            return Err(err(line, "indentation jumps more than one level"));
        }
        if parent.1.children.iter().any(|c| c.name == node.name) {
            return Err(err(
                line,
                format!("duplicate sibling node name '{}'", node.name),
            ));
        }
        parent.1.children.push(node);
        Ok(())
    }

    for (idx, raw) in text.lines().enumerate() {
        let line_no = idx + 1;
        if raw.contains('\t') {
            return Err(err(line_no, "tabs are not allowed; indent with 2 spaces"));
        }
        let trimmed = raw.trim_start_matches(' ');
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = raw.len() - trimmed.len();
        if indent % 2 != 0 {
            return Err(err(line_no, "indentation must be a multiple of 2 spaces"));
        }
        let depth = indent / 2;
        let rest = trimmed
            .strip_prefix("node ")
            .ok_or_else(|| err(line_no, "expected 'node <Name> [key=value ...]'"))?;
        let (name, props_rest) = match rest.find(' ') {
            Some(pos) => (&rest[..pos], &rest[pos + 1..]),
            None => (rest, ""),
        };
        if !valid_name(name) {
            return Err(err(line_no, format!("invalid node name '{name}'")));
        }
        let mut node = Node::new(name);
        for (key, value) in tokenise_properties(props_rest, line_no)? {
            if node.properties.insert(key.clone(), value).is_some() {
                return Err(err(line_no, format!("duplicate property '{key}'")));
            }
        }
        // Close every open node at depth >= this node's depth.
        while let Some((open_depth, _)) = stack.last() {
            if *open_depth < depth {
                break;
            }
            let (closed_depth, closed) = stack.pop().unwrap();
            attach(&mut stack, &mut root, closed_depth, closed, line_no)?;
        }
        if depth > 0 && stack.len() != depth {
            return Err(err(line_no, "indentation jumps more than one level"));
        }
        if depth == 0 && root.is_some() {
            return Err(err(line_no, "scene must have exactly one root node"));
        }
        if depth > 0 {
            // Previous siblings are already attached to the parent,
            // so duplicates are caught on this node's own line.
            if let Some((_, parent)) = stack.last() {
                if parent.children.iter().any(|c| c.name == node.name) {
                    return Err(err(
                        line_no,
                        format!("duplicate sibling node name '{}'", node.name),
                    ));
                }
            }
        }
        stack.push((depth, node));
    }
    // Close everything still open.
    let last_line = text.lines().count().max(1);
    while let Some((depth, node)) = stack.pop() {
        attach(&mut stack, &mut root, depth, node, last_line)?;
    }
    match root {
        Some(root) => Ok(Scene { root }),
        None => Err(err(1, "empty scene: no root node")),
    }
}
