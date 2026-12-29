//! Measured GI cost: timestamp samples -> summaries -> calibrated
//! tier choice.
//!
//! [`crate::gi_tier::estimate_gi_cost`] is a planning model. This
//! module is the other half: what a device actually measured.
//! The RenderingDevice harness (`gpu/tork_gpu_harness.gd`)
//! brackets the GI pass segment with `capture_timestamp` markers
//! and reports one JSON document per measurement run; the same
//! document is what the editor's Render dock records and what
//! [`GiMeasuredCostTable::parse_json`] reads here. One format,
//! three consumers, no side channel.
//!
//! Methodology (also `docs/gi-measured-cost.md`):
//!
//! - Samples are GPU-timestamp deltas around the GI segment only
//!   (screen-space gather / SSGI / cascade / brixel passes), not
//!   whole-frame times, so non-GI work never inflates a tier.
//! - The first samples after a mode switch are discarded as
//!   warmup (pipeline compile, cache fill); the harness does
//!   this and reports how many it dropped.
//! - Summaries are median + p95 (nearest-rank), never a bare
//!   mean: frame-time distributions are skewed, and the median
//!   is what the switcher budget compares against while p95 is
//!   the hitch risk.
//! - A mode needs a minimum sample count before it may calibrate
//!   anything; below it the mode is listed as insufficient and
//!   the planning estimate stands, labelled as such.
//! - Calibration is a per-mode factor (measured median / planning
//!   estimate at the measured scene) applied to the planning
//!   estimate at the target scene. It transfers the *device's*
//!   relative speed, not an absolute number to a different
//!   resolution, and every calibrated value carries its source
//!   and a confidence so UIs cannot present it as a measurement.
//! - Provenance is explicit: `lavapipe_ci` numbers are CPU-Vulkan
//!   wiring/timing proof, never real-GPU performance. Only
//!   `real_gpu` tables may calibrate a shipping budget, and even
//!   then the adapter name travels with the table.

use crate::gi_tier::{
    estimate_gi_cost, select_gi_tier_with_cost_ms, GiCostEstimate, GiDeviceCaps, GiSceneSize,
    GiSelection, GiTierRequest, GiTierSwitcher,
};
use crate::preset::GiMode;

/// Where a cost number came from. Serialised names are stable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GiCostProvenance {
    /// Planning model only; nothing was measured.
    PlanningEstimate,
    /// Mesa lavapipe (CPU Vulkan) in CI: dispatch/timing wiring
    /// proof, not device performance.
    LavapipeCi,
    /// A real GPU through RenderingDevice timestamps.
    RealGpu,
    /// CPU reference solver timing (algorithmic cost only).
    CpuReference,
}

impl GiCostProvenance {
    pub fn name(self) -> &'static str {
        match self {
            GiCostProvenance::PlanningEstimate => "planning_estimate",
            GiCostProvenance::LavapipeCi => "lavapipe_ci",
            GiCostProvenance::RealGpu => "real_gpu",
            GiCostProvenance::CpuReference => "cpu_reference",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "planning_estimate" => Some(Self::PlanningEstimate),
            "lavapipe_ci" => Some(Self::LavapipeCi),
            "real_gpu" => Some(Self::RealGpu),
            "cpu_reference" => Some(Self::CpuReference),
            _ => None,
        }
    }

    /// Whether numbers with this provenance may calibrate a
    /// shipping frame budget. Lavapipe/CPU numbers prove the
    /// harness measures the right segment; they must never set
    /// a device budget.
    pub fn may_calibrate_budget(self) -> bool {
        matches!(self, GiCostProvenance::RealGpu)
    }
}

/// How one reported cost value was derived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GiCostSource {
    /// Median of samples at exactly this scene size.
    Measured,
    /// Planning estimate scaled by this device's measured
    /// factor for the mode.
    Calibrated,
    /// Planning estimate, no usable measurement for the mode.
    PlanningEstimate,
}

impl GiCostSource {
    pub fn name(self) -> &'static str {
        match self {
            GiCostSource::Measured => "measured",
            GiCostSource::Calibrated => "calibrated",
            GiCostSource::PlanningEstimate => "planning_estimate",
        }
    }
}

/// One GI-segment timing sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiMeasuredSample {
    pub mode: GiMode,
    /// GPU timestamp delta around the GI segment, milliseconds.
    pub gpu_ms: f32,
    /// CPU submission delta for the same segment, if captured.
    pub cpu_ms: Option<f32>,
    pub frame: u64,
}

