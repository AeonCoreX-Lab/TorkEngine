use tork_access::colorblind::{correct, simulate, ColorblindKind};
use tork_access::locale::format_args;
use tork_access::script::{
    dominant_script, is_mixed_direction, needs_complex_shaping, script_of_char, text_direction,
    Direction, Script,
};
use tork_access::{
    min_display_seconds, plural_category, wrap_text, GameSpeedAssist, PluralCategory,
    SpeedPreset, StringTable, SubtitleSettings,
};

// ---- locale: CSV ----

#[test]
fn csv_load_and_fallback_chain() {
    let mut table = StringTable::new("en");
    let rows = table
        .load_csv(
            "key,en,bn,ar\n\
             hello,Hello,হ্যালো,مرحبا\n\
             bye,Goodbye,,\n",
        )
        .unwrap();
    assert_eq!(rows, 2);
    assert_eq!(table.get("bn", "hello"), "হ্যালো");
    assert_eq!(table.get("bn_BD", "hello"), "হ্যালো"); // language fallback
    assert_eq!(table.get("bn-BD", "hello"), "হ্যালো");
    assert_eq!(table.get("ar", "hello"), "مرحبا");
    assert_eq!(table.get("fr", "hello"), "Hello"); // default fallback
    assert_eq!(table.get("bn", "bye"), "Goodbye"); // empty cell -> fallback
    assert_eq!(table.get("bn", "missing_key"), "missing_key"); // key itself
    assert!(table.has("bn", "hello"));
    assert!(!table.has("bn", "missing_key"));
    assert_eq!(table.locales(), vec!["ar", "bn", "en"]);
}

#[test]
fn csv_quoted_fields() {
    let mut table = StringTable::new("en");
    table
        .load_csv("key,en\nquote,\"He said \"\"hi, there\"\"\"\nmulti,\"line one\nline two\"\n")
        .unwrap();
    assert_eq!(table.get("en", "quote"), "He said \"hi, there\"");
    assert_eq!(table.get("en", "multi"), "line one\nline two");
}

#[test]
fn csv_bad_header_rejected() {
    let mut table = StringTable::new("en");
    assert!(table.load_csv("").is_err());
    assert!(table.load_csv("name,en\na,b\n").is_err());
    assert!(table.load_csv("key\na\n").is_err());
}

// ---- locale: plurals ----

#[test]
fn plural_rules_en_bn_ar() {
    use PluralCategory::*;
    assert_eq!(plural_category("en", 1), One);
    assert_eq!(plural_category("en", 0), Other);
    assert_eq!(plural_category("en", 2), Other);
    // Bangla: 0 and 1 are "one".
    assert_eq!(plural_category("bn", 0), One);
    assert_eq!(plural_category("bn", 1), One);
    assert_eq!(plural_category("bn", 2), Other);
    assert_eq!(plural_category("bn_BD", 0), One);
    // Arabic six categories.
    assert_eq!(plural_category("ar", 0), Zero);
    assert_eq!(plural_category("ar", 1), One);
    assert_eq!(plural_category("ar", 2), Two);
    assert_eq!(plural_category("ar", 5), Few);
    assert_eq!(plural_category("ar", 20), Many);
    assert_eq!(plural_category("ar", 100), Other);
    assert_eq!(plural_category("ar", 103), Few);
    assert_eq!(plural_category("ar", 102), Other);
}

#[test]
fn plural_lookup_uses_supplying_locale_rules() {
    let mut table = StringTable::new("en");
    table
        .load_csv(
            "key,en,bn,ar\n\
             apples,{0} apple|{0} apples,{0}টি আপেল|{0}টি আপেলগুলো,zero|one|two|few|many|other\n",
        )
        .unwrap();
    assert_eq!(table.get_plural("en", "apples", 1), "{0} apple");
    assert_eq!(table.get_plural("en", "apples", 3), "{0} apples");
    // Bangla count 0 takes the "one" form, English would not.
    assert_eq!(table.get_plural("bn_BD", "apples", 0), "{0}টি আপেল");
    assert_eq!(table.get_plural("bn", "apples", 5), "{0}টি আপেলগুলো");
    assert_eq!(table.get_plural("ar", "apples", 0), "zero");
    assert_eq!(table.get_plural("ar", "apples", 2), "two");
    assert_eq!(table.get_plural("ar", "apples", 7), "few");
    assert_eq!(table.get_plural("ar", "apples", 50), "many");
    assert_eq!(table.get_plural("ar", "apples", 200), "other");
    // Missing key returns the key.
    assert_eq!(table.get_plural("ar", "nope", 2), "nope");
}

#[test]
fn format_args_substitution() {
    assert_eq!(format_args("{0} has {1} coins", &["Nahid", "50"]), "Nahid has 50 coins");
    assert_eq!(format_args("{{literal}} {0}", &["x"]), "{literal} x");
    assert_eq!(format_args("{2} missing", &["a"]), "{2} missing");
    assert_eq!(format_args("no placeholders", &[]), "no placeholders");
    assert_eq!(format_args("{0}{0}", &["ab"]), "abab");
}

