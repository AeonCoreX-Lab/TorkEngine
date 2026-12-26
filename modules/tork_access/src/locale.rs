//! Localization string tables: parsing, fallback, plurals.
//!
//! Two input formats, both deliberately small:
//!
//! - **CSV**: header `key,<locale>,<locale>,...`, one row per key.
//!   Quoted fields may contain commas, quotes (`""`) and newlines.
//!   A cell may hold plural forms separated by `|` in CLDR category
//!   order for that locale (see [`plural_category`]).
//! - **PO-lite**: gettext-shaped `msgid` / `msgid_plural` /
//!   `msgstr` / `msgstr[n]` entries for one locale per file.
//!   Multi-line strings concatenate; `#` lines are comments.
//!
//! Lookup falls back `bn_BD -> bn -> <default> -> key itself`, so a
//! missing translation shows the default language, and a missing
//! key shows the key (visible in QA, never a crash or blank).

use std::collections::BTreeMap;

/// Why a string table file was rejected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocaleError {
    /// CSV header missing or not starting with `key`.
    BadHeader,
    /// A row/entry was malformed; line is 1-based where known.
    Malformed { line: usize, message: String },
}

impl std::fmt::Display for LocaleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LocaleError::BadHeader => write!(f, "CSV header must start with 'key'"),
            LocaleError::Malformed { line, message } => {
                write!(f, "line {line}: {message}")
            }
        }
    }
}

impl std::error::Error for LocaleError {}

/// CLDR plural categories, in canonical order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PluralCategory {
    Zero,
    One,
    Two,
    Few,
    Many,
    Other,
}

impl PluralCategory {
    /// Index into a locale's plural-form list. The list order is
    /// the order of categories the locale actually uses (see
    /// [`plural_categories_for`]); this maps a category to its
    /// position in that list, falling back to the last form.
    fn index_in(&self, categories: &[PluralCategory]) -> usize {
        categories
            .iter()
            .position(|c| c == self)
            .unwrap_or(categories.len() - 1)
    }
}

/// Categories a locale uses, in the order plural forms are stored.
/// Unknown locales get the common one/other pair.
pub fn plural_categories_for(locale: &str) -> &'static [PluralCategory] {
    use PluralCategory::*;
    match language_of(locale) {
        "ar" => &[Zero, One, Two, Few, Many, Other],
        // Bangla and English both distinguish one/other; the rule
        // for what counts as "one" differs (see plural_category).
        _ => &[One, Other],
    }
}

/// Language subtag of a locale: `bn_BD` / `bn-BD` -> `bn`,
/// lowercased.
pub fn language_of(locale: &str) -> &str {
    let end = locale
        .find(|c| c == '_' || c == '-')
        .unwrap_or(locale.len());
    &locale[..end]
}

/// CLDR plural category for `count` in `locale`.
///
/// - English: `one` iff count == 1.
/// - Bangla: `one` iff count is 0 or 1 (CLDR: i = 0 or n = 1).
/// - Arabic: zero/one/two for 0/1/2, `few` for n%100 in 3..=10,
///   `many` for n%100 in 11..=99, else `other`.
/// - Other locales: English rule as a documented approximation.
pub fn plural_category(locale: &str, count: u64) -> PluralCategory {
    use PluralCategory::*;
    match language_of(locale) {
        "bn" => {
            if count <= 1 {
                One
            } else {
                Other
            }
        }
        "ar" => match count {
            0 => Zero,
            1 => One,
            2 => Two,
            _ => match count % 100 {
                3..=10 => Few,
                11..=99 => Many,
                _ => Other,
            },
        },
        _ => {
            if count == 1 {
                One
            } else {
                Other
            }
        }
    }
}

/// One translated entry: plural forms in the locale's category
/// order. A plain (non-plural) entry has exactly one form.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub forms: Vec<String>,
}

/// String table: locale -> key -> entry.
#[derive(Debug, Clone)]
pub struct StringTable {
    default_locale: String,
    tables: BTreeMap<String, BTreeMap<String, Entry>>,
}

impl StringTable {
    pub fn new(default_locale: &str) -> StringTable {
        StringTable {
            default_locale: default_locale.to_string(),
            tables: BTreeMap::new(),
        }
    }

    pub fn default_locale(&self) -> &str {
        &self.default_locale
    }

    /// Locales present in the table, sorted.
    pub fn locales(&self) -> Vec<&str> {
        self.tables.keys().map(|s| s.as_str()).collect()
    }

    /// Insert or replace one entry directly.
    pub fn insert(&mut self, locale: &str, key: &str, forms: Vec<String>) {
        if forms.is_empty() {
            return;
        }
        self.tables
            .entry(locale.to_string())
            .or_default()
            .insert(key.to_string(), Entry { forms });
    }

