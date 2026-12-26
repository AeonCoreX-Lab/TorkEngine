//! tork_social — social memory layer.
//!
//! The persistent social state of a wuxia world as pure data and
//! logic: faction reputation with tiers and decay toward
//! neutral; crime records whose bounty exists only through
//! witnesses, whose memories decay over days (an unseen crime
//! is free, silencing witnesses works, old crimes are
//! forgotten); wanted-poster state per faction with peak-amount
//! printing and wanted levels; profession rank ladders with
//! promotion events; and a directed NPC relationship graph with
//! friend/rival, mutual-friend, strongest-bond and introduction
//! path queries.
//!
//! No rendering, no networking, no save format imposed — the
//! caller serialises these structs with the engine's persistence
//! layer. CPU reference logic only; editor/GDExtension wiring is
//! queued, not present.

pub mod bounty;
pub mod crime;
pub mod graph;
pub mod profession;
pub mod reputation;

pub use bounty::{PosterState, WantedPoster};
pub use crime::{CrimeKind, CrimeLedger, CrimeRecord, Witness};
pub use graph::RelationshipGraph;
pub use profession::{Profession, Rank};
pub use reputation::{tier_for, Reputation, ReputationTier};
