//! tork_scenetool — scene tooling for TorkEngine (own Rust
//! implementation, zero dependencies).
//!
//! Scenes are text a human can read, diff and merge. The format is
//! deliberately line-based — one node per line, indentation for
//! hierarchy — so `git diff` on a scene file shows exactly what
//! changed, and this crate can say it structurally:
//!
//! ```text
//! # level 1
//! node Root type=Node3D
//!   node Player type=CharacterBody3D health=100 position=0,1,0
//!     node Camera type=Camera3D fov=75
//!   node Sun type=DirectionalLight3D energy=1.2
//! ```
//!
//! - [`scene`]: parser + tree model. Property values are typed
//!   (bool / int / float / string) so `1.0` and `1.00` compare
//!   equal; errors carry line numbers.
//! - [`diff`]: structural diff by node path — added, removed and
//!   changed nodes, property-level old -> new.
//! - [`locks`]: asset lock table (acquire / release / conflict,
//!   optional TTL on a caller-supplied logical clock) so two
//!   editors do not silently overwrite each other's assets.
//! - [`summary`]: git-status-friendly rendering of a diff and the
//!   lock table (`A`/`D`/`M`/`L` lines plus counts).
//!
//! ```rust
//! use tork_scenetool::{diff_scenes, parse_scene, summary};
//!
//! let before = parse_scene("node Root\n  node Player health=100\n").unwrap();
//! let after = parse_scene("node Root\n  node Player health=80\n  node Enemy health=50\n").unwrap();
//! let diff = diff_scenes(&before, &after);
//! assert_eq!(diff.added.len(), 1);
//! assert_eq!(diff.changed.len(), 1);
//! assert!(summary::diff_summary(&diff).contains("M  /Root/Player health: 100 -> 80"));
//! ```

#![forbid(unsafe_code)]

pub mod diff;
pub mod locks;
pub mod scene;
pub mod summary;

pub use diff::{diff_scenes, NodeChange, PropertyChange, SceneDiff};
pub use locks::{AssetLockTable, Lock, LockError};
pub use scene::{parse_scene, Node, ParseError, Scene, Value};
