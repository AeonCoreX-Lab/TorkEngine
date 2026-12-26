//! Git-status-friendly summaries.
//!
//! One line per change, single-letter status in column 0, two
//! spaces, then the path — the shape `git status --short` trained
//! everyone to scan:
//!
//! ```text
//! A  /Root/Enemy
//! D  /Root/OldProp
//! M  /Root/Player health: 100 -> 80
//! M  /Root/Player mana: (none) -> 50
//! 1 added, 1 removed, 1 changed (2 properties)
//! ```
//!
//! Output is deterministic (diff lists are sorted) so summaries
//! can be snapshot-tested and pasted into commit messages.

use crate::diff::SceneDiff;
use crate::locks::AssetLockTable;
use crate::scene::Value;

fn render_value(value: &Option<Value>) -> String {
    match value {
        Some(v) => v.render(),
        None => "(none)".to_string(),
    }
}

/// Render a scene diff. An empty diff renders as `no changes`.
pub fn diff_summary(diff: &SceneDiff) -> String {
    if diff.is_empty() {
        return "no changes\n".to_string();
    }
    let mut out = String::new();
    for path in &diff.added {
        out.push_str(&format!("A  {path}\n"));
    }
    for path in &diff.removed {
        out.push_str(&format!("D  {path}\n"));
    }
    for change in &diff.changed {
        for property in &change.properties {
            out.push_str(&format!(
                "M  {} {}: {} -> {}\n",
                change.path,
                property.key,
                render_value(&property.old),
                render_value(&property.new)
            ));
        }
    }
    out.push_str(&format!(
        "{} added, {} removed, {} changed ({} properties)\n",
        diff.added.len(),
        diff.removed.len(),
        diff.changed.len(),
        diff.property_change_count()
    ));
    out
}

/// Render the lock table at logical time `now`: `L` lines with
/// holder and expiry state, then a count. Empty table renders as
/// `no locks`.
pub fn lock_summary(table: &AssetLockTable, now: u64) -> String {
    if table.is_empty() {
        return "no locks\n".to_string();
    }
    let mut out = String::new();
    let mut active = 0;
    for lock in table.locks() {
        if lock.is_expired(now) {
            out.push_str(&format!("L  {} ({}; expired)\n", lock.asset, lock.owner));
        } else {
            active += 1;
            match lock.expires_at {
                Some(expiry) => out.push_str(&format!(
                    "L  {} ({}; expires in {}s)\n",
                    lock.asset,
                    lock.owner,
                    expiry - now
                )),
                None => out.push_str(&format!("L  {} ({})\n", lock.asset, lock.owner)),
            }
        }
    }
    out.push_str(&format!("{} locks ({} active)\n", table.len(), active));
    out
}
