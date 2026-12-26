//! ECS snapshot producer for the editor inspector dock.
//!
//! Writes the JSON shape `editor/tork_editor_plugin` reads:
//! `{entity_count, captured_at, components:{name:count},
//!   entities:[{id, components:[name]}], archetypes:[...]}`.
//! Entity sample is capped so a huge world cannot stall the dock.

use crate::world::World;
use std::collections::HashMap;
use std::fmt::Write as _;

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

impl World {
    /// Snapshot JSON for the editor dock. `sample_cap` limits the
    /// entity sample; counts always cover the whole world.
    pub fn snapshot_json(&self, sample_cap: usize) -> String {
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut entities_json = String::new();
        let mut sampled = 0usize;
        let mut archetypes_json = String::new();
        for (ai, arch) in self.archetypes.iter().enumerate() {
            let names: Vec<String> = arch
                .signature
                .iter()
                .map(|&id| self.component_name(id))
                .collect();
            for n in &names {
                *counts.entry(n.clone()).or_default() += arch.entity_count();
            }
            if ai > 0 {
                archetypes_json.push(',');
            }
            let _ = write!(
                archetypes_json,
                "{{\"components\":[{}],\"entity_count\":{},\"chunks\":{}}}",
                names
                    .iter()
                    .map(|n| format!("\"{}\"", escape(n)))
                    .collect::<Vec<_>>()
                    .join(","),
                arch.entity_count(),
                arch.chunks.len()
            );
            for chunk in &arch.chunks {
                for e in &chunk.entities {
                    if sampled >= sample_cap {
                        break;
                    }
                    if sampled > 0 {
                        entities_json.push(',');
                    }
                    let _ = write!(
                        entities_json,
                        "{{\"id\":{},\"generation\":{},\"components\":[{}]}}",
                        e.id,
                        e.generation,
                        names
                            .iter()
                            .map(|n| format!("\"{}\"", escape(n)))
                            .collect::<Vec<_>>()
                            .join(",")
                    );
                    sampled += 1;
                }
            }
        }
        // Sparse components count too.
        for (&id, col) in &self.sparse {
            *counts.entry(self.component_name(id)).or_default() += col.dense.len();
        }
        let mut pairs: Vec<(String, usize)> = counts.into_iter().collect();
        pairs.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        let components_json = pairs
            .iter()
            .map(|(n, c)| format!("\"{}\":{}", escape(n), c))
            .collect::<Vec<_>>()
            .join(",");
        format!(
            "{{\"entity_count\":{},\"captured_at\":\"tick {}\",\"components\":{{{}}},\"entities\":[{}],\"archetypes\":[{}]}}",
            self.entity_count(),
            self.tick(),
            components_json,
            entities_json,
            archetypes_json
        )
    }

    /// Write snapshot to a path (game writes user://tork_ecs_snapshot.json).
    pub fn write_snapshot(
        &self,
        path: &std::path::Path,
        sample_cap: usize,
    ) -> std::io::Result<()> {
        std::fs::write(path, self.snapshot_json(sample_cap))
    }
}
