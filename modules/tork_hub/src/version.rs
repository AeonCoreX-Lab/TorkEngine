//! Semantic versions and version requirements.
//!
//! Requirement syntax (comma-separated, all must hold):
//! `=1.2.3`, `>=1.2.0`, `>1.2.0`, `<=2.0.0`, `<2.0.0`,
//! `^1.2.0` (compatible: same major, or same minor for 0.x),
//! `~1.2.0` (same major.minor), `1.2.x` / `*` (wildcard),
//! bare `1.2.3` means `=1.2.3`, bare `0.1` means `0.1.x`.

use std::cmp::Ordering;
use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
}

impl Version {
    pub fn new(major: u64, minor: u64, patch: u64) -> Self {
        Self { major, minor, patch }
    }

    pub fn parse(s: &str) -> Result<Self, String> {
        let s = s.trim().trim_start_matches('v');
        let core = s.split(['-', '+']).next().unwrap_or("");
        let mut parts = core.split('.');
        let mut next = |what: &str| -> Result<u64, String> {
            parts
                .next()
                .ok_or_else(|| format!("version '{s}' is missing {what}"))?
                .parse::<u64>()
                .map_err(|_| format!("version '{s}' has a non-numeric {what}"))
        };
        let v = Version::new(next("major")?, next("minor")?, next("patch")?);
        if parts.next().is_some() {
            return Err(format!("version '{s}' has too many components"));
        }
        Ok(v)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch).cmp(&(other.major, other.minor, other.patch))
    }
}
impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Clause {
    Any,
    Eq(Version),
    Gt(Version),
    Ge(Version),
    Lt(Version),
    Le(Version),
    Caret(Version),
    Tilde(Version),
    Wildcard { major: u64, minor: Option<u64> },
}

impl Clause {
    fn parse(raw: &str) -> Result<Self, String> {
        let s = raw.trim();
        if s.is_empty() || s == "*" || s.eq_ignore_ascii_case("x") {
            return Ok(Clause::Any);
        }
        for (prefix, make) in [
            (">=", Clause::Ge as fn(Version) -> Clause),
            ("<=", Clause::Le),
            ("=", Clause::Eq),
            (">", Clause::Gt),
            ("<", Clause::Lt),
            ("^", Clause::Caret),
            ("~", Clause::Tilde),
        ] {
            if let Some(rest) = s.strip_prefix(prefix) {
                return Ok(make(Version::parse(rest.trim())?));
            }
        }
        // Wildcards and partial versions: 1.x, 1.2.x, 1, 1.2
        let parts: Vec<&str> = s.trim_start_matches('v').split('.').collect();
        let wild = |p: &str| p == "*" || p.eq_ignore_ascii_case("x");
        let num = |p: &str| {
            p.parse::<u64>()
                .map_err(|_| format!("bad version requirement '{s}'"))
        };
        match parts.as_slice() {
            [a] if wild(a) => Ok(Clause::Any),
            [a] => Ok(Clause::Wildcard { major: num(a)?, minor: None }),
            [a, b] if wild(b) => Ok(Clause::Wildcard { major: num(a)?, minor: None }),
            [a, b] => Ok(Clause::Wildcard { major: num(a)?, minor: Some(num(b)?) }),
            [a, b, c] if wild(c) => {
                Ok(Clause::Wildcard { major: num(a)?, minor: Some(num(b)?) })
            }
            _ => Ok(Clause::Eq(Version::parse(s)?)),
        }
    }

    fn matches(&self, v: &Version) -> bool {
        match self {
            Clause::Any => true,
            Clause::Eq(r) => v == r,
            Clause::Gt(r) => v > r,
            Clause::Ge(r) => v >= r,
            Clause::Lt(r) => v < r,
            Clause::Le(r) => v <= r,
            Clause::Caret(r) => {
                v >= r
                    && if r.major > 0 {
                        v.major == r.major
                    } else if r.minor > 0 {
                        v.major == 0 && v.minor == r.minor
                    } else {
                        v.major == 0 && v.minor == 0 && v.patch == r.patch
                    }
            }
            Clause::Tilde(r) => v >= r && v.major == r.major && v.minor == r.minor,
            Clause::Wildcard { major, minor } => {
                v.major == *major && minor.map_or(true, |m| v.minor == m)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VersionReq {
    clauses: Vec<Clause>,
    pub raw: String,
}

impl VersionReq {
    pub fn parse(s: &str) -> Result<Self, String> {
        let clauses = s
            .split(',')
            .map(Clause::parse)
            .collect::<Result<Vec<_>, _>>()?;
        if clauses.is_empty() {
            return Err("empty version requirement".into());
        }
        Ok(Self { clauses, raw: s.trim().to_string() })
    }

    pub fn matches(&self, v: &Version) -> bool {
        self.clauses.iter().all(|c| c.matches(v))
    }
}

impl fmt::Display for VersionReq {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.raw)
    }
}