// ---- locale: PO-lite ----

#[test]
fn po_load_entries_and_plurals() {
    let mut table = StringTable::new("en");
    let loaded = table
        .load_po(
            "bn",
            "# comment\n\
             msgid \"\"\n\
             msgstr \"Content-Type: text/plain; charset=UTF-8\\n\"\n\
             \n\
             msgid \"hello\"\n\
             msgstr \"হ্যালো\"\n\
             \n\
             msgid \"apple\"\n\
             msgid_plural \"apples\"\n\
             msgstr[0] \"একটি আপেল\"\n\
             msgstr[1] \"অনেক আপেল\"\n",
        )
        .unwrap();
    assert_eq!(loaded, 2); // header skipped
    assert_eq!(table.get("bn", "hello"), "হ্যালো");
    assert_eq!(table.get_plural("bn", "apple", 1), "একটি আপেল");
    assert_eq!(table.get_plural("bn", "apple", 9), "অনেক আপেল");
}

#[test]
fn po_multiline_and_escapes() {
    let mut table = StringTable::new("en");
    table
        .load_po(
            "en",
            "msgid \"greet\"\n\
             msgstr \"Hello, \"\n\
             \"world\\n\"\n\
             \"say \\\"hi\\\"\"\n",
        )
        .unwrap();
    assert_eq!(table.get("en", "greet"), "Hello, world\nsay \"hi\"");
    // Malformed input is an error with a line number, not a panic.
    assert!(table.load_po("en", "msgid hello\n").is_err());
    assert!(table.load_po("en", "bogus \"x\"\n").is_err());
}

// ---- script detection ----

#[test]
fn script_detection_ranges() {
    assert_eq!(script_of_char('A'), Script::Latin);
    assert_eq!(script_of_char('অ'), Script::Bangla); // Bengali letter a
    assert_eq!(script_of_char('ম'), Script::Bangla);
    assert_eq!(script_of_char('م'), Script::Arabic); // meem
    assert_eq!(script_of_char('א'), Script::Hebrew);
    assert_eq!(script_of_char('अ'), Script::Devanagari);
    assert_eq!(script_of_char('漢'), Script::Han);
    assert_eq!(script_of_char('あ'), Script::Hiragana);
    assert_eq!(script_of_char('ア'), Script::Katakana);
    assert_eq!(script_of_char('한'), Script::Hangul);
    assert_eq!(script_of_char('Ж'), Script::Cyrillic);
    assert_eq!(script_of_char('5'), Script::Common);
    assert_eq!(script_of_char(' '), Script::Common);
}

#[test]
fn direction_and_shaping_flags() {
    assert_eq!(text_direction("Hello"), Direction::Ltr);
    assert_eq!(text_direction("مرحبا بالعالم"), Direction::Rtl);
    assert_eq!(text_direction("שלום"), Direction::Rtl);
    assert_eq!(text_direction("আমি বাংলায় কথা বলি"), Direction::Ltr);
    assert_eq!(text_direction("123 ..."), Direction::Neutral);
    // Leading digits/punctuation are weak: first strong char wins.
    assert_eq!(text_direction("123 مرحبا"), Direction::Rtl);

    assert!(needs_complex_shaping("হ্যালো"));
    assert!(needs_complex_shaping("مرحبا"));
    assert!(!needs_complex_shaping("Hello world"));
    assert!(!needs_complex_shaping("漢字漢字"));

    assert!(is_mixed_direction("Hello مرحبا"));
    assert!(!is_mixed_direction("Hello world"));
    assert!(!is_mixed_direction("مرحبا بالعالم"));

    assert_eq!(dominant_script("আমি বাংলায়"), Script::Bangla);
    assert_eq!(dominant_script("Hello"), Script::Latin);
    assert_eq!(dominant_script("123"), Script::Common);
}

// ---- colorblind ----

#[test]
fn simulation_keeps_gray_gray() {
    // Machado matrix rows sum to 1: neutral colours are unchanged.
    for kind in ColorblindKind::ALL {
        let out = simulate([0.4, 0.4, 0.4], kind);
        for ch in 0..3 {
            assert!((out[ch] - 0.4).abs() < 1e-4, "{kind:?} channel {ch}: {out:?}");
        }
        assert_eq!(simulate([0.0, 0.0, 0.0], kind), [0.0, 0.0, 0.0]);
    }
}

#[test]
fn simulation_red_darkens_for_protanopia() {
    let out = simulate([1.0, 0.0, 0.0], ColorblindKind::Protanopia);
    // Pure red loses most of its brightness without L cones.
    assert!(out[0] < 0.2, "{out:?}");
    assert!(out[1] < 0.2, "{out:?}");
    // Blue stays blue-ish for protanopia.
    let blue = simulate([0.0, 0.0, 1.0], ColorblindKind::Protanopia);
    assert!(blue[2] > 0.9, "{blue:?}");
}