    /// Fallback chain for a locale: itself, its language, the
    /// default locale, the default's language. Deduplicated.
    fn fallback_chain(&self, locale: &str) -> Vec<String> {
        let mut chain: Vec<String> = Vec::new();
        let mut push = |s: &str| {
            if !chain.iter().any(|c| c == s) {
                chain.push(s.to_string());
            }
        };
        push(locale);
        push(language_of(locale));
        push(&self.default_locale.clone());
        push(language_of(&self.default_locale.clone()));
        chain
    }

    fn lookup(&self, locale: &str, key: &str) -> Option<(&str, &Entry)> {
        for candidate in self.fallback_chain(locale) {
            if let Some(entry) = self
                .tables
                .get(&candidate)
                .and_then(|t| t.get(key))
            {
                // Leak-free way to return the matched locale name:
                // find its key in the map.
                let matched = self
                    .tables
                    .keys()
                    .find(|k| k.as_str() == candidate)
                    .map(|k| k.as_str())
                    .unwrap_or("");
                return Some((matched, entry));
            }
        }
        None
    }

    /// Translated string for `key`, or the key itself if no locale
    /// in the fallback chain has it. Plural entries return their
    /// first form; use [`StringTable::get_plural`] for counts.
    pub fn get(&self, locale: &str, key: &str) -> String {
        match self.lookup(locale, key) {
            Some((_, entry)) => entry.forms[0].clone(),
            None => key.to_string(),
        }
    }

    /// True if any locale in the fallback chain has `key`.
    pub fn has(&self, locale: &str, key: &str) -> bool {
        self.lookup(locale, key).is_some()
    }

    /// Plural-aware lookup: picks the form for `count` using the
    /// rules of the locale that actually supplied the entry (so a
    /// Bangla fallback uses Bangla rules even if `bn_BD` was
    /// asked). Missing key returns the key.
    pub fn get_plural(&self, locale: &str, key: &str, count: u64) -> String {
        match self.lookup(locale, key) {
            Some((matched_locale, entry)) => {
                if entry.forms.len() == 1 {
                    return entry.forms[0].clone();
                }
                let categories = plural_categories_for(matched_locale);
                let idx = plural_category(matched_locale, count)
                    .index_in(categories)
                    .min(entry.forms.len() - 1);
                entry.forms[idx].clone()
            }
            None => key.to_string(),
        }
    }

    /// Load CSV text (see module docs). Returns rows loaded.
    /// Empty cells mean "no translation" and are skipped, so
    /// fallback applies instead of showing a blank.
    pub fn load_csv(&mut self, text: &str) -> Result<usize, LocaleError> {
        let rows = parse_csv(text);
        let header = rows.first().ok_or(LocaleError::BadHeader)?;
        if header.first().map(|s| s.trim()) != Some("key") || header.len() < 2 {
            return Err(LocaleError::BadHeader);
        }
        let locales: Vec<String> = header[1..].iter().map(|s| s.trim().to_string()).collect();
        let mut loaded = 0;
        for (row_idx, row) in rows.iter().enumerate().skip(1) {
            if row.iter().all(|c| c.trim().is_empty()) {
                continue;
            }
            let key = row.first().map(|s| s.trim()).unwrap_or("");
            if key.is_empty() {
                return Err(LocaleError::Malformed {
                    line: row_idx + 1,
                    message: "row with empty key".to_string(),
                });
            }
            for (i, locale) in locales.iter().enumerate() {
                if let Some(cell) = row.get(i + 1) {
                    if !cell.is_empty() {
                        let forms: Vec<String> =
                            cell.split('|').map(|s| s.to_string()).collect();
                        self.insert(locale, key, forms);
                    }
                }
            }
            loaded += 1;
        }
        Ok(loaded)
    }

