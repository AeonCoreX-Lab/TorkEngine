//! Report a measured GI cost document: parse the harness
//! `GI_COST_JSON` line (file argument or stdin), print the
//! per-mode summaries with provenance, the calibration
//! factor against the planning model, and what tier a
//! 2 ms GI budget would select on that device.
//!
//! Usage:
//!   cargo run --example gi_cost_report -- cost.json
//!   grep GI_COST_JSON lavapipe.log | cargo run --example gi_cost_report

use std::io::Read;

use tork_gpu::{
    select_gi_tier_measured, GiDeviceCaps, GiMeasuredCostTable, GiMode, GiTier, GiTierRequest,
    WorldGiPreference,
};

fn main() {
    let text = match std::env::args().nth(1) {
        Some(path) => {
            std::fs::read_to_string(&path).unwrap_or_else(|err| panic!("cannot read {path}: {err}"))
        }
        None => {
            let mut buffer = String::new();
            std::io::stdin()
                .read_to_string(&mut buffer)
                .expect("read stdin");
            buffer
        }
    };
    // Accept a full log: take the GI_COST_JSON line if present.
    let document = text
        .lines()
        .find(|line| line.contains("GI_COST_JSON"))
        .unwrap_or(text.trim());
    let table = GiMeasuredCostTable::parse_json(document)
        .unwrap_or_else(|err| panic!("invalid GI cost document: {err}"));

    println!(
        "adapter={} provenance={} scene={}x{} bricks={} triangles={} warmup_discarded={}",
        table.adapter,
        table.provenance.name(),
        table.scene.width,
        table.scene.height,
        table.scene.allocated_bricks,
        table.scene.triangle_count,
        table.warmup_discarded,
    );
    if !table.provenance.may_calibrate_budget() {
        println!(
            "note: {} numbers prove the measurement path; \
             they must not calibrate a shipping budget",
            table.provenance.name()
        );
    }
    for mode in GiMode::ALL {
        match table.get(mode) {
            Some(summary) => println!(
                "{:<14} samples={:<4} median_ms={:>10.3} p95_ms={:>10.3} \
                 relative={} calibration_factor={}",
                mode.name(),
                summary.samples,
                summary.median_ms,
                summary.p95_ms,
                summary
                    .relative_to_screen_space
                    .map(|v| format!("{v:.2}x"))
                    .unwrap_or_else(|| "-".to_string()),
                table
                    .calibration_factor(mode)
                    .map(|v| format!("{v:.2}x"))
                    .unwrap_or_else(|| "-".to_string()),
            ),
            None => println!("{:<14} not measured", mode.name()),
        }
    }
    let request = GiTierRequest {
        desired_tier: GiTier::Ultra,
        preference: WorldGiPreference::Brixel,
        budget_ms: Some(2.0),
        ..GiTierRequest::default()
    };
    let caps = GiDeviceCaps {
        world_gi_supported: true,
        vram_mb: 8192,
        mobile: false,
    };
    let (selection, cost) = select_gi_tier_measured(&request, &caps, &table.scene, &table);
    println!(
        "2ms budget at measured scene selects {} ({} {:.3} ms, confidence {:.2})",
        selection.mode.name(),
        cost.source.name(),
        cost.ms,
        cost.confidence,
    );
}
