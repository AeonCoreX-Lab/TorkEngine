//! Upload payload builder and retry policy.
//!
//! This module deliberately does **not** send anything: it builds
//! the HTTP request description (method, URL, headers, body) and
//! decides retry timing. The caller performs the actual request
//! with whatever HTTP stack the game already ships, and must only
//! do so for reports whose `user_consent` is true — the builder
//! enforces that gate.

use super::model::CrashReport;
use super::redact::Redactor;

#[derive(Clone, Debug)]
pub struct UploadConfig {
    /// Full endpoint URL, e.g. `https://crashes.example.com/v1/reports`.
    pub endpoint: String,
    /// Optional bearer token. Sent as `Authorization: Bearer …`.
    /// Never put a long-lived secret in a shipped game client;
    /// prefer a per-install token issued by your server.
    pub bearer_token: Option<String>,
    pub user_agent: String,
    pub timeout_ms: u64,
    pub retry: RetryPolicy,
}

impl UploadConfig {
    pub fn new(endpoint: impl Into<String>) -> Self {
        Self {
            endpoint: endpoint.into(),
            bearer_token: None,
            user_agent: "tork_crash/0.1".to_string(),
            timeout_ms: 10_000,
            retry: RetryPolicy::default(),
        }
    }
}

/// A ready-to-send HTTP request description. No socket is opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UploadPayload {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
    pub timeout_ms: u64,
    pub report_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UploadError {
    /// `user_consent` was false. Nothing may be uploaded.
    ConsentDenied,
    /// Endpoint was not an http(s) URL.
    InvalidEndpoint(String),
}

impl std::fmt::Display for UploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UploadError::ConsentDenied => write!(f, "user consent not granted; upload refused"),
            UploadError::InvalidEndpoint(u) => write!(f, "invalid upload endpoint: {u}"),
        }
    }
}
impl std::error::Error for UploadError {}

/// Build the upload payload for a report. The report is redacted
/// with `redactor` first; the caller's copy is unchanged.
pub fn build_payload(
    report: &CrashReport,
    config: &UploadConfig,
    redactor: &Redactor,
) -> Result<UploadPayload, UploadError> {
    if !report.user_consent {
        return Err(UploadError::ConsentDenied);
    }
    if !(config.endpoint.starts_with("https://") || config.endpoint.starts_with("http://"))
        || config.endpoint.contains(char::is_whitespace)
    {
        return Err(UploadError::InvalidEndpoint(config.endpoint.clone()));
    }
    let body = report.redacted(redactor).to_json();
    let mut headers = vec![
        ("Content-Type".to_string(), "application/json".to_string()),
        ("User-Agent".to_string(), config.user_agent.clone()),
        ("X-Tork-Report-Id".to_string(), report.report_id.clone()),
        ("Content-Length".to_string(), body.len().to_string()),
    ];
    if let Some(token) = &config.bearer_token {
        if !token.is_empty() {
            headers.push(("Authorization".to_string(), format!("Bearer {token}")));
        }
    }
    Ok(UploadPayload {
        method: "POST",
        url: config.endpoint.clone(),
        headers,
        body,
        timeout_ms: config.timeout_ms,
        report_id: report.report_id.clone(),
    })
}

/// Exponential backoff with deterministic jitter (seeded by the
/// caller, e.g. from the report id hash, so tests are stable and
/// a fleet of clients does not retry in lockstep).
#[derive(Clone, Debug)]
pub struct RetryPolicy {
    pub max_attempts: u32,
    pub base_delay_ms: u64,
    pub max_delay_ms: u64,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self { max_attempts: 5, base_delay_ms: 1_000, max_delay_ms: 60_000 }
    }
}

impl RetryPolicy {
    /// Delay before retry number `attempt` (1 = first retry), or
    /// `None` when attempts are exhausted. `jitter_seed` spreads
    /// clients: the delay is scaled into [50%, 100%] of the
    /// exponential value.
    pub fn delay_for_attempt(&self, attempt: u32, jitter_seed: u64) -> Option<u64> {
        if attempt == 0 || attempt >= self.max_attempts {
            return None;
        }
        let shift = (attempt - 1).min(20);
        let exp = self.base_delay_ms.saturating_mul(1u64 << shift).min(self.max_delay_ms);
        // Simple LCG step for a stable pseudo-random fraction.
        let x = jitter_seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407)
            .wrapping_add(attempt as u64);
        let frac_permille = 500 + ((x >> 33) % 501); // 500..=1000
        Some(exp.saturating_mul(frac_permille) / 1000)
    }

    /// Whether an HTTP outcome is worth retrying. `None` means a
    /// network-level failure (DNS, timeout, reset).
    pub fn should_retry(&self, status: Option<u16>, attempt: u32) -> bool {
        if attempt >= self.max_attempts {
            return false;
        }
        match status {
            None => true,
            Some(429) => true,
            Some(s) => (500..=599).contains(&s),
        }
    }

    /// Honour a server `Retry-After` (seconds) when present,
    /// clamped to `max_delay_ms`; otherwise the backoff delay.
    pub fn delay_with_retry_after(
        &self,
        attempt: u32,
        jitter_seed: u64,
        retry_after_secs: Option<u64>,
    ) -> Option<u64> {
        if attempt == 0 || attempt >= self.max_attempts {
            return None;
        }
        match retry_after_secs {
            Some(secs) => Some(secs.saturating_mul(1000).min(self.max_delay_ms)),
            None => self.delay_for_attempt(attempt, jitter_seed),
        }
    }
}
