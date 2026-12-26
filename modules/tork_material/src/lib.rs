//! # tork_material — global material parameters for TorkEngine
//!
//! Named collections of typed parameters (`"weather"`, `"time_of_day"`,
//! `"post_process"`) that shaders read as uniform blocks and gameplay
//! drives over time:
//!
//! - [`value`] — typed values: float, vec2/3/4, colour (distinct from
//!   vec4), bool, int; interpolation between them.
//! - [`collection`] — definitions with fixed types, type-checked
//!   get/set, dirty tracking with a generation counter, snapshots, and
//!   timed transitions towards presets.
//! - [`pack`] — std140-style uniform-buffer packing with documented
//!   alignment rules and per-field offsets.
//! - [`animation`] — easing curves, presets, and built-in weather
//!   presets (dry / drizzle / rain / storm: rain, wind, wetness,
//!   puddles, fog).
//! - [`system`] — the registry of named collections, aggregated dirty
//!   polling and per-frame transition updates.
//!
//! Change listeners are polling-based (`take_dirty`) by design: no
//! callbacks into user code, no re-entrancy. Pure Rust, zero
//! dependencies; uploading packed bytes to the GPU is the renderer's
//! job.
//!
//! ```
//! use tork_material::*;
//!
//! let mut system = MaterialSystem::new();
//! let weather = system.create_collection("weather").unwrap();
//! weather.define("rain_intensity", ParamValue::Float(0.0)).unwrap();
//! weather.define("wetness", ParamValue::Float(0.0)).unwrap();
//! let storm = Preset::new("storm", vec![
//!     ("rain_intensity", ParamValue::Float(1.0)),
//!     ("wetness", ParamValue::Float(1.0)),
//! ]);
//! system.collection_mut("weather").unwrap()
//!     .start_transition(&storm, 10.0, Easing::SmoothStep).unwrap();
//! system.update(5.0); // halfway: smoothstep(0.5) == 0.5
//! let rain = system.collection("weather").unwrap().get_float("rain_intensity").unwrap();
//! assert!((rain - 0.5).abs() < 1e-6);
//! ```

pub mod animation;
pub mod collection;
pub mod error;
pub mod pack;
pub mod system;
pub mod value;

pub use animation::{weather_preset, Easing, Preset, Transition, WEATHER_PRESETS};
pub use collection::{DirtyEvent, ParameterCollection, Snapshot};
pub use error::{MaterialError, Result};
pub use pack::{pack_parameters, FieldLayout, PackedBuffer};
pub use system::MaterialSystem;
pub use value::ParamValue;
