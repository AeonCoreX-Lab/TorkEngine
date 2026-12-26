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
    Unknown,
}

/// One compiler/runtime diagnostic in TorkEngine's uniform format,
/// mapped from whatever the native daslang compiler emits.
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
            Category::Parse => "TDAS001",
            Category::Type => "TDAS002",
            Category::Binding => "TDAS003",
            Category::Sandbox => "TDAS004",
            Category::Runtime => "TDAS005",
            Category::Unknown => "TDAS000",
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
    if m.contains("syntax") || m.contains("parse") || m.contains("unexpected token") {
        Category::Parse
    } else if m.contains("type") || m.contains("cannot convert") || m.contains("mismatch") {
        Category::Type
    } else if m.contains("unknown function") || m.contains("not found") || m.contains("undefined") {
        Category::Binding
    } else if m.contains("fuel") || m.contains("memory limit") || m.contains("time limit") {
        Category::Sandbox
    } else if m.contains("panic") || m.contains("runtime") || m.contains("division by zero") {
        Category::Runtime
    } else {
        Category::Unknown
    }
}

/// Map a raw compiler line of the form
/// `path.das:12:5: error: message` (column and severity optional)
/// into a `Diagnostic`. Unparseable lines are kept whole as an
/// error diagnostic rather than dropped.
pub fn map_raw(raw: &str) -> Diagnostic {
    let raw = raw.trim();
    let mut parts = raw.splitn(4, ':');
    let file = parts.next().unwrap_or("").trim();
    let line = parts.next().and_then(|s| s.trim().parse::<u32>().ok());
    if let (true, Some(line)) = (file.ends_with(".das"), line) {
        let rest: Vec<&str> = raw.splitn(4, ':').collect();
        // rest = [file, line, maybe-column-or-severity, maybe-message]
        let (column, tail) = match rest.get(2).and_then(|s| s.trim().parse::<u32>().ok()) {
            Some(col) => (col, rest.get(3).copied().unwrap_or("")),
            None => (0, {
                // Re-join from the third field onward.
                let idx = raw.match_indices(':').nth(1).map(|(i, _)| i + 1).unwrap_or(raw.len());
                &raw[idx..]
            }),
        };
        let tail = tail.trim();
        let (severity, message) = if let Some(m) = tail.strip_prefix("error:") {
            (Severity::Error, m.trim())
        } else if let Some(m) = tail.strip_prefix("warning:") {
            (Severity::Warning, m.trim())
        } else if let Some(m) = tail.strip_prefix("note:") {
            (Severity::Note, m.trim())
        } else {
            (Severity::Error, tail)
        };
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
    fn mapping() {
        let d = map_raw("ai/patrol.das:12:5: error: unknown function `teleport`");
        assert_eq!(d.category, Category::Binding);
        assert_eq!(d.to_string(), "error[TDAS003]: unknown function `teleport` (ai/patrol.das:12:5)");
        let w = map_raw("main.das:3: warning: unused variable");
        assert_eq!(w.severity, Severity::Warning);
        assert_eq!(w.line, 3);
        let raw = map_raw("something exploded");
        assert!(raw.is_error());
        assert_eq!(raw.file, "<unknown>");
        assert_eq!(map_all(["", "main.das:1:1: error: syntax error"]).len(), 1);
    }
}
