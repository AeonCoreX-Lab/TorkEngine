//! tork_serial — zero-copy entity-state serialisation for TorkEngine.
//!
//! One format serves save files and network replication snapshots:
//! a FlatBuffers buffer (file identifier `TKSV`, schema in
//! `schema/entity.fbs`) holding a tick plus a vector of entities
//! (id, position, rotation, health, name).
//!
//! ```rust
//! use tork_serial::{encode_save, EntityState, SaveData, SaveView};
//!
//! let save = SaveData::new(42, vec![EntityState::new(1, "hero")]);
//! let bytes = encode_save(&save);
//! let view = SaveView::parse(&bytes).unwrap(); // verified, zero-copy
//! assert_eq!(view.tick(), 42);
//! assert_eq!(view.entity(0).unwrap().name(), "hero");
//! ```
//!
//! FlatBuffers was chosen over Cap'n Proto after a size/speed bench
//! (see README); the Cap'n Proto comparison codec lives behind the
//! `capnp-eval` feature and is not part of the shipped format.

mod entity;
mod error;
mod flat;
mod save;

#[cfg(feature = "capnp-eval")]
pub mod capnp_eval;

pub use entity::{EntityState, Quat, SaveData, Vec3, DEFAULT_HEALTH};
pub use error::{Error, Result};
pub use save::{encode_save, Encoder, EntityView, SaveView};

/// Current schema version. Bump only with a schema change; readers
/// reject newer versions, older buffers keep parsing because new
/// table fields are appended and default when absent.
pub const CURRENT_VERSION: u32 = 1;
