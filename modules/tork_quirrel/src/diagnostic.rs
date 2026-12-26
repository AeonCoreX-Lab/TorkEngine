//! Maps raw Quirrel compiler/runtime messages into TorkEngine's
//! uniform diagnostic format with stable codes.
//!
//! Two raw shapes are recognised:
//! - `ai/patrol.nut:12:5: error: message` (host/editor style)
//! - `ai/patrol.nut line = (12) column = (5) : error message`
//!   (Squirrel-family compiler error handler style)
//!
//! Anything else is kept whole as an error diagnostic rather than
//! dropped. Codes: `TQR001` parse, `TQR002` type, `TQR003`
//! binding, `TQR004` sandbox, `TQR005` runtime, `TQR006`
//! generator/coroutine, `TQR000` unknown.

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
    Note,
}
impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Parse,
    Type,
    Binding,
    Sandbox,
    Runtime,
    Generator,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub category: Category,
    pub file: String,
    pub line: u32,
    pub column: u32,
    pub message: String,
}
impl Diagnostic {
    pub fn code(&self) -> &'static str {
        match self.category {
            Category::Parse => "TQR001",
            Category::Type => "TQR002",
            Category::Binding => "TQR003",
            Category::Sandbox => "TQR004",
            Category::Runtime => "TQR005",
            Category::Generator => "TQR006",
            Category::Unknown => "TQR000",
        }
    }
    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}[{}]: {} ({}:{}:{})",
            self.severity.as_str(),
            self.code(),
            self.message,
            self.file,
            self.line,
            self.column
        )
    }
}

fn categorize(message: &str) -> Category {
    let m = message.to_ascii_lowercase();
    if m.contains("yield") || m.contains("generator") || m.contains("resume") {
        Category::Generator
    } else if m.contains("syntax")
        || m.contains("parse")
        || m.contains("unexpected")
        || m.contains("expected")
    {
        Category::Parse
    } else if m.contains("stack overflow")
        || m.contains("fuel")
        || m.contains("memory limit")
        || m.contains("time limit")
        || m.contains("sandbox")
    {
        Category::Sandbox
    } else if m.contains("does not exist")
        || m.contains("unknown")
        || m.contains("undefined")
        || m.contains("not found")
        || m.contains("the index")
    {
        Category::Binding
    } else if m.contains("type")
        || m.contains("cannot convert")
        || m.contains("arith")
        || m.contains("compare")
        || m.contains("instanceof")
    {
        Category::Type
    } else if m.contains("division by zero")
        || m.contains("runtime")
        || m.contains("throw")
        || m.contains("exception")
    {
        Category::Runtime
    } else {
        Category::Unknown
    }
}

fn split_severity(tail: &str) -> (Severity, &str) {
    let tail = tail.trim().trim_start_matches(':').trim();
    for (prefix, severity) in [
        ("error:", Severity::Error),
        ("error", Severity::Error),
        ("warning:", Severity::Warning),
        ("warning", Severity::Warning),
        ("note:", Severity::Note),
        ("note", Severity::Note),
    ] {
        if let Some(rest) = tail.strip_prefix(prefix) {
            // Require a boundary so "errors in table" stays a message.
            if rest.is_empty() || rest.starts_with([' ', ':', '\t']) {
                return (severity, rest.trim().trim_start_matches(':').trim());
            }
        }
    }
    (Severity::Error, tail)
}

/// Parse `... line = (12) column = (5) : message` if present.
fn map_squirrel_style(raw: &str) -> Option<Diagnostic> {
    let (file, rest) = raw.split_once(" line = (")?;
    if !file.trim().ends_with(".nut") {
        return None;
    }
    let (line, rest) = rest.split_once(')')?;
    let line: u32 = line.trim().parse().ok()?;
    let (column, tail) = match rest.trim().strip_prefix("column = (") {
        Some(r) => {
            let (col, tail) = r.split_once(')')?;
            (col.trim().parse::<u32>().ok()?, tail)
        }
        None => (0, rest),
    };
    let (severity, message) = split_severity(tail);
    Some(Diagnostic {
        severity,
        category: categorize(message),
        file: file.trim().to_string(),
        line,
        column,
        message: message.to_string(),
    })
}

pub fn map_raw(raw: &str) -> Diagnostic {
    let raw = raw.trim();
    if let Some(d) = map_squirrel_style(raw) {
        return d;
    }
    let mut parts = raw.splitn(4, ':');
    let file = parts.next().unwrap_or("").trim();
    let line = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    if let (true, Some(line)) = (file.ends_with(".nut"), line) {
        let rest: Vec<&str> = raw.splitn(4, ':').collect();
        let (column, tail) = match rest.get(2).and_then(|s| s.trim().parse::<u32>().ok()) {
            Some(col) => (col, rest.get(3).copied().unwrap_or("")),
            None => {
                let idx = raw.match_indices(':').nth(1).map(|(i, _)| i + 1).unwrap_or(raw.len());
                (0, &raw[idx..])
            }
        };
        let (severity, message) = split_severity(tail);
        return Diagnostic {
            severity,
            category: categorize(message),
            file: file.to_string(),
            line,
            column,
            message: message.to_string(),
        };
    }
    Diagnostic {
        severity: Severity::Error,
        category: categorize(raw),
        file: "<unknown>".into(),
        line: 0,
        column: 0,
        message: raw.to_string(),
    }
}

pub fn map_all<'a>(lines: impl IntoIterator<Item = &'a str>) -> Vec<Diagnostic> {
    lines.into_iter().filter(|l| !l.trim().is_empty()).map(map_raw).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_both_raw_shapes() {
        let d = map_raw("ai/patrol.nut:12:5: error: the index 'teleport' does not exist");
        assert_eq!(d.category, Category::Binding);
        assert_eq!(
            d.to_string(),
            "error[TQR003]: the index 'teleport' does not exist (ai/patrol.nut:12:5)"
        );

        let s = map_raw("main.nut line = (7) column = (3) : error syntax error near '}'");
        assert_eq!(s.category, Category::Parse);
        assert_eq!((s.line, s.column), (7, 3));
        assert_eq!(s.code(), "TQR001");

        let g = map_raw("main.nut:20:9: error: cannot resume a dead generator");
        assert_eq!(g.category, Category::Generator);
        assert_eq!(g.code(), "TQR006");

        let w = map_raw("main.nut:3: warning: unused local variable");
        assert_eq!(w.severity, Severity::Warning);
        assert_eq!(w.line, 3);

        let raw = map_raw("something exploded");
        assert!(raw.is_error());
        assert_eq!(raw.file, "<unknown>");
        assert_eq!(map_all(["", "main.nut:1:1: error: stack overflow"]).len(), 1);
        assert_eq!(map_raw("main.nut:1:1: error: stack overflow").category, Category::Sandbox);
    }
}