/// Robust summary of one mode's samples.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiCostSummary {
    pub mode: GiMode,
    pub samples: u32,
    /// Samples rejected as non-finite/negative before summary.
    pub rejected: u32,
    pub median_ms: f32,
    pub p95_ms: f32,
    pub min_ms: f32,
    pub max_ms: f32,
    pub mean_ms: f32,
    pub stddev_ms: f32,
    pub cpu_median_ms: Option<f32>,
    /// Median relative to the screen-space median in the same
    /// table, when both were measured. `None` until a table
    /// fills it (a lone summary has no baseline).
    pub relative_to_screen_space: Option<f32>,
}

impl GiCostSummary {
    /// Coefficient of variation (stddev / mean); the spread
    /// term of calibration confidence. 0 = perfectly steady.
    pub fn coefficient_of_variation(&self) -> f32 {
        if self.mean_ms > 0.0 {
            self.stddev_ms / self.mean_ms
        } else {
            0.0
        }
    }
}

/// Why a measured table could not be built or parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GiCostError {
    /// No mode reached the minimum sample count.
    NoUsableModes,
    /// JSON document is not a `tork_gi_cost` document.
    NotGiCostDocument,
    /// A required field is missing or malformed.
    Malformed(&'static str),
    /// Provenance string is not a known provenance.
    UnknownProvenance,
}

impl std::fmt::Display for GiCostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GiCostError::NoUsableModes => {
                write!(f, "no GI mode reached the minimum sample count")
            }
            GiCostError::NotGiCostDocument => {
                write!(f, "not a tork_gi_cost document")
            }
            GiCostError::Malformed(field) => {
                write!(f, "malformed or missing field: {field}")
            }
            GiCostError::UnknownProvenance => {
                write!(f, "unknown GI cost provenance")
            }
        }
    }
}

impl std::error::Error for GiCostError {}

fn median_sorted(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// Summarise raw millisecond values. Non-finite and negative
/// values are rejected and counted, never averaged in. Returns
/// `None` when no usable value remains.
pub fn summarise_ms(mode: GiMode, values_ms: &[f32]) -> Option<GiCostSummary> {
    summarise_samples(
        mode,
        &values_ms
            .iter()
            .map(|&gpu_ms| GiMeasuredSample {
                mode,
                gpu_ms,
                cpu_ms: None,
                frame: 0,
            })
            .collect::<Vec<_>>(),
    )
}

/// Summarise samples for one mode (samples of other modes are
/// ignored, so a mixed stream can be passed per mode).
pub fn summarise_samples(mode: GiMode, samples: &[GiMeasuredSample]) -> Option<GiCostSummary> {
    let mut gpu: Vec<f64> = Vec::new();
    let mut cpu: Vec<f64> = Vec::new();
    let mut rejected = 0u32;
    for sample in samples.iter().filter(|s| s.mode == mode) {
        if sample.gpu_ms.is_finite() && sample.gpu_ms >= 0.0 {
            gpu.push(sample.gpu_ms as f64);
            if let Some(cpu_ms) = sample.cpu_ms {
                if cpu_ms.is_finite() && cpu_ms >= 0.0 {
                    cpu.push(cpu_ms as f64);
                }
            }
        } else {
            rejected += 1;
        }
    }
    if gpu.is_empty() {
        return None;
    }
    gpu.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    cpu.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = gpu.len() as f64;
    let mean = gpu.iter().sum::<f64>() / n;
    let variance = gpu.iter().map(|v| (v - mean) * (v - mean)).sum::<f64>() / n;
    // Nearest-rank p95: the value 95% of samples are at or below.
    let p95_index = ((0.95 * n).ceil() as usize).clamp(1, gpu.len()) - 1;
    Some(GiCostSummary {
        mode,
        samples: gpu.len() as u32,
        rejected,
        median_ms: median_sorted(&gpu) as f32,
        p95_ms: gpu[p95_index] as f32,
        min_ms: gpu[0] as f32,
        max_ms: gpu[gpu.len() - 1] as f32,
        mean_ms: mean as f32,
        stddev_ms: variance.sqrt() as f32,
        cpu_median_ms: if cpu.is_empty() {
            None
        } else {
            Some(median_sorted(&cpu) as f32)
        },
        relative_to_screen_space: None,
    })
}

/// A cost value with its derivation and confidence attached.
/// Confidence is 0..1: sample count and spread for measured /
/// calibrated values, a fixed low value for planning estimates.
/// It is a UI honesty signal, not a statistical guarantee.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GiCalibratedCost {
    pub ms: f32,
    pub source: GiCostSource,
    pub provenance: GiCostProvenance,
    pub confidence: f32,
    /// The planning estimate the value derives from.
    pub estimate: GiCostEstimate,
    /// Measured summary behind the value, when one exists.
    pub summary: Option<GiCostSummary>,
}

