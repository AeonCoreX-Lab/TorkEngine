//! Per-part layered health: a wall is not one health bar.
//!
//! Each part is a stack of material layers, outermost first —
//! typically a soft cosmetic skin (plaster) over a structural
//! layer (brick/concrete/steel). Damage eats the outer layer
//! first; only the overkill, scaled by the damage kind's
//! penetration, carries into the layer beneath. Stripping the
//! plaster therefore opens sight-lines and looks destroyed long
//! before the part stops carrying load: a part stays load-bearing
//! while its innermost (structural) layer has health left.
//!
//! Core parts are the "apple core": the indestructible spine of a
//! building (stairwell / lift shaft / frame columns). Damage to a
//! core part is absorbed with a [`PartEvent::CoreImmune`] event
//! and never reduces health, so a fully stripped building still
//! leaves its core standing as cover and a vertical route.
//!
//! Fracture seams: when a part's total health fraction crosses a
//! threshold downward, a [`PartEvent::SeamWarning`] fires once per
//! threshold — the hook for crack decals, creak audio and AI
//! "this wall is about to go" reactions.

use crate::vec3::Vec3;

/// Building material. Resistance divides incoming damage; density
/// feeds debris mass and rubble volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Material {
    Plaster,
    Wood,
    Brick,
    Concrete,
    Steel,
}

impl Material {
    /// Incoming damage is divided by this. Plaster (< 1) takes
    /// amplified damage; steel shrugs most of it off.
    pub fn resistance(self) -> f32 {
        match self {
            Material::Plaster => 0.5,
            Material::Wood => 1.0,
            Material::Brick => 1.6,
            Material::Concrete => 2.6,
            Material::Steel => 4.5,
        }
    }

    /// kg per cubic metre, rough real-world values.
    pub fn density(self) -> f32 {
        match self {
            Material::Plaster => 900.0,
            Material::Wood => 600.0,
            Material::Brick => 1_800.0,
            Material::Concrete => 2_400.0,
            Material::Steel => 7_800.0,
        }
    }
}

/// What is hitting the part. Penetration is the fraction of
/// overkill damage that carries through a destroyed layer into
/// the next one: bullets punch a hole and stop, explosives and
/// vehicle impacts drive through everything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DamageKind {
    Bullet,
    Explosive,
    Impact,
    Melee,
}

impl DamageKind {
    pub fn penetration(self) -> f32 {
        match self {
            DamageKind::Bullet => 0.35,
            DamageKind::Explosive => 1.0,
            DamageKind::Impact => 0.85,
            DamageKind::Melee => 0.15,
        }
    }
}

/// One material layer of a part, outermost first in the stack.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    pub material: Material,
    pub max_health: f32,
    pub health: f32,
}

impl Layer {
    pub fn new(material: Material, max_health: f32) -> Self {
        let max_health = max_health.max(0.0);
        Self {
            material,
            max_health,
            health: max_health,
        }
    }

    pub fn intact(&self) -> bool {
        self.health > 0.0
    }

    pub fn fraction(&self) -> f32 {
        if self.max_health <= 0.0 {
            0.0
        } else {
            (self.health / self.max_health).clamp(0.0, 1.0)
        }
    }
}

/// Severity of a fracture-seam warning.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeamSeverity {
    /// Crossed 66% health: hairline cracks appear.
    Hairline,
    /// Crossed 33% health: deep seams, audible creaking.
    Critical,
}

/// Events emitted by damaging one part, in emission order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PartEvent {
    /// A layer's health reached zero (index 0 = outermost).
    LayerStripped {
        part: u32,
        layer: usize,
        material: Material,
    },
    /// Health fraction crossed a seam threshold downward.
    SeamWarning {
        part: u32,
        severity: SeamSeverity,
        fraction: f32,
    },
    /// Every layer is gone; the part no longer exists as cover
    /// or support (collapse/rubble handling is the building's).
    PartDestroyed { part: u32 },
    /// Damage hit an indestructible core part and was absorbed.
    CoreImmune { part: u32 },
}

/// Result of one `apply_damage` call.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DamageOutcome {
    /// Health actually removed, summed over layers.
    pub applied: f32,
    pub events: Vec<PartEvent>,
}

/// One destructible piece of a building: a wall panel, floor
/// slab, column, roof section, …
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub id: u32,
    /// Centre of the part, metres, Y-up.
    pub position: Vec3,
    /// Full extents (width, height, depth), metres.
    pub size: Vec3,
    /// Outermost layer first; the last layer is structural.
    pub layers: Vec<Layer>,
    /// Indestructible apple-core node: immune to damage and
    /// collapse, always load-bearing.
    pub core: bool,
    /// Ids of parts this part rests on. Empty + `grounded` means
    /// it sits on the terrain/foundation.
    pub supports: Vec<u32>,
    pub grounded: bool,
    /// Set by the building when the part lost support and fell.
    pub collapsed: bool,
}

