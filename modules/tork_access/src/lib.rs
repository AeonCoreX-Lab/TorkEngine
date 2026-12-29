//! tork_access — accessibility and localization for TorkEngine
//! (own Rust implementation, zero dependencies).
//!
//! - [`locale`]: string tables. CSV (one column per locale) and
//!   PO-lite (gettext-shaped) parsers, fallback chain
//!   `bn_BD -> bn -> en -> key`, plural-form selection with CLDR
//!   rules for English, Bangla and Arabic, `{0}`-style formatting.
//! - [`script`]: Unicode script detection by range — Bangla,
//!   Arabic, Hebrew, Devanagari, Han, kana, Hangul, Cyrillic,
//!   Latin — plus text direction (RTL) and complex-shaping flags
//!   so the UI layer knows when it needs a shaping engine and
//!   bidi layout instead of naive left-to-right text.
//! - [`colorblind`]: protanopia / deuteranopia / tritanopia
//!   simulation (Machado et al. 2009 matrices) and daltonization
//!   correction, in linear RGB.
//! - [`subtitles`]: subtitle settings model with presets,
//!   validation, word wrap and minimum display-time estimation.
//! - [`speed`]: game-speed assist — slow the game down (or speed
//!   it up) with smooth ramping, for accessibility and practice.
//!
//! ```rust
//! use tork_access::{script, StringTable};
//!
//! let mut table = StringTable::new("en");
//! table.load_csv("key,en,bn\nhello,Hello,হ্যালো\n").unwrap();
//! assert_eq!(table.get("bn_BD", "hello"), "হ্যালো"); // falls back bn_BD -> bn
//! assert_eq!(table.get("fr", "hello"), "Hello");     // falls back to default en
//! assert!(script::needs_complex_shaping("হ্যালো"));
//! assert_eq!(script::text_direction("مرحبا"), script::Direction::Rtl);
//! ```

#![forbid(unsafe_code)]

pub mod a11y;
pub mod colorblind;
pub mod locale;
pub mod script;
pub mod speed;
pub mod subtitles;

pub use a11y::{A11yAction, A11yError, A11yNode, A11yRole, A11yTree};
pub use colorblind::{correct, simulate, ColorblindKind};
pub use locale::{
    format_args, plural_categories_for, plural_category, LocaleError, PluralCategory, StringTable,
};
pub use script::{
    dominant_script, is_mixed_direction, needs_complex_shaping, script_of_char, text_direction,
    Direction, Script,
};
pub use speed::{GameSpeedAssist, SpeedPreset};
pub use subtitles::{min_display_seconds, wrap_text, SubtitleSettings};