/// Default minimum samples before a mode may calibrate. At
/// 60 FPS this is a quarter second of steady state per mode.
pub const DEFAULT_MIN_SAMPLES: u32 = 15;

/// Measured costs for as many modes as reached the sample floor,
/// at one scene size, on one adapter, with one provenance.
#[derive(Debug, Clone, PartialEq)]
pub struct GiMeasuredCostTable {
    pub provenance: GiCostProvenance,
    /// Adapter name as reported by the device (e.g. an
    /// `llvmpipe` string in CI). Travels with the numbers so a
    /// table can never be mistaken for another device's.
    pub adapter: String,
    pub scene: GiSceneSize,
    pub summaries: Vec<GiCostSummary>,
    /// Modes that were sampled but stayed under the floor.
    pub insufficient: Vec<GiMode>,
    /// Warmup samples the harness discarded before recording.
    pub warmup_discarded: u32,
}

impl GiMeasuredCostTable {
    /// Build from a raw sample stream. Modes under
    /// `min_samples` usable samples are excluded and listed in
    /// `insufficient`; if none qualify the table is an error,
    /// never an empty table that looks measured.
    pub fn from_samples(
        provenance: GiCostProvenance,
        adapter: impl Into<String>,
        scene: GiSceneSize,
        samples: &[GiMeasuredSample],
        min_samples: u32,
        warmup_discarded: u32,
    ) -> Result<Self, GiCostError> {
        let mut summaries = Vec::new();
        let mut insufficient = Vec::new();
        for mode in GiMode::ALL {
            match summarise_samples(mode, samples) {
                Some(summary) if summary.samples >= min_samples.max(1) => summaries.push(summary),
                Some(_) => insufficient.push(mode),
                None => {}
            }
        }
        if summaries.is_empty() {
            return Err(GiCostError::NoUsableModes);
        }
        let mut table = Self {
            provenance,
            adapter: adapter.into(),
            scene,
            summaries,
            insufficient,
            warmup_discarded,
        };
        table.fill_relative();
        Ok(table)
    }

    fn fill_relative(&mut self) {
        let baseline = self
            .summaries
            .iter()
            .find(|s| s.mode == GiMode::ScreenSpace)
            .map(|s| s.median_ms)
            .filter(|m| *m > 0.0);
        if let Some(baseline) = baseline {
            for summary in &mut self.summaries {
                summary.relative_to_screen_space = Some(summary.median_ms / baseline);
            }
        }
    }

    pub fn get(&self, mode: GiMode) -> Option<&GiCostSummary> {
        self.summaries.iter().find(|s| s.mode == mode)
    }

    pub fn modes(&self) -> Vec<GiMode> {
        self.summaries.iter().map(|s| s.mode).collect()
    }

    /// Measured median / planning estimate at the measured
    /// scene: how much faster/slower this device is than the
    /// planning anchor for this mode. `None` without a summary.
    pub fn calibration_factor(&self, mode: GiMode) -> Option<f32> {
        let summary = self.get(mode)?;
        let estimate = estimate_gi_cost(mode, &self.scene).est_ms;
        if estimate > 0.0 {
            Some(summary.median_ms / estimate)
        } else {
            None
        }
    }

    fn confidence(&self, summary: &GiCostSummary, exact_scene: bool) -> f32 {
        // Sample term saturates at 60 samples; spread term
        // decays with coefficient of variation; transferring to
        // a different scene size costs a fixed factor.
        let sample_term = (summary.samples as f32 / 60.0).min(1.0);
        let spread_term = 1.0 / (1.0 + summary.coefficient_of_variation() * 2.0);
        let scene_term = if exact_scene { 1.0 } else { 0.8 };
        (0.25 + 0.75 * sample_term) * spread_term * scene_term
    }

