//! tork_narrative — Ink narrative runtime subset for TorkEngine.
//!
//! An own Rust implementation of a practical subset of the Ink runtime
//! (Ink by inkle is MIT-licensed; this module contains no Ink code, it
//! implements the documented inklecate JSON format). It parses compiled
//! story JSON with `serde_json` and executes it: text, tags, glue,
//! choices (conditional, once-only, invisible default), diverts
//! (absolute/relative/conditional/variable), tunnels, function calls,
//! external functions bound to Rust closures, variables and temps,
//! arithmetic/logic native operators, visit counts, turns, seeded
//! random, and save/load of the full execution state.
//!
//! ```rust
//! use tork_narrative::Story;
//!
//! let json = r#"{"inkVersion":21,"root":["^Hello.","\n",{"->":"END"}],"listDefs":{}}"#;
//! let mut story = Story::from_json(json).unwrap();
//! assert_eq!(story.continue_line().unwrap(), "Hello.");
//! assert!(story.ended());
//! ```
//!
//! Honest limits (full list in README.md): this is **not** the full Ink
//! spec. Lists, sequences, threads, and variable pointers report
//! `NarrativeError::Unsupported` when reached instead of misbehaving.

pub mod error;
pub mod exec;
pub mod node;
pub mod save;
pub mod state;
pub mod story;
pub mod value;

pub use error::{NarrativeError, Result};
pub use story::{Choice, Story};
pub use value::Value;