#[test]
fn correction_identity_at_zero_and_shifts_error() {
    let red = [1.0, 0.0, 0.0];
    assert_eq!(correct(red, ColorblindKind::Protanopia, 0.0), red);
    let fixed = correct(red, ColorblindKind::Protanopia, 1.0);
    // Error shifted into green/blue: corrected red gains blue,
    // separating it from greens under simulation.
    assert!(fixed[2] > 0.3, "{fixed:?}");
    // Gray needs no correction.
    let gray = [0.5, 0.5, 0.5];
    let fixed_gray = correct(gray, ColorblindKind::Deuteranopia, 1.0);
    for ch in 0..3 {
        assert!((fixed_gray[ch] - 0.5).abs() < 1e-3, "{fixed_gray:?}");
    }
    // Output always in range, NaN-safe.
    let out = correct([f32::NAN, 2.0, -1.0], ColorblindKind::Tritanopia, 5.0);
    assert!(out.iter().all(|v| (0.0..=1.0).contains(v)));
}

// ---- subtitles ----

#[test]
fn subtitle_wrap_basic() {
    let lines = wrap_text("the quick brown fox jumps over", 10, 3);
    assert_eq!(lines, vec!["the quick", "brown fox", "jumps over"]);
    // Truncation with ellipsis when lines run out.
    let lines = wrap_text("one two three four five six", 7, 2);
    assert_eq!(lines.len(), 2);
    assert!(lines[1].ends_with('…'), "{lines:?}");
    assert!(lines.iter().all(|l| l.chars().count() <= 7));
    // Hard-split over-long words.
    let lines = wrap_text("abcdefghij", 4, 3);
    assert_eq!(lines, vec!["abcd", "efgh", "ij"]);
    // Paragraph breaks honoured.
    let lines = wrap_text("hello\nworld", 20, 4);
    assert_eq!(lines, vec!["hello", "world"]);
    assert!(wrap_text("hello", 0, 2).is_empty());
    assert!(wrap_text("", 10, 2).is_empty());
}

#[test]
fn subtitle_wrap_counts_unicode_scalars() {
    // Bangla words wrap by character count, not bytes.
    let lines = wrap_text("আমি বাংলায় কথা বলি", 5, 4);
    assert!(lines.iter().all(|l| l.chars().count() <= 5), "{lines:?}");
    assert!(lines.len() >= 2);
}

#[test]
fn subtitle_timing_and_settings() {
    let settings = SubtitleSettings::default();
    assert_eq!(min_display_seconds("", &settings), 0.0);
    // Short line: floored at 1 second.
    assert_eq!(min_display_seconds("Hi!", &settings), 1.0);
    // 170 non-space chars at 17 cps = 10s (the cap).
    let long = "x".repeat(340);
    assert_eq!(min_display_seconds(&long, &settings), 10.0);
    // Large print assumes slower reading: longer display.
    let text = "x".repeat(65);
    assert!(
        min_display_seconds(&text, &SubtitleSettings::large_print())
            > min_display_seconds(&text, &settings)
    );
    // Sanitising clamps nonsense.
    let bad = SubtitleSettings {
        font_scale: 99.0,
        background_opacity: f32::NAN,
        max_lines: 0,
        chars_per_second: -3.0,
        ..SubtitleSettings::default()
    }
    .sanitised();
    assert_eq!(bad.font_scale, 3.0);
    assert_eq!(bad.max_lines, 1);
    assert!(bad.background_opacity.is_finite());
    assert!(bad.chars_per_second >= 5.0);
}

// ---- game speed ----

#[test]
fn speed_ramp_and_clamp() {
    let mut assist = GameSpeedAssist::new();
    assert_eq!(assist.scale(), 1.0);
    assist.set_target(0.5);
    // Ramp rate 2/s: after 0.1s, scale moved 0.2 toward target.
    assist.update(0.1);
    assert!((assist.scale() - 0.8).abs() < 1e-6);
    assert!(!assist.is_settled());
    assist.update(1.0);
    assert_eq!(assist.scale(), 0.5);
    assert!(assist.is_settled());
    // Targets clamp to [0.25, 2.0].
    assist.snap_to(0.01);
    assert_eq!(assist.scale(), 0.25);
    assist.snap_to(99.0);
    assert_eq!(assist.scale(), 2.0);
    assist.set_preset(SpeedPreset::Half);
    assist.update(10.0);
    assert_eq!(assist.scale(), 0.5);
}

#[test]
fn speed_disabled_and_dt_scaling() {
    let mut assist = GameSpeedAssist::new();
    assist.snap_to(0.5);
    assert_eq!(assist.scaled_dt(0.016), 0.008);
    // Input window doubles in real frames at half speed.
    assert_eq!(assist.input_window_frames(6), 12);
    assist.set_enabled(false);
    assert_eq!(assist.scale(), 1.0);
    assert_eq!(assist.scaled_dt(0.016), 0.016);
    assert_eq!(assist.input_window_frames(6), 6);
    // Bad dt ignored.
    assist.set_enabled(true);
    assist.set_target(0.25);
    assist.update(f32::NAN);
    assist.update(-1.0);
    assert_eq!(assist.scale(), 0.5);
}
