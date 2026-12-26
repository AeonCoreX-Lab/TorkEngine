//! tork_destruction — tactical "apple-core" destruction.
//!
//! Battlefield-style building destruction as pure deterministic
//! logic: this crate decides *what breaks, what falls, and what
//! cover remains*; the physics backend simulates the falling
//! pieces and the renderer shows cracks, dust and rubble.
//!
//! * [`part`] — per-part layered health. A plaster skin strips
//!   long before the structural layer beneath it fails, so a
//!   building looks and plays destroyed in stages. Damage kinds
//!   penetrate layers differently (bullets stop, explosives drive
//!   through). Health-fraction thresholds emit fracture-seam
//!   warnings for crack decals / creak audio / AI reactions.
//! * [`building`] — support-graph collapse. Parts rest on parts;
//!   lose the chain to the ground and the cascade falls in one
//!   evaluation. **Core nodes are indestructible**: the stairwell
//!   / frame spine (the apple core) survives any amount of damage
//!   and collapse, so the map never fully flattens and vertical
//!   routes and hard cover always remain.
//! * [`rubble`] — collapsed volume becomes rubble piles whose
//!   height rates the cover they give (low / crouched / standing);
//!   nearby piles merge. A blown-down wall becomes crouch cover,
//!   not nothing.
//! * [`debris`] — ballistic chunks with collateral damage, plus
//!   the budgeter/LOD pool that keeps a city block collapsing
//!   affordable: small debris expires, large debris merges into
//!   static cover, far debris stops integrating.
//!
//! Deterministic throughout: `BTreeMap` storage, sorted reports,
//! seeded burst spawning, hash-based rubble scatter. Same inputs
//! on every client, no networking of cosmetic randomness.
//!
//! Honest limits: parts are boxes with scalar layered health —
//! no per-hit hole geometry, no stress/fatigue model (that is
//! `tork_structure`'s graph model, complementary to this), debris
//! is ballistic points over a flat ground height with no
//! chunk-vs-chunk collision or rotation, and rubble cover is a
//! height rating, not a navmesh/carve. CPU reference logic only;
//! editor/GDExtension wiring is queued, not present.

pub mod building;
pub mod debris;
pub mod part;
pub mod rubble;
pub mod vec3;

pub use building::{Building, CollapseReport};
pub use debris::{
    CollateralTarget, Debris, DebrisEvent, DebrisPool, DebrisState, LodTier,
};
pub use part::{
    DamageKind, DamageOutcome, Layer, Material, Part, PartEvent, SeamSeverity,
};
pub use rubble::{CoverRating, RubbleField, RubblePile};
pub use vec3::Vec3;