    /// Cost of `mode` at `target_scene`, measured when the
    /// scene matches the table, calibrated when the mode was
    /// measured at another scene, planning estimate otherwise.
    pub fn calibrated_cost(&self, mode: GiMode, target_scene: &GiSceneSize) -> GiCalibratedCost {
        let estimate = estimate_gi_cost(mode, target_scene);
        let exact_scene = target_scene.width == self.scene.width
            && target_scene.height == self.scene.height
            && target_scene.allocated_bricks == self.scene.allocated_bricks
            && target_scene.triangle_count == self.scene.triangle_count;
        match self.get(mode) {
            Some(summary) if exact_scene => GiCalibratedCost {
                ms: summary.median_ms,
                source: GiCostSource::Measured,
                provenance: self.provenance,
                confidence: self.confidence(summary, true),
                estimate,
                summary: Some(*summary),
            },
            Some(summary) => {
                let factor = self.calibration_factor(mode).unwrap_or(1.0);
                GiCalibratedCost {
                    ms: estimate.est_ms * factor,
                    source: GiCostSource::Calibrated,
                    provenance: self.provenance,
                    confidence: self.confidence(summary, false),
                    estimate,
                    summary: Some(*summary),
                }
            }
            None => GiCalibratedCost {
                ms: estimate.est_ms,
                source: GiCostSource::PlanningEstimate,
                provenance: GiCostProvenance::PlanningEstimate,
                confidence: 0.25,
                estimate,
                summary: None,
            },
        }
    }

    /// Predicted milliseconds for every mode at a scene, for
    /// feeding the runtime switcher's promotion gate.
    pub fn predicted_ms(&self, mode: GiMode, target_scene: &GiSceneSize) -> f32 {
        self.calibrated_cost(mode, target_scene).ms
    }

    /// Serialise as the one-line JSON document the harness
    /// prints (`GI_COST_JSON {...}`) and the editor records.
    pub fn to_json(&self) -> String {
        let mut modes = String::new();
        for (i, summary) in self.summaries.iter().enumerate() {
            if i > 0 {
                modes.push(',');
            }
            modes.push_str(&format!(
                "\"{}\":{{\"samples\":{},\"median_ms\":{:.6},\"p95_ms\":{:.6},\"min_ms\":{:.6},\"max_ms\":{:.6},\"mean_ms\":{:.6},\"stddev_ms\":{:.6},\"cpu_median_ms\":{}}}",
                summary.mode.name(),
                summary.samples,
                summary.median_ms,
                summary.p95_ms,
                summary.min_ms,
                summary.max_ms,
                summary.mean_ms,
                summary.stddev_ms,
                match summary.cpu_median_ms {
                    Some(v) => format!("{v:.6}"),
                    None => "null".to_string(),
                },
            ));
        }
        format!(
            "{{\"kind\":\"tork_gi_cost\",\"version\":1,\"provenance\":\"{}\",\"adapter\":{},\"width\":{},\"height\":{},\"allocated_bricks\":{},\"triangle_count\":{},\"warmup_discarded\":{},\"modes\":{{{}}}}}",
            self.provenance.name(),
            json_string(&self.adapter),
            self.scene.width,
            self.scene.height,
            self.scene.allocated_bricks,
            self.scene.triangle_count,
            self.warmup_discarded,
            modes,
        )
    }

    /// Parse the harness/editor JSON document. Hand-rolled for
    /// this crate's zero-dependency rule; it validates the kind
    /// tag, provenance and every number it reads, and refuses
    /// documents whose modes carry no usable summary. Unknown
    /// extra fields are ignored so the format can grow.
    pub fn parse_json(text: &str) -> Result<Self, GiCostError> {
        let text = text.trim();
        // Accept the harness log line prefix as well as bare JSON.
        let text = text.strip_prefix("GI_COST_JSON ").unwrap_or(text).trim();
        if !text.contains("\"kind\":\"tork_gi_cost\"")
            && !text.contains("\"kind\": \"tork_gi_cost\"")
        {
            return Err(GiCostError::NotGiCostDocument);
        }
        let provenance_name =
            json_string_field(text, "provenance").ok_or(GiCostError::Malformed("provenance"))?;
        let provenance =
            GiCostProvenance::from_name(&provenance_name).ok_or(GiCostError::UnknownProvenance)?;
        let adapter = json_string_field(text, "adapter").unwrap_or_default();
        let scene = GiSceneSize {
            width: json_u32_field(text, "width").ok_or(GiCostError::Malformed("width"))?,
            height: json_u32_field(text, "height").ok_or(GiCostError::Malformed("height"))?,
            allocated_bricks: json_u32_field(text, "allocated_bricks").unwrap_or(0),
            triangle_count: json_u32_field(text, "triangle_count").unwrap_or(0),
        };
        let warmup_discarded = json_u32_field(text, "warmup_discarded").unwrap_or(0);
        let mut summaries = Vec::new();
        for mode in GiMode::ALL {
            let Some(object) = json_mode_object(text, mode.name()) else {
                continue;
            };
            let samples = json_u32_field(&object, "samples").unwrap_or(0);
            let median_ms = json_f32_field(&object, "median_ms")
                .filter(|v| v.is_finite() && *v >= 0.0)
                .ok_or(GiCostError::Malformed("median_ms"))?;
            if samples == 0 {
                continue;
            }
            summaries.push(GiCostSummary {
                mode,
                samples,
                rejected: 0,
                median_ms,
                p95_ms: json_f32_field(&object, "p95_ms").unwrap_or(median_ms),
                min_ms: json_f32_field(&object, "min_ms").unwrap_or(median_ms),
                max_ms: json_f32_field(&object, "max_ms").unwrap_or(median_ms),
                mean_ms: json_f32_field(&object, "mean_ms").unwrap_or(median_ms),
                stddev_ms: json_f32_field(&object, "stddev_ms").unwrap_or(0.0),
                cpu_median_ms: json_f32_field(&object, "cpu_median_ms"),
                relative_to_screen_space: None,
            });
        }
        if summaries.is_empty() {
            return Err(GiCostError::NoUsableModes);
        }
        let mut table = Self {
            provenance,
            adapter,
            scene,
            summaries,
            insufficient: Vec::new(),
            warmup_discarded,
        };
        table.fill_relative();
        Ok(table)
    }
}

