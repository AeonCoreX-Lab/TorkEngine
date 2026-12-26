//! Unicode script detection and text direction.
//!
//! Range-based detection for the scripts TorkEngine targets first:
//! Bangla and Arabic are first-class (the engine's home audience
//! writes both), alongside Hebrew, Devanagari, Han, kana, Hangul,
//! Cyrillic and Latin. This is detection, not shaping: it tells the
//! UI layer *that* a text needs complex shaping (conjuncts, vowel
//! reordering, joining) and bidi layout, so it can route to a real
//! shaping engine instead of drawing codepoints left-to-right.
//!
//! Ranges follow the Unicode block allocations for each script;
//! digits and punctuation shared across scripts report
//! [`Script::Common`].

/// Writing system of a character or text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Script {
    Latin,
    /// Bengali block U+0980..=U+09FF.
    Bangla,
    /// Arabic blocks incl. supplements and presentation forms.
    Arabic,
    Hebrew,
    Devanagari,
    Han,
    Hiragana,
    Katakana,
    Hangul,
    Cyrillic,
    /// Digits, punctuation, spaces, symbols: no script of their own.
    Common,
    /// Anything else (scripts not yet tabled here).
    Unknown,
}

impl Script {
    /// Right-to-left scripts.
    pub fn is_rtl(&self) -> bool {
        matches!(self, Script::Arabic | Script::Hebrew)
    }

    /// Scripts that cannot be rendered correctly codepoint by
    /// codepoint: conjunct formation and vowel-sign reordering
    /// (Bangla, Devanagari), contextual joining (Arabic), or
    /// combining-mark placement (Hebrew points).
    pub fn needs_complex_shaping(&self) -> bool {
        matches!(
            self,
            Script::Bangla | Script::Arabic | Script::Hebrew | Script::Devanagari
        )
    }
}

/// Script of one character, by Unicode range.
pub fn script_of_char(c: char) -> Script {
    let cp = c as u32;
    match cp {
        0x0041..=0x005A | 0x0061..=0x007A | 0x00C0..=0x024F | 0x1E00..=0x1EFF => Script::Latin,
        0x0980..=0x09FF => Script::Bangla,
        0x0600..=0x06FF | 0x0750..=0x077F | 0x08A0..=0x08FF | 0xFB50..=0xFDFF
        | 0xFE70..=0xFEFF => Script::Arabic,
        0x0590..=0x05FF => Script::Hebrew,
        0x0900..=0x097F => Script::Devanagari,
        0x4E00..=0x9FFF | 0x3400..=0x4DBF => Script::Han,
        0x3040..=0x309F => Script::Hiragana,
        0x30A0..=0x30FF => Script::Katakana,
        0xAC00..=0xD7AF | 0x1100..=0x11FF => Script::Hangul,
        0x0400..=0x04FF => Script::Cyrillic,
        // ASCII digits/punctuation/space and general punctuation.
        0x0000..=0x0040 | 0x005B..=0x0060 | 0x007B..=0x00BF | 0x2000..=0x206F => Script::Common,
        _ => Script::Unknown,
    }
}

/// Base direction of a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Direction {
    Ltr,
    Rtl,
    /// No strong-directional character (digits/punctuation only).
    Neutral,
}

/// Direction from the first strong-directional character, the same
/// rule Unicode bidi (UAX #9 P2/P3) uses for paragraph direction.
/// Digits are weak and skipped.
pub fn text_direction(text: &str) -> Direction {
    for c in text.chars() {
        let script = script_of_char(c);
        if script.is_rtl() {
            return Direction::Rtl;
        }
        if !matches!(script, Script::Common | Script::Unknown) {
            return Direction::Ltr;
        }
    }
    Direction::Neutral
}

/// Dominant script of a text: the most frequent non-Common script,
/// or `Common` if there is none. Ties break toward the script seen
/// first.
pub fn dominant_script(text: &str) -> Script {
    let mut counts: Vec<(Script, usize)> = Vec::new();
    for c in text.chars() {
        let script = script_of_char(c);
        if script == Script::Common {
            continue;
        }
        match counts.iter_mut().find(|(s, _)| *s == script) {
            Some(entry) => entry.1 += 1,
            None => counts.push((script, 1)),
        }
    }
    counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .map(|(s, _)| s)
        .unwrap_or(Script::Common)
}

/// True if any character belongs to a complex-shaping script.
pub fn needs_complex_shaping(text: &str) -> bool {
    text.chars()
        .any(|c| script_of_char(c).needs_complex_shaping())
}

/// True if the text mixes RTL and LTR strong characters and so
/// needs full bidi reordering, not just paragraph direction.
pub fn is_mixed_direction(text: &str) -> bool {
    let mut has_rtl = false;
    let mut has_ltr = false;
    for c in text.chars() {
        let script = script_of_char(c);
        if script.is_rtl() {
            has_rtl = true;
        } else if !matches!(script, Script::Common | Script::Unknown) {
            has_ltr = true;
        }
        if has_rtl && has_ltr {
            return true;
        }
    }
    false
}
