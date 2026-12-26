//! Chrome Trace Event JSON export (the format `chrome://tracing`
//! and Perfetto open). Hand-written JSON: no serde dependency for
//! one fixed-shape document, and names are escaped properly.
//!
//! Mapping:
//! * zones    -> complete events (`"ph":"X"`, ts + dur, per thread)
//! * frames   -> instant events (`"ph":"i"`) on thread 0, plus the
//!   frame duration in `args`
//! * counters -> counter events (`"ph":"C"`, value in `args`)

use crate::event::{Event, EventKind};
use crate::profiler::Profiler;
use std::fmt::Write as _;

impl Profiler {
    /// Export all stored events as a Chrome trace JSON document.
    pub fn export_chrome_trace(&self) -> String {
        export_chrome_trace(&self.events())
    }
}

pub fn export_chrome_trace(events: &[Event]) -> String {
    let mut out = String::with_capacity(events.len() * 96 + 32);
    out.push_str("{\"traceEvents\":[");
    for (i, event) in events.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        write_event(&mut out, event);
    }
    out.push_str("]}");
    out
}

fn write_event(out: &mut String, event: &Event) {
    let ts_us = event.start_ns as f64 / 1000.0;
    match event.kind {
        EventKind::Zone { dur_ns, depth } => {
            let _ = write!(
                out,
                "{{\"name\":{},\"cat\":\"zone\",\"ph\":\"X\",\"ts\":{:.3},\"dur\":{:.3},\"pid\":1,\"tid\":{},\"args\":{{\"depth\":{}}}}}",
                json_string(event.name),
                ts_us,
                dur_ns as f64 / 1000.0,
                event.thread_id,
                depth
            );
        }
        EventKind::Frame { index, dur_ns } => {
            let _ = write!(
                out,
                "{{\"name\":\"frame\",\"cat\":\"frame\",\"ph\":\"i\",\"s\":\"g\",\"ts\":{:.3},\"pid\":1,\"tid\":0,\"args\":{{\"index\":{},\"dur_us\":{:.3}}}}}",
                ts_us,
                index,
                dur_ns as f64 / 1000.0
            );
        }
        EventKind::Counter { value } => {
            let _ = write!(
                out,
                "{{\"name\":{},\"cat\":\"counter\",\"ph\":\"C\",\"ts\":{:.3},\"pid\":1,\"tid\":{},\"args\":{{\"value\":{}}}}}",
                json_string(event.name),
                ts_us,
                event.thread_id,
                json_number(value)
            );
        }
    }
}

/// JSON string literal with the escapes JSON requires.
fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for ch in s.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// JSON has no NaN/Infinity; emit 0 for non-finite counter values
/// rather than producing an unparseable trace.
fn json_number(v: f64) -> String {
    if v.is_finite() {
        format!("{v}")
    } else {
        "0".to_string()
    }
}
