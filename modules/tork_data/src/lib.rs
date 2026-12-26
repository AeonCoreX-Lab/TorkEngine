//! tork_data — data-driven content blocks for TorkEngine.
//!
//! Godot has no first-class data-block system; Dagor's blk files drive
//! most game content. This is an own implementation of that idea:
//! typed parameters, nested blocks, template inheritance, hot-reload
//! diffing. No Dagor code used (BSD-3 study only, see licence audit).
//!
//! Format:
//! ```text
//! animal {
//!   name:t="lion"
//!   speed:r=12.5
//!   legs:i=4
//!   nocturnal:b=false
//!   home:p3=1, 2, 3
//!   tint:c=255, 180, 0, 255
//!   diet {
//!     meat:r=8.0
//!   }
//! }
//! cub : animal {
//!   speed:r=6.0
//! }
//! ```

use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Real(f64),
    Bool(bool),
    Text(String),
    Point2([f64; 2]),
    Point3([f64; 3]),
    Color([u8; 4]),
}

impl Value {
    pub fn as_int(&self) -> Option<i64> {
        match self { Value::Int(v) => Some(*v), Value::Real(v) => Some(*v as i64), _ => None }
    }
    pub fn as_real(&self) -> Option<f64> {
        match self { Value::Real(v) => Some(*v), Value::Int(v) => Some(*v as f64), _ => None }
    }
    pub fn as_bool(&self) -> Option<bool> {
        match self { Value::Bool(v) => Some(*v), _ => None }
    }
    pub fn as_text(&self) -> Option<&str> {
        match self { Value::Text(v) => Some(v), _ => None }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Block {
    pub name: String,
    pub parent: Option<String>,
    pub params: Vec<(String, Value)>,
    pub children: Vec<Block>,
}

impl Block {
    pub fn get(&self, key: &str) -> Option<&Value> {
        self.params.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn get_int(&self, key: &str, default: i64) -> i64 {
        self.get(key).and_then(Value::as_int).unwrap_or(default)
    }
    pub fn get_real(&self, key: &str, default: f64) -> f64 {
        self.get(key).and_then(Value::as_real).unwrap_or(default)
    }
    pub fn get_bool(&self, key: &str, default: bool) -> bool {
        self.get(key).and_then(Value::as_bool).unwrap_or(default)
    }
    pub fn get_text<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.get(key).and_then(Value::as_text).unwrap_or(default)
    }
    pub fn child(&self, name: &str) -> Option<&Block> {
        self.children.iter().find(|c| c.name == name)
    }
    /// Deep merge: `other` params/children override self (inheritance).
    pub fn merged_over(&self, base: &Block) -> Block {
        let mut out = base.clone();
        out.name = self.name.clone();
        out.parent = self.parent.clone();
        for (k, v) in &self.params {
            if let Some(slot) = out.params.iter_mut().find(|(ek, _)| ek == k) {
                slot.1 = v.clone();
            } else {
                out.params.push((k.clone(), v.clone()));
            }
        }
        for child in &self.children {
            if let Some(existing) = out.children.iter_mut().find(|c| c.name == child.name) {
                *existing = child.merged_over(existing);
            } else {
                out.children.push(child.clone());
            }
        }
        out
    }
}

#[derive(Debug, Clone, PartialEq)]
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

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    _src: &'a str,
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<char> { self.chars.get(self.pos).copied() }
    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += 1;
        if c == '\n' { self.line += 1; }
        Some(c)
    }
    fn skip_ws_comments(&mut self) {
        loop {
            match self.peek() {
                Some(c) if c.is_whitespace() => { self.bump(); }
                Some('/') if self.chars.get(self.pos + 1) == Some(&'/') => {
                    while let Some(c) = self.bump() { if c == '\n' { break; } }
                }
                _ => break,
            }
        }
    }
    fn ident(&mut self) -> Result<String, ParseError> {
        self.skip_ws_comments();
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || c == '_' || c == '-' || c == '.' {
                s.push(c);
                self.bump();
            } else { break; }
        }
        if s.is_empty() {
            Err(ParseError { line: self.line, message: "expected identifier".into() })
        } else { Ok(s) }
    }
    fn expect(&mut self, want: char) -> Result<(), ParseError> {
        self.skip_ws_comments();
        if self.bump() == Some(want) { Ok(()) }
        else { Err(ParseError { line: self.line, message: format!("expected '{want}'") }) }
    }
    fn value(&mut self, ty: &str) -> Result<Value, ParseError> {
        self.skip_ws_comments();
        let err = |line: usize, m: &str| ParseError { line, message: m.into() };
        match ty {
            "t" => {
                if self.bump() != Some('"') { return Err(err(self.line, "expected string")); }
                let mut s = String::new();
                loop {
                    match self.bump() {
                        None => return Err(err(self.line, "unterminated string")),
                        Some('"') => break,
                        Some('\\') => match self.bump() {
                            Some('n') => s.push('\n'),
                            Some('t') => s.push('\t'),
                            Some(c) => s.push(c),
                            None => return Err(err(self.line, "unterminated escape")),
                        },
                        Some(c) => s.push(c),
                    }
                }
                Ok(Value::Text(s))
            }
            "b" => {
                let word = self.ident()?;
                match word.as_str() {
                    "true" | "yes" => Ok(Value::Bool(true)),
                    "false" | "no" => Ok(Value::Bool(false)),
                    _ => Err(err(self.line, "expected boolean")),
                }
            }
            "i" => {
                let tok = self.number_token();
                tok.parse::<i64>().map(Value::Int)
                    .map_err(|_| err(self.line, "expected integer"))
            }
            "r" => {
                let tok = self.number_token();
                tok.parse::<f64>().map(Value::Real)
                    .map_err(|_| err(self.line, "expected real"))
            }
            "p2" | "p3" => {
                let n = if ty == "p2" { 2 } else { 3 };
                let mut parts = Vec::new();
                for i in 0..n {
                    if i > 0 { self.expect(',')?; }
                    self.skip_ws_comments();
                    let tok = self.number_token();
                    parts.push(tok.parse::<f64>()
                        .map_err(|_| err(self.line, "expected point component"))?);
                }
                if n == 2 { Ok(Value::Point2([parts[0], parts[1]])) }
                else { Ok(Value::Point3([parts[0], parts[1], parts[2]])) }
            }
            "c" => {
                let mut parts = [255u8; 4];
                for i in 0..4 {
                    if i > 0 {
                        self.skip_ws_comments();
                        if self.peek() != Some(',') { break; }
                        self.bump();
                        self.skip_ws_comments();
                    }
                    let tok = self.number_token();
                    if tok.is_empty() { break; }
                    parts[i] = tok.parse::<i64>()
                        .map_err(|_| err(self.line, "expected color component"))?
                        .clamp(0, 255) as u8;
                }
                Ok(Value::Color(parts))
            }
            other => Err(err(self.line, &format!("unknown type '{other}'"))),
        }
    }
    fn number_token(&mut self) -> String {
        self.skip_ws_comments();
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E') {
                s.push(c);
                self.bump();
            } else { break; }
        }
        s
    }
    fn block(&mut self) -> Result<Block, ParseError> {
        let name = self.ident()?;
        self.skip_ws_comments();
        let parent = if self.peek() == Some(':') {
            self.bump();
            Some(self.ident()?)
        } else { None };
        self.expect('{')?;
        let mut block = Block { name, parent, ..Default::default() };
        loop {
            self.skip_ws_comments();
            match self.peek() {
                Some('}') => { self.bump(); break; }
                None => return Err(ParseError { line: self.line, message: "unterminated block".into() }),
                _ => {}
            }
            // Look ahead: `ident : type =` param vs `ident {` / `ident : parent {` child.
            let save = (self.pos, self.line);
            let key = self.ident()?;
            self.skip_ws_comments();
            if self.peek() == Some(':') {
                self.bump();
                let ty = self.ident()?;
                self.skip_ws_comments();
                if self.peek() == Some('=') {
                    self.bump();
                    let v = self.value(&ty)?;
                    block.params.push((key, v));
                    continue;
                }
                // child with parent
                self.pos = save.0; self.line = save.1;
                block.children.push(self.block()?);
            } else if self.peek() == Some('{') {
                self.pos = save.0; self.line = save.1;
                block.children.push(self.block()?);
            } else {
                return Err(ParseError { line: self.line, message: format!("expected ':' or '{{' after '{key}'") });
            }
        }
        Ok(block)
    }
}