/// Tier selection whose budget check uses measured/calibrated
/// costs from `table` instead of planning estimates. Hard caps
/// and override semantics are exactly [`crate::gi_tier`]'s;
/// only the millisecond figure per mode changes. Returns the
/// selection plus the calibrated cost of the chosen mode, so a
/// debug overlay can show source and confidence next to it.
///
/// A `lavapipe_ci`/`cpu_reference` table still selects (the
/// relative ordering is real), but callers must not present
/// the result as a device budget; check
/// [`GiCostProvenance::may_calibrate_budget`].
pub fn select_gi_tier_measured(
    request: &GiTierRequest,
    caps: &GiDeviceCaps,
    scene: &GiSceneSize,
    table: &GiMeasuredCostTable,
) -> (GiSelection, GiCalibratedCost) {
    let selection = select_gi_tier_with_cost_ms(request, caps, scene, &|mode| {
        table.predicted_ms(mode, scene)
    });
    let cost = table.calibrated_cost(selection.mode, scene);
    (selection, cost)
}

impl GiTierSwitcher {
    /// Feed this switcher the table's predicted cost for every
    /// mode at `scene`, so promotion is gated on the measured
    /// cost of the rung it would enter, not only on frame-time
    /// headroom. Modes the table did not measure keep their
    /// planning estimate as the prediction, labelled by the
    /// table's provenance at the call site.
    pub fn apply_measured_table(&mut self, table: &GiMeasuredCostTable, scene: &GiSceneSize) {
        for mode in GiMode::ALL {
            self.set_predicted_cost(mode, Some(table.predicted_ms(mode, scene)));
        }
    }
}

fn json_string(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Value span after `"key":` in a flat-ish JSON object.
fn json_value_span<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let needle = format!("\"{key}\"");
    let mut search_from = 0;
    loop {
        let at = text[search_from..].find(&needle)? + search_from;
        let rest = text[at + needle.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            return Some(rest.trim_start());
        }
        search_from = at + needle.len();
    }
}

fn json_string_field(text: &str, key: &str) -> Option<String> {
    let rest = json_value_span(text, key)?.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    loop {
        match chars.next()? {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
}

fn json_number_field(text: &str, key: &str) -> Option<f64> {
    let rest = json_value_span(text, key)?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.' | 'e' | 'E')))
        .unwrap_or(rest.len());
    if end == 0 {
        return None;
    }
    rest[..end].parse::<f64>().ok()
}

fn json_f32_field(text: &str, key: &str) -> Option<f32> {
    json_number_field(text, key).map(|v| v as f32)
}

fn json_u32_field(text: &str, key: &str) -> Option<u32> {
    json_number_field(text, key)
        .filter(|v| *v >= 0.0)
        .map(|v| v as u32)
}

/// The `{...}` object for one mode inside `"modes"`. Mode names
/// are unique keys in the document, so a key search plus brace
/// matching is exact for this format.
fn json_mode_object(text: &str, mode_name: &str) -> Option<String> {
    let rest = json_value_span(text, mode_name)?;
    let rest = rest.strip_prefix('{')?;
    let mut depth = 1i32;
    for (i, ch) in rest.char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(rest[..i].to_string());
                }
            }
            _ => {}
        }
    }
    None
}
