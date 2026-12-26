//! Privacy redaction: scrub usernames and home-directory paths out
//! of text before a report leaves the machine.
//!
//! This is best-effort string scrubbing, not a guarantee: secrets
//! embedded in free-form messages (tokens, passwords) are the
//! caller's responsibility not to record in the first place.

/// Scrubs known usernames / home paths, plus the common
/// `/home/<user>/`, `/Users/<user>/` and `C:\Users\<user>\` shapes
/// even when the exact username is unknown.
#[derive(Clone, Debug, Default)]
pub struct Redactor {
    usernames: Vec<String>,
    home_paths: Vec<String>,
    scrub_emails: bool,
}

impl Redactor {
    pub fn new() -> Self {
        Self { scrub_emails: true, ..Self::default() }
    }

    /// Redactor seeded from the environment (`HOME`/`USERPROFILE`,
    /// `USER`/`USERNAME`) when those variables are present.
    pub fn from_env() -> Self {
        let mut r = Self::new();
        for key in ["HOME", "USERPROFILE"] {
            if let Ok(v) = std::env::var(key) {
                if !v.is_empty() {
                    r.home_paths.push(v);
                }
            }
        }
        for key in ["USER", "USERNAME"] {
            if let Ok(v) = std::env::var(key) {
                if v.len() >= 2 {
                    r.usernames.push(v);
                }
            }
        }
        r
    }

    pub fn with_username(mut self, name: impl Into<String>) -> Self {
        let name = name.into();
        if name.len() >= 2 {
            self.usernames.push(name);
        }
        self
    }
    pub fn with_home_path(mut self, path: impl Into<String>) -> Self {
        let path = path.into();
        if !path.is_empty() {
            self.home_paths.push(path);
        }
        self
    }
    pub fn scrub_emails(mut self, on: bool) -> Self {
        self.scrub_emails = on;
        self
    }

    pub fn scrub(&self, text: &str) -> String {
        let mut out = text.to_string();
        // Exact home paths first (longest first so nested homes win).
        let mut homes = self.home_paths.clone();
        homes.sort_by_key(|h| std::cmp::Reverse(h.len()));
        for home in &homes {
            out = out.replace(home.as_str(), "~");
            // Windows spelling of the same path.
            let win = home.replace('/', "\\");
            if win != *home {
                out = out.replace(&win, "~");
            }
        }
        out = scrub_user_dirs(&out, "/home/");
        out = scrub_user_dirs(&out, "/Users/");
        out = scrub_user_dirs(&out, "\\Users\\");
        out = scrub_user_dirs(&out, "/data/user/0/");
        for name in &self.usernames {
            out = replace_word(&out, name, "<user>");
        }
        if self.scrub_emails {
            out = scrub_emails(&out);
        }
        out
    }
}

/// Replace `<prefix><one path segment>` with `<prefix><user>`.
fn scrub_user_dirs(text: &str, prefix: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find(prefix) {
        let (before, after) = rest.split_at(idx + prefix.len());
        out.push_str(before);
        // The username segment runs until a path separator, quote,
        // whitespace or end of string.
        let end = after
            .find(|c: char| matches!(c, '/' | '\\' | '"' | '\'' | ' ' | '\t' | '\n' | ':' | ';' | ','))
            .unwrap_or(after.len());
        if end == 0 {
            rest = after;
            continue;
        }
        out.push_str("<user>");
        rest = &after[end..];
    }
    out.push_str(rest);
    out
}

/// Replace whole-word occurrences (non-alphanumeric boundaries).
fn replace_word(text: &str, word: &str, replacement: &str) -> String {
    if word.is_empty() {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(idx) = rest.find(word) {
        let before_ok = rest[..idx].chars().next_back().map_or(true, |c| !c.is_alphanumeric() && c != '_');
        let after = &rest[idx + word.len()..];
        let after_ok = after.chars().next().map_or(true, |c| !c.is_alphanumeric() && c != '_');
        out.push_str(&rest[..idx]);
        if before_ok && after_ok {
            out.push_str(replacement);
        } else {
            out.push_str(word);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

/// Replace `something@host.tld` shapes with `<email>`.
fn scrub_emails(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        // Walk back over the local part.
        let mut start = at;
        for (i, c) in rest[..at].char_indices().rev() {
            if c.is_alphanumeric() || matches!(c, '.' | '_' | '-' | '+') {
                start = i;
            } else {
                break;
            }
        }
        // Walk forward over the domain; require a dot inside it.
        let domain = &rest[at + 1..];
        let dend = domain
            .find(|c: char| !(c.is_alphanumeric() || matches!(c, '.' | '-')))
            .unwrap_or(domain.len());
        let domain_part = &domain[..dend];
        if start < at && domain_part.contains('.') && !domain_part.starts_with('.') {
            out.push_str(&rest[..start]);
            out.push_str("<email>");
            rest = &domain[dend..];
        } else {
            out.push_str(&rest[..at + 1]);
            rest = &rest[at + 1..];
        }
    }
    out.push_str(rest);
    out
}