/// Parse a whole data file into top-level blocks.
pub fn parse(src: &str) -> Result<Vec<Block>, ParseError> {
    let mut p = Parser { chars: src.chars().collect(), pos: 0, line: 1, _src: src };
    let mut blocks = Vec::new();
    loop {
        p.skip_ws_comments();
        if p.peek().is_none() { break; }
        blocks.push(p.block()?);
    }
    Ok(blocks)
}

/// Template registry with inheritance resolution and hot-reload diff.
#[derive(Default)]
pub struct Registry {
    templates: HashMap<String, Block>,
    resolved: HashMap<String, Block>,
}

impl Registry {
    pub fn new() -> Self { Self::default() }

    /// Load blocks; returns names whose resolved form changed
    /// (hot-reload signal for live objects).
    pub fn load(&mut self, blocks: Vec<Block>) -> Vec<String> {
        for b in blocks {
            self.templates.insert(b.name.clone(), b);
        }
        let mut changed = Vec::new();
        let names: Vec<String> = self.templates.keys().cloned().collect();
        for name in names {
            if let Some(resolved) = self.resolve(&name, 0) {
                if self.resolved.get(&name) != Some(&resolved) {
                    changed.push(name.clone());
                    self.resolved.insert(name, resolved);
                }
            }
        }
        changed.sort();
        changed
    }

    fn resolve(&self, name: &str, depth: usize) -> Option<Block> {
        if depth > 32 { return None; } // inheritance cycle guard
        let block = self.templates.get(name)?;
        match &block.parent {
            None => Some(block.clone()),
            Some(parent) => {
                let base = self.resolve(parent, depth + 1)?;
                Some(block.merged_over(&base))
            }
        }
    }

    pub fn get(&self, name: &str) -> Option<&Block> {
        self.resolved.get(name)
    }
    pub fn names(&self) -> Vec<&str> {
        let mut n: Vec<&str> = self.resolved.keys().map(String::as_str).collect();
        n.sort();
        n
    }
}
