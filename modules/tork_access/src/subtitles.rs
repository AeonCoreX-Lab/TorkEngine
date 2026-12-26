//! Subtitle settings model, text wrapping and display timing.
//!
//! The settings are data the UI layer renders with; this module
//! owns validation, presets, and the two computations every
//! subtitle system needs: wrap a line to the box, and keep it on
//! screen long enough to read.

/// Where subtitles sit on screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtitlePosition {
    Bottom,
    Top,
}

/// Subtitle presentation settings.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SubtitleSettings {
    pub enabled: bool,
    /// Font size multiplier relative to the UI base size, `[0.5, 3]`.
    pub font_scale: f32,
    /// Background box opacity in `[0, 1]`; 0 = no box.
    pub background_opacity: f32,
    /// Text colour, linear RGB.
    pub text_color: [f32; 3],
    /// Background colour, linear RGB.
    pub background_color: [f32; 3],
    /// Maximum lines shown at once, `[1, 4]`.
    pub max_lines: u32,
    /// Prefix lines with the speaker name ("NAHID: ...").
    pub speaker_labels: bool,
    /// SDH sound cues ("[door creaks]") alongside dialogue.
    pub sound_cues: bool,
    pub position: SubtitlePosition,
    /// Reading speed the timing model assumes, chars per second.
    pub chars_per_second: f32,
}

impl Default for SubtitleSettings {
    fn default() -> Self {
        SubtitleSettings {
            enabled: true,
            font_scale: 1.0,
            background_opacity: 0.6,
            text_color: [1.0, 1.0, 1.0],
            background_color: [0.0, 0.0, 0.0],
            max_lines: 2,
            speaker_labels: true,
            sound_cues: false,
            position: SubtitlePosition::Bottom,
            chars_per_second: 17.0,
        }
    }
}

impl SubtitleSettings {
    /// Large-print preset: bigger text, solid background, slower
    /// assumed reading speed.
    pub fn large_print() -> SubtitleSettings {
        SubtitleSettings {
            font_scale: 1.6,
            background_opacity: 0.85,
            max_lines: 3,
            chars_per_second: 13.0,
            ..SubtitleSettings::default()
        }
    }

    /// High-contrast preset: yellow on solid black.
    pub fn high_contrast() -> SubtitleSettings {
        SubtitleSettings {
            text_color: [1.0, 0.9, 0.0],
            background_opacity: 1.0,
            ..SubtitleSettings::default()
        }
    }

    /// Clamp every field into its valid range (settings come from
    /// user files; never fail, never NaN).
    pub fn sanitised(&self) -> SubtitleSettings {
        let clamp = |v: f32, lo: f32, hi: f32, fallback: f32| {
            if v.is_finite() {
                v.clamp(lo, hi)
            } else {
                fallback
            }
        };
        let clean_color = |c: [f32; 3]| {
            [
                clamp(c[0], 0.0, 1.0, 1.0),
                clamp(c[1], 0.0, 1.0, 1.0),
                clamp(c[2], 0.0, 1.0, 1.0),
            ]
        };
        SubtitleSettings {
            enabled: self.enabled,
            font_scale: clamp(self.font_scale, 0.5, 3.0, 1.0),
            background_opacity: clamp(self.background_opacity, 0.0, 1.0, 0.6),
            text_color: clean_color(self.text_color),
            background_color: clean_color(self.background_color),
            max_lines: self.max_lines.clamp(1, 4),
            speaker_labels: self.speaker_labels,
            sound_cues: self.sound_cues,
            position: self.position,
            chars_per_second: clamp(self.chars_per_second, 5.0, 40.0, 17.0),
        }
    }
}

/// Word-wrap `text` to at most `max_lines` lines of at most
/// `max_chars` characters (Unicode scalar count). Words longer
/// than a line are hard-split. Text that does not fit is truncated
/// with an ellipsis on the last line. Existing newlines are
/// honoured as paragraph breaks. `max_chars`/`max_lines` of 0
/// yield no lines.
pub fn wrap_text(text: &str, max_chars: usize, max_lines: usize) -> Vec<String> {
    if max_chars == 0 || max_lines == 0 {
        return Vec::new();
    }
    let mut lines: Vec<String> = Vec::new();
    for paragraph in text.split('\n') {
        let mut current = String::new();
        let mut current_len = 0usize;
        for word in paragraph.split_whitespace() {
            let word_len = word.chars().count();
            if word_len > max_chars {
                // Hard-split an over-long word across lines.
                if !current.is_empty() {
                    lines.push(std::mem::take(&mut current));
                }
                let mut chunk = String::new();
                let mut chunk_len = 0;
                for c in word.chars() {
                    if chunk_len == max_chars {
                        lines.push(std::mem::take(&mut chunk));
                        chunk_len = 0;
                    }
                    chunk.push(c);
                    chunk_len += 1;
                }
                current = chunk;
                current_len = chunk_len;
                continue;
            }
            let needed = if current.is_empty() {
                word_len
            } else {
                current_len + 1 + word_len
            };
            if needed > max_chars {
                lines.push(std::mem::take(&mut current));
                current = word.to_string();
                current_len = word_len;
            } else {
                if !current.is_empty() {
                    current.push(' ');
                }
                current.push_str(word);
                current_len = needed;
            }
        }
        lines.push(current);
    }
    // Drop trailing empty lines from final newlines, keep interior.
    while lines.last().map_or(false, |l| l.is_empty()) {
        lines.pop();
    }
    if lines.len() > max_lines {
        lines.truncate(max_lines);
        if let Some(last) = lines.last_mut() {
            // Make room for the ellipsis.
            while last.chars().count() >= max_chars && !last.is_empty() {
                last.pop();
            }
            last.push('…');
        }
    }
    lines
}

/// Minimum seconds a subtitle should stay up: reading time at the
/// settings' speed, floored at 1s (flash subtitles are unreadable)
/// and capped at 10s. Empty text needs 0.
pub fn min_display_seconds(text: &str, settings: &SubtitleSettings) -> f32 {
    let chars = text.chars().filter(|c| !c.is_whitespace()).count();
    if chars == 0 {
        return 0.0;
    }
    let cps = settings.sanitised().chars_per_second;
    (chars as f32 / cps).clamp(1.0, 10.0)
}