    /// Load PO-lite text for one locale (see module docs). Returns
    /// entries loaded. The header entry (`msgid ""`) is skipped.
    pub fn load_po(&mut self, locale: &str, text: &str) -> Result<usize, LocaleError> {
        let mut loaded = 0;
        let mut msgid: Option<String> = None;
        let mut forms: BTreeMap<usize, String> = BTreeMap::new();
        // Which string a bare "..." continuation line extends.
        #[derive(PartialEq)]
        enum Target {
            None,
            MsgId,
            Form(usize),
        }
        let mut target = Target::None;

        let flush = |table: &mut StringTable,
                         msgid: &mut Option<String>,
                         forms: &mut BTreeMap<usize, String>|
         -> usize {
            let mut n = 0;
            if let Some(id) = msgid.take() {
                if !id.is_empty() && !forms.is_empty() {
                    let max = *forms.keys().max().unwrap();
                    let vec: Vec<String> = (0..=max)
                        .map(|i| forms.get(&i).cloned().unwrap_or_default())
                        .collect();
                    table.insert(locale, &id, vec);
                    n = 1;
                }
            }
            forms.clear();
            n
        };

        for (line_idx, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let malformed = |message: &str| LocaleError::Malformed {
                line: line_idx + 1,
                message: message.to_string(),
            };
            if let Some(rest) = strip_keyword(line, "msgid_plural") {
                // Plural source string; key stays the singular msgid.
                parse_po_string(rest).ok_or_else(|| malformed("bad msgid_plural"))?;
                target = Target::None;
            } else if let Some(rest) = strip_keyword(line, "msgid") {
                loaded += flush(self, &mut msgid, &mut forms);
                msgid = Some(
                    parse_po_string(rest).ok_or_else(|| malformed("bad msgid"))?,
                );
                target = Target::MsgId;
            } else if let Some(rest) = strip_keyword(line, "msgstr") {
                let (index, rest) = if let Some(after) = rest.strip_prefix('[') {
                    let close = after
                        .find(']')
                        .ok_or_else(|| malformed("bad msgstr index"))?;
                    let index: usize = after[..close]
                        .trim()
                        .parse()
                        .map_err(|_| malformed("bad msgstr index"))?;
                    (index, after[close + 1..].trim_start())
                } else {
                    (0, rest)
                };
                let value =
                    parse_po_string(rest).ok_or_else(|| malformed("bad msgstr"))?;
                forms.insert(index, value);
                target = Target::Form(index);
            } else if line.starts_with('"') {
                let value =
                    parse_po_string(line).ok_or_else(|| malformed("bad string"))?;
                match target {
                    Target::MsgId => {
                        if let Some(id) = &mut msgid {
                            id.push_str(&value);
                        }
                    }
                    Target::Form(i) => {
                        forms.entry(i).or_default().push_str(&value);
                    }
                    Target::None => return Err(malformed("string with no msgid/msgstr")),
                }
            } else {
                return Err(malformed("unrecognised PO line"));
            }
        }
        loaded += flush(self, &mut msgid, &mut forms);
        Ok(loaded)
    }
}

/// Substitute `{0}`, `{1}`, ... placeholders. Unknown indices and
/// malformed braces are left as-is; `{{` and `}}` escape to single
/// braces.
pub fn format_args(template: &str, args: &[&str]) -> String {
    let mut out = String::with_capacity(template.len());
    let chars: Vec<char> = template.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '{' if i + 1 < chars.len() && chars[i + 1] == '{' => {
                out.push('{');
                i += 2;
            }
            '}' if i + 1 < chars.len() && chars[i + 1] == '}' => {
                out.push('}');
                i += 2;
            }
            '{' => {
                let mut j = i + 1;
                let mut digits = String::new();
                while j < chars.len() && chars[j].is_ascii_digit() {
                    digits.push(chars[j]);
                    j += 1;
                }
                if !digits.is_empty() && j < chars.len() && chars[j] == '}' {
                    if let Ok(index) = digits.parse::<usize>() {
                        if let Some(arg) = args.get(index) {
                            out.push_str(arg);
                            i = j + 1;
                            continue;
                        }
                    }
                }
                out.push('{');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Split CSV text into rows of fields. Handles quoted fields with
/// embedded commas, `""` quote escapes and newlines; `\r\n` line
/// endings are accepted.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut chars = text.chars().peekable();
    let mut in_quotes = false;
    let mut field_started = false;
    while let Some(c) = chars.next() {
        if in_quotes {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    in_quotes = false;
                }
            } else {
                field.push(c);
            }
        } else {
            match c {
                '"' if !field_started => {
                    in_quotes = true;
                    field_started = true;
                }
                ',' => {
                    row.push(std::mem::take(&mut field));
                    field_started = false;
                }
                '\n' => {
                    row.push(std::mem::take(&mut field));
                    field_started = false;
                    rows.push(std::mem::take(&mut row));
                }
                '\r' => {}
                _ => {
                    field.push(c);
                    field_started = true;
                }
            }
        }
    }
    if field_started || !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn strip_keyword<'a>(line: &'a str, keyword: &str) -> Option<&'a str> {
    let rest = line.strip_prefix(keyword)?;
    // Keyword must be followed by whitespace or '[' (msgstr[0]).
    if rest.starts_with(|c: char| c.is_whitespace()) || rest.starts_with('[') {
        Some(rest.trim_start())
    } else {
        None
    }
}

/// Parse a PO string literal `"..."` with `\"`, `\\`, `\n`, `\t`
/// escapes. Trailing content after the closing quote is an error.
fn parse_po_string(s: &str) -> Option<String> {
    let s = s.trim();
    let mut chars = s.chars();
    if chars.next() != Some('"') {
        return None;
    }
    let mut out = String::new();
    let mut closed = false;
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                closed = true;
                break;
            }
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            },
            _ => out.push(c),
        }
    }
    if !closed || !chars.as_str().trim().is_empty() {
        return None;
    }
    Some(out)
}