impl Part {
    pub fn new(id: u32, position: Vec3, size: Vec3, layers: Vec<Layer>) -> Self {
        Self {
            id,
            position,
            size,
            layers,
            core: false,
            supports: Vec::new(),
            grounded: false,
            collapsed: false,
        }
    }

    /// Convenience: a plaster-skinned structural wall panel.
    pub fn wall(id: u32, position: Vec3, size: Vec3, structural: Material) -> Self {
        Self::new(
            id,
            position,
            size,
            vec![
                Layer::new(Material::Plaster, 40.0),
                Layer::new(structural, 300.0),
            ],
        )
    }

    /// An indestructible core node (stairwell shaft, frame
    /// column). Layers are decorative bookkeeping only.
    pub fn core_node(id: u32, position: Vec3, size: Vec3) -> Self {
        let mut p = Self::new(
            id,
            position,
            size,
            vec![Layer::new(Material::Concrete, 1_000.0)],
        );
        p.core = true;
        p.grounded = true;
        p
    }

    pub fn with_supports(mut self, supports: &[u32]) -> Self {
        self.supports = supports.to_vec();
        self
    }

    pub fn grounded(mut self) -> Self {
        self.grounded = true;
        self
    }

    pub fn volume(&self) -> f32 {
        (self.size.x * self.size.y * self.size.z).abs()
    }

    pub fn total_health(&self) -> f32 {
        self.layers.iter().map(|l| l.health).sum()
    }

    pub fn max_health(&self) -> f32 {
        self.layers.iter().map(|l| l.max_health).sum()
    }

    /// 1.0 = pristine, 0.0 = destroyed. Core parts always read
    /// 1.0 — they cannot be damaged.
    pub fn health_fraction(&self) -> f32 {
        if self.core {
            return 1.0;
        }
        let max = self.max_health();
        if max <= 0.0 {
            0.0
        } else {
            (self.total_health() / max).clamp(0.0, 1.0)
        }
    }

    pub fn is_destroyed(&self) -> bool {
        !self.core && (self.collapsed || self.layers.iter().all(|l| !l.intact()))
    }

    /// True while the part can still carry parts resting on it:
    /// core always; otherwise the structural (innermost) layer
    /// must have health and the part must not have collapsed.
    /// A plaster-stripped wall still bears load.
    pub fn is_load_bearing(&self) -> bool {
        if self.core {
            return true;
        }
        if self.collapsed {
            return false;
        }
        self.layers.last().map(|l| l.intact()).unwrap_or(false)
    }

    /// Apply `amount` raw damage of `kind`. Deterministic: same
    /// part + same hit = same outcome and event order.
    pub fn apply_damage(&mut self, amount: f32, kind: DamageKind) -> DamageOutcome {
        let mut out = DamageOutcome::default();
        if amount <= 0.0 || self.is_destroyed() {
            return out;
        }
        if self.core {
            out.events.push(PartEvent::CoreImmune { part: self.id });
            return out;
        }

        let before = self.health_fraction();
        let mut remaining = amount;
        for (index, layer) in self.layers.iter_mut().enumerate() {
            if remaining <= 0.0 {
                break;
            }
            if !layer.intact() {
                continue;
            }
            let effective = remaining / layer.material.resistance();
            let removed = effective.min(layer.health);
            layer.health -= removed;
            out.applied += removed;
            // Overkill, converted back to raw damage and scaled
            // by penetration, is what reaches the next layer.
            let overkill_raw = (effective - removed) * layer.material.resistance();
            remaining = overkill_raw * kind.penetration();
            if !layer.intact() {
                out.events.push(PartEvent::LayerStripped {
                    part: self.id,
                    layer: index,
                    material: layer.material,
                });
            }
        }

        let after = self.health_fraction();
        for (threshold, severity) in [
            (0.66, SeamSeverity::Hairline),
            (0.33, SeamSeverity::Critical),
        ] {
            if before > threshold && after <= threshold && after > 0.0 {
                out.events.push(PartEvent::SeamWarning {
                    part: self.id,
                    severity,
                    fraction: after,
                });
            }
        }
        if self.is_destroyed() {
            out.events.push(PartEvent::PartDestroyed { part: self.id });
        }
        out
    }
}
