# tork_access — accessibility & localization (Rust)

Zero dependencies. Bangla and Arabic are first-class citizens:
plural rules, script detection and shaping flags treat them as
primary targets, not afterthoughts.

Modules:

- `locale` — string tables with two parsers. CSV: header
  `key,<locale>,...`, quoted fields (commas/quotes/newlines),
  plural forms separated by `|` in the locale's CLDR category
  order, empty cells fall back instead of blanking. PO-lite:
  gettext-shaped `msgid`/`msgid_plural`/`msgstr[n]`, multi-line
  strings, escapes, header entry skipped. Lookup falls back
  `bn_BD -> bn -> default -> key itself`; plural selection uses
  the rules of the locale that supplied the entry. CLDR plural
  rules implemented for English (one = 1), Bangla (one = 0 or 1)
  and Arabic (zero/one/two/few/many/other); other locales use the
  English rule as a documented approximation. `{0}` formatting
  with `{{`/`}}` escapes.
- `script` — Unicode range detection for Latin, Bangla
  (U+0980–09FF), Arabic (incl. supplements + presentation forms),
  Hebrew, Devanagari, Han, Hiragana, Katakana, Hangul, Cyrillic.
  `text_direction` follows the bidi first-strong-character rule;
  `needs_complex_shaping` flags Bangla/Arabic/Hebrew/Devanagari;
  `is_mixed_direction` detects text needing full bidi reordering;
  `dominant_script` for font selection.
- `colorblind` — protanopia/deuteranopia/tritanopia simulation
  with Machado, Oliveira & Fernandes (2009) severity-1.0 matrices
  in linear RGB, plus daltonization correction (error shifted
  into distinguishable channels) with a strength blend. Whole-
  image helpers for editor preview.
- `subtitles` — settings model (font scale, background opacity,
  colours, max lines, speaker labels, SDH sound cues, position,
  reading speed) with large-print and high-contrast presets and
  total sanitising; word wrap by Unicode scalar count with
  hard-split and ellipsis truncation; minimum display time from
  reading speed (1s floor, 10s cap).
- `speed` — game-speed assist: scale in [0.25, 2.0], presets,
  bounded-rate ramping into slow motion, master toggle that
  forces 1.0, scaled-dt helper, and input-window compensation
  (buffer frames stretch in real time at low speed).

## Honest limits

- **Detection, not shaping.** This crate tells the UI layer that
  Bangla/Arabic text needs complex shaping and bidi layout; it
  does not shape conjuncts, reorder vowel signs, join Arabic
  letters, or run the bidi algorithm. That needs a real shaping
  engine (HarfBuzz-class) in the text stack — flagged here so it
  is never silently skipped.
- Plural rules cover en/bn/ar exactly; other locales approximate
  with the English rule until their CLDR rules are added. CSV
  plural cells must list forms in the locale's category order —
  there is no per-form labelling.
- PO-lite is not full gettext: no contexts (`msgctxt`), no fuzzy
  flags, no obsolete entries, one locale per file, and the key is
  the source string (msgid), which suits key-based tables.
- Colourblind matrices model full dichromacy at severity 1.0 in
  linear RGB; anomalous trichromacy (partial) is not modelled,
  and correction is a readability aid, not a guarantee — pair it
  with shape/icon redundancy for critical information.
- Subtitle wrap counts Unicode scalars, not grapheme clusters or
  shaped width; Bangla conjuncts count as multiple scalars, so
  line lengths are approximate until real text measurement lands.
- Game-speed scaling routes only what the caller scales; audio
  pitch/time-stretch and UI timing are caller decisions.
