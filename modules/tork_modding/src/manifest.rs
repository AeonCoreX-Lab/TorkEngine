use std::collections::BTreeSet;
use std::fmt;

use crate::error::{Error, Result};
use crate::permission::Permission;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.parse().ok()?;
        if parts.next().is_some() {
            return None;
        }
        Some(Version {
            major,
            minor,
            patch,
        })
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// A parsed mod manifest. Text format, one `key = value` per line,
/// `#` comments:
///
/// ```text
/// name = my_mod
/// version = 1.2.3
/// permissions = log, spawn_entity
/// entry = main
/// ```
///
/// Strict on purpose: unknown keys, duplicate keys, malformed names /
/// versions and unknown or forbidden permissions are all errors. A
/// manifest is a declaration, not proof — the permission check against
/// host policy (`check_allowed`) is what grants anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub name: String,
    pub version: Version,
    pub permissions: BTreeSet<Permission>,
    /// Entry label in the bytecode; defaults to `main`.
    pub entry: String,
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Manifest> {
        let mut name: Option<String> = None;
        let mut version: Option<Version> = None;
        let mut permissions: Option<BTreeSet<Permission>> = None;
        let mut entry: Option<String> = None;

        for (idx, raw) in text.lines().enumerate() {
            let line = idx + 1;
            let trimmed = raw.split('#').next().unwrap_or("").trim();
            if trimmed.is_empty() {
                continue;
            }
            let (key, value) = trimmed.split_once('=').ok_or_else(|| Error::Manifest {
                line,
                message: format!("expected 'key = value', got '{trimmed}'"),
            })?;
            let key = key.trim();
            let value = value.trim();
            let dup = |k: &str| Error::Manifest {
                line,
                message: format!("duplicate key '{k}'"),
            };
            match key {
                "name" => {
                    if name.is_some() {
                        return Err(dup(key));
                    }
                    if !is_valid_mod_name(value) {
                        return Err(Error::Manifest {
                            line,
                            message: format!(
                                "invalid mod name '{value}' (use [a-z0-9_-], 1-64 chars, not starting with '-' or '_')"
                            ),
                        });
                    }
                    name = Some(value.to_string());
                }
                "version" => {
                    if version.is_some() {
                        return Err(dup(key));
                    }
                    version = Some(Version::parse(value).ok_or_else(|| Error::Manifest {
                        line,
                        message: format!("invalid version '{value}' (expected MAJOR.MINOR.PATCH)"),
                    })?);
                }
                "permissions" => {
                    if permissions.is_some() {
                        return Err(dup(key));
                    }
                    let mut set = BTreeSet::new();
                    if !value.is_empty() {
                        for item in value.split(',') {
                            let item = item.trim();
                            if item.is_empty() {
                                return Err(Error::Manifest {
                                    line,
                                    message: "empty permission in list".into(),
                                });
                            }
                            if Permission::is_forbidden_name(item) {
                                return Err(Error::ForbiddenPermission(item.to_string()));
                            }
                            let perm = Permission::parse(item)
                                .ok_or_else(|| Error::UnknownPermission(item.to_string()))?;
                            set.insert(perm);
                        }
                    }
                    permissions = Some(set);
                }
                "entry" => {
                    if entry.is_some() {
                        return Err(dup(key));
                    }
                    if value.is_empty()
                        || !value
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    {
                        return Err(Error::Manifest {
                            line,
                            message: format!("invalid entry label '{value}'"),
                        });
                    }
                    entry = Some(value.to_string());
                }
                other => {
                    return Err(Error::Manifest {
                        line,
                        message: format!(
                            "unknown key '{other}' (allowed: name, version, permissions, entry)"
                        ),
                    });
                }
            }
        }

        let missing = |k: &str| Error::Manifest {
            line: 0,
            message: format!("missing required key '{k}'"),
        };
        Ok(Manifest {
            name: name.ok_or_else(|| missing("name"))?,
            version: version.ok_or_else(|| missing("version"))?,
            permissions: permissions.unwrap_or_default(),
            entry: entry.unwrap_or_else(|| "main".to_string()),
        })
    }

    pub fn has_permission(&self, permission: Permission) -> bool {
        self.permissions.contains(&permission)
    }

    /// Permission check against host policy: every declared permission
    /// must be in `allowed`, otherwise the mod is refused as a whole
    /// (no silent partial grants).
    pub fn check_allowed(&self, allowed: &BTreeSet<Permission>) -> Result<()> {
        for perm in &self.permissions {
            if !allowed.contains(perm) {
                return Err(Error::PermissionDenied {
                    permission: perm.to_string(),
                    context: format!("mod '{}' requested it, host policy does not allow it", self.name),
                });
            }
        }
        Ok(())
    }
}

fn is_valid_mod_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && !name.starts_with('-')
        && !name.starts_with('_')
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}
