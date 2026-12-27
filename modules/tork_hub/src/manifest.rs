//! Module manifest format (`hub/modules/<name>.toml` in an index,
//! or `module.toml` inside a downloaded pack).
//!
//! ```toml
//! [module]
//! name = "tork_vehicle"
//! version = "0.1.0"
//! description = "Vehicle physics Gem"
//! licence = "MIT"
//! tier = "runtime"            # or "compile-time"
//! default_enabled = false
//! never_default = false       # true for restricted backends
//!
//! [compatibility]
//! engine = "0.1.x"
//! platforms = ["linux-x86_64", "windows-x86_64", "android-arm64"]
//!
//! [dependencies]
//! tork_physics = ">=0.1.0"
//!
//! [build]
//! distribution = "prebuilt"   # prebuilt | source | builtin
//! artifact = "tork-vehicle-linux-x64.tar.gz"
//! url = "https://example.invalid/tork-vehicle-linux-x64.tar.gz"
//! sha256 = "<64 hex chars>"
//! size_bytes = 123456
//! ```
//!
//! The parser accepts the TOML subset above (sections, strings,
//! booleans, integers, string arrays, `#` comments) so the crate
//! stays dependency-free. Unknown keys are an error, not silently
//! ignored: a misspelled `never_default` must never pass.

use crate::version::{Version, VersionReq};
use std::collections::BTreeMap;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Runtime,
    CompileTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Distribution {
    /// Download a CI-built pack; no local build.
    Prebuilt,
    /// Build from pinned source.
    Source,
    /// Ships inside the engine base; nothing to download.
    Builtin,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Manifest {
    pub name: String,
    pub version: Version,
    pub description: String,
    pub licence: String,
    pub tier: Tier,
    pub default_enabled: bool,
    /// Restricted components (for example FleX/XeSS-class backends)
    /// must never become a default. The resolver refuses to enable
    /// such a module implicitly through a dependency.
    pub never_default: bool,
    pub engine_req: VersionReq,
    pub platforms: Vec<String>,
    pub dependencies: BTreeMap<String, VersionReq>,
    pub distribution: Distribution,
    pub artifact: Option<String>,
    pub url: Option<String>,
    pub sha256: Option<String>,
    pub size_bytes: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ManifestError(pub String);

impl fmt::Display for ManifestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "manifest error: {}", self.0)
    }
}
impl std::error::Error for ManifestError {}

fn err<T>(msg: impl Into<String>) -> Result<T, ManifestError> {
    Err(ManifestError(msg.into()))
}

#[derive(Debug, Clone)]
enum Value {
    Str(String),
    Bool(bool),
    Int(u64),
    Array(Vec<String>),
}

