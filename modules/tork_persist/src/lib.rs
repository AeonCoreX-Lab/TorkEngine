//! tork_persist — persistent world + encounter director.
//!
//! Persistent corpses/items with decay stages and scavenger
//! attraction, sector-keyed storage for streaming/saves, a
//! reputation/honor model, a context-aware ambient encounter
//! director (honor, appearance, weapon drawn), and a limb hit-zone
//! damage model with entry/exit wound records.
//!
//! Honest limits: this is the data/model layer — no serialisation
//! format is imposed (sector blobs are the caller's to encode), no
//! spawning/rendering, decay uses fixed hour thresholds, and the
//! encounter weights are hand-tuned constants, not learned.

pub mod corpse;
pub mod encounter;
pub mod limb;
pub mod reputation;
pub mod sector;

pub use corpse::{scavenger_pressure, DecayStage, PersistentBody};
pub use encounter::{
    pick_ambient, reaction_weights, AmbientKind, Appearance, EncounterContext, Reaction,
    ReactionWeights,
};
pub use limb::{Body, BodyState, Limb, Wound};
pub use reputation::{HonorBand, Reputation};
pub use sector::{SectorKey, SectorStore};
