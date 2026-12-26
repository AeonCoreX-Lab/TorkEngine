use crate::error::{Error, Result};
use crate::mode::ExecutionMode;
use crate::types::{is_ident, Signature};
use std::collections::BTreeSet;

/// Script module manifest. Strict `key = value` text; unknown or
/// duplicate keys are errors (no silent partial acceptance).
///
/// ```text
/// name = gameplay_ai
/// version = 1.2.3
/// entry = main.das
/// mode = hybrid
/// sources = main.das, ai/patrol.das
/// imports = fn log(string), fn spawn(entity, vec3) -> bool
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptManifest {
    pub name: String,
    pub version: (u32, u32, u32),
    pub entry: String,
    pub mode: Option<ExecutionMode>,
    pub sources: Vec<String>,
    /// Host functions the script requires; checked against the
    /// binding registry before any compile is queued.
    pub imports: Vec<Signature>,
}

fn check_source_path(p: &str) -> Result<()> {
    if !p.ends_with(".das") || p.starts_with('/') || p.split('/').any(|c| c == ".." || c.is_empty()) {
        return Err(Error::Manifest(format!(
            "invalid source path `{p}` (relative .das path, no `..`)"
        )));
    }
    Ok(())
}

impl ScriptManifest {
    pub fn parse(text: &str) -> Result<Self> {
        let (mut name, mut version, mut entry, mut mode) = (None, None, None, None);
        let (mut sources, mut imports) = (Vec::new(), Vec::new());
        let mut seen = BTreeSet::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line
                .split_once('=')
                .ok_or_else(|| Error::Manifest(format!("line {}: expected `key = value`", i + 1)))?;
            let (key, value) = (key.trim(), value.trim());
            if !seen.insert(key.to_string()) {
                return Err(Error::Manifest(format!("duplicate key `{key}`")));
            }
            match key {
                "name" => {
                    if !is_ident(value) {
                        return Err(Error::Manifest(format!("invalid module name `{value}`")));
                    }
                    name = Some(value.to_string());
                }
                "version" => {
                    let parts: Vec<&str> = value.split('.').collect();
                    let parse = |s: &str| s.parse::<u32>().ok();
                    version = match parts.as_slice() {
                        [a, b, c] => match (parse(a), parse(b), parse(c)) {
                            (Some(a), Some(b), Some(c)) => Some((a, b, c)),
                            _ => None,
                        },
                        _ => None,
                    };
                    if version.is_none() {
                        return Err(Error::Manifest(format!("invalid version `{value}` (MAJOR.MINOR.PATCH)")));
                    }
                }
                "entry" => {
                    check_source_path(value)?;
                    entry = Some(value.to_string());
                }
                "mode" => mode = Some(value.parse()?),
                "sources" => {
                    for p in value.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                        check_source_path(p)?;
                        if sources.iter().any(|s: &String| s == p) {
                            return Err(Error::Manifest(format!("duplicate source `{p}`")));
                        }
                        sources.push(p.to_string());
                    }
                }
                "imports" => {
                    // Signatures contain commas inside parens; split on
                    // top-level commas only.
                    let mut depth = 0i32;
                    let mut cur = String::new();
                    let mut parts = Vec::new();
                    for ch in value.chars() {
                        match ch {
                            '(' => depth += 1,
                            ')' => depth -= 1,
                            ',' if depth == 0 => {
                                parts.push(std::mem::take(&mut cur));
                                continue;
                            }
                            _ => {}
                        }
                        cur.push(ch);
                    }
                    if !cur.trim().is_empty() {
                        parts.push(cur);
                    }
                    for p in parts {
                        imports.push(p.trim().parse()?);
                    }
                }
                other => return Err(Error::Manifest(format!("unknown key `{other}`"))),
            }
        }
        let name = name.ok_or_else(|| Error::Manifest("missing `name`".into()))?;
        let version = version.ok_or_else(|| Error::Manifest("missing `version`".into()))?;
        let entry = entry.unwrap_or_else(|| "main.das".to_string());
        if sources.is_empty() {
            sources.push(entry.clone());
        } else if !sources.contains(&entry) {
            return Err(Error::Manifest(format!("entry `{entry}` is not listed in sources")));
        }
        Ok(Self { name, version, entry, mode, sources, imports })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const GOOD: &str = "name = gameplay_ai\nversion = 1.2.3\nentry = main.das\nmode = hybrid\nsources = main.das, ai/patrol.das\nimports = fn log(string), fn spawn(entity, vec3) -> bool\n";
    #[test]
    fn parses() {
        let m = ScriptManifest::parse(GOOD).unwrap();
        assert_eq!(m.name, "gameplay_ai");
        assert_eq!(m.version, (1, 2, 3));
        assert_eq!(m.sources.len(), 2);
        assert_eq!(m.imports.len(), 2);
        assert_eq!(m.mode, Some(ExecutionMode::Hybrid));
    }
    #[test]
    fn rejects() {
        assert!(ScriptManifest::parse("name = x\nversion = 1.0\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nbogus = 1\n").is_err());
        assert!(ScriptManifest::parse("name = x\nname = y\nversion = 1.0.0\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nentry = ../evil.das\n").is_err());
        assert!(ScriptManifest::parse("name = x\nversion = 1.0.0\nentry = main.lua\n").is_err());
        assert!(ScriptManifest::parse("version = 1.0.0\n").is_err());
    }
}