fn strip_comment(line: &str) -> &str {
    let mut in_str = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => in_str = !in_str,
            '#' if !in_str => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_value(raw: &str) -> Result<Value, ManifestError> {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('"') {
        let inner = rest
            .strip_suffix('"')
            .ok_or_else(|| ManifestError(format!("unterminated string {s}")))?;
        if inner.contains('"') {
            return err(format!("embedded quote in string {s}"));
        }
        return Ok(Value::Str(inner.to_string()));
    }
    match s {
        "true" => return Ok(Value::Bool(true)),
        "false" => return Ok(Value::Bool(false)),
        _ => {}
    }
    if let Some(rest) = s.strip_prefix('[') {
        let inner = rest
            .strip_suffix(']')
            .ok_or_else(|| ManifestError(format!("unterminated array {s}")))?;
        let mut items = Vec::new();
        for part in inner.split(',') {
            let part = part.trim();
            if part.is_empty() {
                continue;
            }
            match parse_value(part)? {
                Value::Str(v) => items.push(v),
                _ => return err(format!("only string arrays are supported: {s}")),
            }
        }
        return Ok(Value::Array(items));
    }
    s.replace('_', "")
        .parse::<u64>()
        .map(Value::Int)
        .map_err(|_| ManifestError(format!("unsupported value {s}")))
}

type Table = BTreeMap<String, BTreeMap<String, Value>>;

fn parse_table(text: &str) -> Result<Table, ManifestError> {
    let mut table: Table = BTreeMap::new();
    let mut section = String::new();
    for (lineno, raw_line) in text.lines().enumerate() {
        let line = strip_comment(raw_line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            let name = rest
                .strip_suffix(']')
                .ok_or_else(|| ManifestError(format!("line {}: bad section", lineno + 1)))?
                .trim();
            if name.is_empty() {
                return err(format!("line {}: empty section", lineno + 1));
            }
            section = name.to_string();
            table.entry(section.clone()).or_default();
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| ManifestError(format!("line {}: expected key = value", lineno + 1)))?;
        if section.is_empty() {
            return err(format!("line {}: key outside any section", lineno + 1));
        }
        let key = key.trim().to_string();
        let entry = table.entry(section.clone()).or_default();
        if entry.contains_key(&key) {
            return err(format!("duplicate key {section}.{key}"));
        }
        entry.insert(key, parse_value(value)?);
    }
    Ok(table)
}

fn take_str(
    table: &mut Table,
    section: &str,
    key: &str,
    required: bool,
) -> Result<Option<String>, ManifestError> {
    match table.get_mut(section).and_then(|s| s.remove(key)) {
        Some(Value::Str(v)) => Ok(Some(v)),
        Some(_) => err(format!("{section}.{key} must be a string")),
        None if required => err(format!("missing {section}.{key}")),
        None => Ok(None),
    }
}

fn take_bool(table: &mut Table, section: &str, key: &str, default: bool) -> Result<bool, ManifestError> {
    match table.get_mut(section).and_then(|s| s.remove(key)) {
        Some(Value::Bool(v)) => Ok(v),
        Some(_) => err(format!("{section}.{key} must be a boolean")),
        None => Ok(default),
    }
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let mut table = parse_table(text)?;

        let name = take_str(&mut table, "module", "name", true)?.unwrap();
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        {
            return err(format!("invalid module name '{name}'"));
        }
        let version_raw = take_str(&mut table, "module", "version", true)?.unwrap();
        let version = Version::parse(&version_raw).map_err(ManifestError)?;
        let description = take_str(&mut table, "module", "description", false)?.unwrap_or_default();
        let licence = take_str(&mut table, "module", "licence", true)?.unwrap();
        if licence.trim().is_empty() {
            return err("module.licence must not be empty (licence-first rule)");
        }
        let tier = match take_str(&mut table, "module", "tier", false)?.as_deref() {
            None | Some("runtime") => Tier::Runtime,
            Some("compile-time") => Tier::CompileTime,
            Some(other) => return err(format!("unknown tier '{other}'")),
        };
        let default_enabled = take_bool(&mut table, "module", "default_enabled", false)?;
        let never_default = take_bool(&mut table, "module", "never_default", false)?;
        if never_default && default_enabled {
            return err(format!(
                "module '{name}' is never_default but default_enabled is true"
            ));
        }

        let engine_raw = take_str(&mut table, "compatibility", "engine", true)?.unwrap();
        let engine_req = VersionReq::parse(&engine_raw).map_err(ManifestError)?;
        let platforms = match table
            .get_mut("compatibility")
            .and_then(|s| s.remove("platforms"))
        {
            Some(Value::Array(v)) => v,
            Some(_) => return err("compatibility.platforms must be a string array"),
            None => Vec::new(),
        };

        let mut dependencies = BTreeMap::new();
        if let Some(deps) = table.remove("dependencies") {
            for (dep_name, value) in deps {
                match value {
                    Value::Str(req) => {
                        dependencies.insert(
                            dep_name,
                            VersionReq::parse(&req).map_err(ManifestError)?,
                        );
                    }
                    _ => return err(format!("dependencies.{dep_name} must be a version string")),
                }
            }
        }
        if dependencies.contains_key(&name) {
            return err(format!("module '{name}' depends on itself"));
        }

        let distribution = match take_str(&mut table, "build", "distribution", false)?.as_deref() {
            None | Some("prebuilt") => Distribution::Prebuilt,
            Some("source") => Distribution::Source,
            Some("builtin") => Distribution::Builtin,
            Some(other) => return err(format!("unknown distribution '{other}'")),
        };
        let artifact = take_str(&mut table, "build", "artifact", false)?;
        let url = take_str(&mut table, "build", "url", false)?;
        let sha256 = take_str(&mut table, "build", "sha256", false)?;
        if let Some(digest) = &sha256 {
            if digest.len() != 64 || !digest.chars().all(|c| c.is_ascii_hexdigit()) {
                return err("build.sha256 must be 64 hex characters");
            }
        }
        if distribution == Distribution::Prebuilt && sha256.is_none() {
            return err(format!(
                "module '{name}' is prebuilt but has no build.sha256 checksum"
            ));
        }
        let size_bytes = match table.get_mut("build").and_then(|s| s.remove("size_bytes")) {
            Some(Value::Int(v)) => Some(v),
            Some(_) => return err("build.size_bytes must be an integer"),
            None => None,
        };

        // Anything left over is a typo or an unsupported key.
        for (section, keys) in &table {
            if let Some(key) = keys.keys().next() {
                return err(format!("unknown key {section}.{key}"));
            }
        }

        Ok(Self {
            name,
            version,
            description,
            licence,
            tier,
            default_enabled,
            never_default,
            engine_req,
            platforms,
            dependencies,
            distribution,
            artifact,
            url,
            sha256: sha256.map(|s| s.to_ascii_lowercase()),
            size_bytes,
        })
    }

    /// Serialise back to the manifest format (deterministic order).
    pub fn to_toml(&self) -> String {
        let mut out = String::new();
        out.push_str("[module]\n");
        out.push_str(&format!("name = \"{}\"\n", self.name));
        out.push_str(&format!("version = \"{}\"\n", self.version));
        out.push_str(&format!("description = \"{}\"\n", self.description));
        out.push_str(&format!("licence = \"{}\"\n", self.licence));
        out.push_str(&format!(
            "tier = \"{}\"\n",
            match self.tier {
                Tier::Runtime => "runtime",
                Tier::CompileTime => "compile-time",
            }
        ));
        out.push_str(&format!("default_enabled = {}\n", self.default_enabled));
        out.push_str(&format!("never_default = {}\n", self.never_default));
        out.push_str("\n[compatibility]\n");
        out.push_str(&format!("engine = \"{}\"\n", self.engine_req.raw));
        let platforms: Vec<String> = self.platforms.iter().map(|p| format!("\"{p}\"")).collect();
        out.push_str(&format!("platforms = [{}]\n", platforms.join(", ")));
        if !self.dependencies.is_empty() {
            out.push_str("\n[dependencies]\n");
            for (name, req) in &self.dependencies {
                out.push_str(&format!("{name} = \"{}\"\n", req.raw));
            }
        }
        out.push_str("\n[build]\n");
        out.push_str(&format!(
            "distribution = \"{}\"\n",
            match self.distribution {
                Distribution::Prebuilt => "prebuilt",
                Distribution::Source => "source",
                Distribution::Builtin => "builtin",
            }
        ));
        if let Some(a) = &self.artifact {
            out.push_str(&format!("artifact = \"{a}\"\n"));
        }
        if let Some(u) = &self.url {
            out.push_str(&format!("url = \"{u}\"\n"));
        }
        if let Some(s) = &self.sha256 {
            out.push_str(&format!("sha256 = \"{s}\"\n"));
        }
        if let Some(n) = self.size_bytes {
            out.push_str(&format!("size_bytes = {n}\n"));
        }
        out
    }

    pub fn supports_platform(&self, platform: &str) -> bool {
        self.platforms.is_empty() || self.platforms.iter().any(|p| p == platform)
    }
}
