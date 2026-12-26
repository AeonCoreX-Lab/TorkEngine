use crate::error::{Error, Result};
use crate::sandbox::is_ident;
use std::collections::BTreeSet;

/// Script module manifest. Strict `key = value` text; unknown or
/// duplicate keys are errors (no silent partial acceptance).
///
/// ```text
/// name = gameplay_ai
/// version = 1.2.3
/// entry = main.lua
/// sources = main.lua, ai/patrol.lua
/// imports = log, spawn_entity
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptManifest {
    pub name: String,
    pub version: (u32, u32, u32),
    pub entry: String,
    pub sources: Vec<String>,
    /// Host functions the script requires; each must be whitelisted
    /// in the binding registry before the script may load.
    pub imports: Vec<String>,
}

fn check_source_path(p: &str) -> Result<()> {
    if !p.ends_with(".lua")
        || p.starts_with('/')
        || p.contains('\\')
        || p.split('/').any(|c| c == ".." || c == "." || c.is_empty())
    {
        return Err(Error::Manifest(format!(
            "invalid source path `{p}` (relative .lua path, no `..`)"
        )));
    }
    Ok(())
}

fn parse_list(value: &str) -> Vec<String> {
    if value.is_empty() {
        Vec::new()
    } else {
        value.split(',').map(|s| s.trim().to_string()).collect()
    }
}

impl ScriptManifest {
    pub fn parse(text: &str) -> Result<Self> {
        let (mut name, mut version, mut entry) = (None, None, None);
        let (mut sources, mut imports) = (Vec::new(), Vec::new());
        let mut seen = BTreeSet::new();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let (key, value) = line.split_once('=').ok_or_else(|| {
                Error::Manifest(format!("line {}: expected `key = value`", i + 1))
            })?;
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
                    let num = |s: &str| s.parse::<u32>().ok();
                    version = match parts.as_slice() {
                        [a, b, c] => match (num(a), num(b), num(c)) {
                            (Some(a), Some(b), Some(c)) => Some((a, b, c)),
                            _ => None,
                        },
                        _ => None,
                    };
                    if version.is_none() {
                        return Err(Error::Manifest(format!(
                            "invalid version `{value}` (expected x.y.z)"
                        )));
                    }
                }
                "entry" => {
                    check_source_path(value)?;
                    entry = Some(value.to_string());
                }
                "sources" => {
                    sources = parse_list(value);
                    for s in &sources {
                        check_source_path(s)?;
                    }
                    let unique: BTreeSet<&String> = sources.iter().collect();
                    if unique.len() != sources.len() {
                        return Err(Error::Manifest("duplicate source path".into()));
                    }
                }
                "imports" => {
                    imports = parse_list(value);
                    for imp in &imports {
                        if !is_ident(imp) {
                            return Err(Error::Manifest(format!(
                                "invalid imported host function name `{imp}`"
                            )));
                        }
                    }
                    let unique: BTreeSet<&String> = imports.iter().collect();
                    if unique.len() != imports.len() {
                        return Err(Error::Manifest("duplicate import".into()));
                    }
                }
                other => {
                    return Err(Error::Manifest(format!("unknown key `{other}`")));
                }
            }
        }
        let name = name.ok_or_else(|| Error::Manifest("missing `name`".into()))?;
        let version = version.ok_or_else(|| Error::Manifest("missing `version`".into()))?;
        let entry = entry.ok_or_else(|| Error::Manifest("missing `entry`".into()))?;
        if sources.is_empty() {
            sources.push(entry.clone());
        }
        if !sources.contains(&entry) {
            return Err(Error::Manifest(format!(
                "entry `{entry}` is not listed in sources"
            )));
        }
        Ok(Self { name, version, entry, sources, imports })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ok_and_strict() {
        let m = ScriptManifest::parse(
            "name = ai\nversion = 0.2.1\nentry = main.lua\nsources = main.lua, ai/patrol.lua\nimports = log, spawn\n",
        )
        .unwrap();
        assert_eq!(m.version, (0, 2, 1));
        assert_eq!(m.imports, vec!["log", "spawn"]);
        assert!(ScriptManifest::parse("name = ai\nversion = 1.0.0\nentry = ../evil.lua\n").is_err());
        assert!(ScriptManifest::parse("name = ai\nversion = 1.0.0\nentry = main.lua\nbogus = 1\n").is_err());
        assert!(ScriptManifest::parse("name = ai\nname = ai2\nversion = 1.0.0\nentry = main.lua\n").is_err());
        assert!(ScriptManifest::parse("name = ai\nversion = 1.0\nentry = main.lua\n").is_err());
    }
}
