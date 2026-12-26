//! Inspector data models: plain snapshot rows the host fills from its
//! ECS / physics world each frame (or on demand), plus draw functions
//! that render them with the immediate-mode widgets. This crate does
//! not depend on `tork_ecs` or `tork_physics` — the host adapts its
//! types into these rows, which keeps the debug UI usable from any
//! world representation.

use crate::geometry::Vec2;
use crate::ui::Ui;

// ---- ECS inspector ----------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct FieldRow {
    pub name: String,
    /// Pre-formatted value text (host formats; UI just displays).
    pub value: String,
}

impl FieldRow {
    pub fn new(name: impl Into<String>, value: impl Into<String>) -> Self {
        FieldRow { name: name.into(), value: value.into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ComponentRow {
    pub name: String,
    pub fields: Vec<FieldRow>,
}

impl ComponentRow {
    pub fn new(name: impl Into<String>, fields: Vec<FieldRow>) -> Self {
        ComponentRow { name: name.into(), fields }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EntityRow {
    pub id: u64,
    pub name: String,
    pub components: Vec<ComponentRow>,
}

impl EntityRow {
    pub fn new(id: u64, name: impl Into<String>, components: Vec<ComponentRow>) -> Self {
        EntityRow { id, name: name.into(), components }
    }
    pub fn has_component(&self, name: &str) -> bool {
        self.components.iter().any(|c| c.name == name)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EcsSnapshot {
    pub entities: Vec<EntityRow>,
}

impl EcsSnapshot {
    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }
    pub fn component_count(&self) -> usize {
        self.entities.iter().map(|e| e.components.len()).sum()
    }
    pub fn find(&self, id: u64) -> Option<&EntityRow> {
        self.entities.iter().find(|e| e.id == id)
    }
    /// Case-insensitive substring filter over entity name, entity id,
    /// component names and field names. Empty query matches everything.
    pub fn filter<'a>(&'a self, query: &str) -> Vec<&'a EntityRow> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return self.entities.iter().collect();
        }
        self.entities
            .iter()
            .filter(|e| {
                e.name.to_lowercase().contains(&q)
                    || e.id.to_string().contains(&q)
                    || e.components.iter().any(|c| {
                        c.name.to_lowercase().contains(&q)
                            || c.fields.iter().any(|f| f.name.to_lowercase().contains(&q))
                    })
            })
            .collect()
    }
    /// Component name → number of entities carrying it, sorted by name.
    pub fn component_histogram(&self) -> Vec<(String, usize)> {
        let mut counts: Vec<(String, usize)> = Vec::new();
        for entity in &self.entities {
            for component in &entity.components {
                match counts.iter_mut().find(|(n, _)| n == &component.name) {
                    Some((_, count)) => *count += 1,
                    None => counts.push((component.name.clone(), 1)),
                }
            }
        }
        counts.sort_by(|a, b| a.0.cmp(&b.0));
        counts
    }
}

/// Draw the ECS inspector inside the current window. Clicking an entity
/// row selects it (`selected` updated, returns true on change).
/// Component/field rows are read-only display in this version.
pub fn draw_ecs_inspector(
    ui: &mut Ui,
    snapshot: &EcsSnapshot,
    query: &str,
    selected: &mut Option<u64>,
) -> bool {
    ui.text(&format!(
        "{} entities, {} components",
        snapshot.entity_count(),
        snapshot.component_count()
    ));
    ui.separator();
    let mut changed = false;
    for entity in snapshot.filter(query) {
        ui.push_id_int(entity.id);
        let is_selected = *selected == Some(entity.id);
        let label = format!("{}  #{}  ({} components)", entity.name, entity.id, entity.components.len());
        if ui.selectable(&label, is_selected) {
            *selected = Some(entity.id);
            changed = true;
        }
        if is_selected {
            ui.indent();
            for component in &entity.components {
                if ui.tree_node_open(&component.name, true) {
                    for field in &component.fields {
                        ui.text(&format!("{}: {}", field.name, field.value));
                    }
                    if component.fields.is_empty() {
                        ui.text_disabled("(no fields)");
                    }
                    ui.tree_pop();
                }
            }
            ui.unindent();
        }
        ui.pop_id();
    }
    changed
}

// ---- Physics collider list --------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ColliderKind {
    Box { half_extents: [f32; 3] },
    Sphere { radius: f32 },
    Capsule { radius: f32, half_height: f32 },
    Cylinder { radius: f32, half_height: f32 },
    Mesh { triangles: usize },
    HeightField { width: usize, depth: usize },
}

impl ColliderKind {
    pub fn name(&self) -> &'static str {
        match self {
            ColliderKind::Box { .. } => "Box",
            ColliderKind::Sphere { .. } => "Sphere",
            ColliderKind::Capsule { .. } => "Capsule",
            ColliderKind::Cylinder { .. } => "Cylinder",
            ColliderKind::Mesh { .. } => "Mesh",
            ColliderKind::HeightField { .. } => "HeightField",
        }
    }
    pub fn describe(&self) -> String {
        match self {
            ColliderKind::Box { half_extents } => {
                format!("Box half=({:.2},{:.2},{:.2})", half_extents[0], half_extents[1], half_extents[2])
            }
            ColliderKind::Sphere { radius } => format!("Sphere r={radius:.2}"),
            ColliderKind::Capsule { radius, half_height } => {
                format!("Capsule r={radius:.2} half_h={half_height:.2}")
            }
            ColliderKind::Cylinder { radius, half_height } => {
                format!("Cylinder r={radius:.2} half_h={half_height:.2}")
            }
            ColliderKind::Mesh { triangles } => format!("Mesh {triangles} tris"),
            ColliderKind::HeightField { width, depth } => format!("HeightField {width}x{depth}"),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ColliderRow {
    pub id: u64,
    /// Owning entity, if any.
    pub entity: Option<u64>,
    pub name: String,
    pub kind: ColliderKind,
    pub center: [f32; 3],
    pub is_sensor: bool,
    pub is_static: bool,
    /// Collision layer bitmask this collider belongs to.
    pub layer: u32,
    /// Collision layer bitmask this collider interacts with.
    pub mask: u32,
}

impl ColliderRow {
    /// Would this collider interact with something on `other_layer`
    /// whose mask is `other_mask`? (Both directions must agree.)
    pub fn interacts_with(&self, other_layer: u32, other_mask: u32) -> bool {
        self.mask & other_layer != 0 && other_mask & self.layer != 0
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhysicsSnapshot {
    pub colliders: Vec<ColliderRow>,
    pub gravity: [f32; 3],
    pub step_ms: f32,
    pub contact_count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ColliderFilter {
    pub show_sensors: bool,
    pub show_static: bool,
    pub show_dynamic: bool,
}

impl Default for ColliderFilter {
    fn default() -> Self {
        ColliderFilter { show_sensors: true, show_static: true, show_dynamic: true }
    }
}

impl ColliderFilter {
    pub fn accepts(&self, row: &ColliderRow) -> bool {
        if row.is_sensor && !self.show_sensors {
            return false;
        }
        if row.is_static && !self.show_static {
            return false;
        }
        if !row.is_static && !self.show_dynamic {
            return false;
        }
        true
    }
}

impl PhysicsSnapshot {
    pub fn sensor_count(&self) -> usize {
        self.colliders.iter().filter(|c| c.is_sensor).count()
    }
    pub fn static_count(&self) -> usize {
        self.colliders.iter().filter(|c| c.is_static).count()
    }
    pub fn dynamic_count(&self) -> usize {
        self.colliders.len() - self.static_count()
    }
    pub fn visible<'a>(&'a self, filter: &ColliderFilter) -> Vec<&'a ColliderRow> {
        self.colliders.iter().filter(|c| filter.accepts(c)).collect()
    }
    /// Kind name → count, sorted by name.
    pub fn kind_histogram(&self) -> Vec<(&'static str, usize)> {
        let mut counts: Vec<(&'static str, usize)> = Vec::new();
        for collider in &self.colliders {
            let name = collider.kind.name();
            match counts.iter_mut().find(|(n, _)| *n == name) {
                Some((_, count)) => *count += 1,
                None => counts.push((name, 1)),
            }
        }
        counts.sort_by(|a, b| a.0.cmp(b.0));
        counts
    }
}

/// Draw the physics collider list inside the current window, with
/// sensor/static/dynamic filter checkboxes bound to `filter`.
/// Returns the number of visible colliders.
pub fn draw_physics_colliders(ui: &mut Ui, snapshot: &PhysicsSnapshot, filter: &mut ColliderFilter) -> usize {
    ui.text(&format!(
        "{} colliders ({} static, {} dynamic, {} sensors), {} contacts, step {:.2} ms",
        snapshot.colliders.len(),
        snapshot.static_count(),
        snapshot.dynamic_count(),
        snapshot.sensor_count(),
        snapshot.contact_count,
        snapshot.step_ms
    ));
    ui.text_disabled(&format!(
        "gravity ({:.2}, {:.2}, {:.2})",
        snapshot.gravity[0], snapshot.gravity[1], snapshot.gravity[2]
    ));
    ui.checkbox("Sensors", &mut filter.show_sensors);
    ui.same_line();
    ui.checkbox("Static", &mut filter.show_static);
    ui.same_line();
    ui.checkbox("Dynamic", &mut filter.show_dynamic);
    ui.separator();
    let visible = snapshot.visible(filter);
    for row in &visible {
        ui.push_id_int(row.id);
        let flags = match (row.is_static, row.is_sensor) {
            (true, true) => "static sensor",
            (true, false) => "static",
            (false, true) => "dynamic sensor",
            (false, false) => "dynamic",
        };
        if ui.tree_node(&format!("{}  #{}  [{}]", row.name, row.id, flags)) {
            ui.text(&row.kind.describe());
            ui.text(&format!(
                "center ({:.2}, {:.2}, {:.2})",
                row.center[0], row.center[1], row.center[2]
            ));
            ui.text(&format!("layer {:#010x}  mask {:#010x}", row.layer, row.mask));
            if let Some(entity) = row.entity {
                ui.text(&format!("entity #{entity}"));
            }
            ui.tree_pop();
        }
        ui.pop_id();
    }
    visible.len()
}

/// Default inspector window placement helper for hosts.
pub fn default_inspector_pos() -> Vec2 {
    Vec2::new(16.0, 16.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_ecs() -> EcsSnapshot {
        EcsSnapshot {
            entities: vec![
                EntityRow::new(
                    1,
                    "Player",
                    vec![
                        ComponentRow::new("Transform", vec![FieldRow::new("pos", "(0, 1, 0)")]),
                        ComponentRow::new("Health", vec![FieldRow::new("hp", "100")]),
                    ],
                ),
                EntityRow::new(2, "Crate", vec![ComponentRow::new("Transform", vec![])]),
            ],
        }
    }

    #[test]
    fn ecs_filter_and_histogram() {
        let snap = sample_ecs();
        assert_eq!(snap.entity_count(), 2);
        assert_eq!(snap.component_count(), 3);
        assert_eq!(snap.filter("").len(), 2);
        assert_eq!(snap.filter("health").len(), 1);
        assert_eq!(snap.filter("PLAYER").len(), 1);
        assert_eq!(snap.filter("hp").len(), 1, "field name matches");
        assert_eq!(snap.filter("nope").len(), 0);
        assert_eq!(
            snap.component_histogram(),
            vec![("Health".to_string(), 1), ("Transform".to_string(), 2)]
        );
        assert!(snap.find(1).unwrap().has_component("Health"));
    }

    fn sample_physics() -> PhysicsSnapshot {
        PhysicsSnapshot {
            colliders: vec![
                ColliderRow {
                    id: 10,
                    entity: Some(1),
                    name: "player_capsule".into(),
                    kind: ColliderKind::Capsule { radius: 0.4, half_height: 0.9 },
                    center: [0.0, 1.0, 0.0],
                    is_sensor: false,
                    is_static: false,
                    layer: 0b0010,
                    mask: 0b0001,
                },
                ColliderRow {
                    id: 11,
                    entity: None,
                    name: "ground".into(),
                    kind: ColliderKind::Box { half_extents: [50.0, 0.5, 50.0] },
                    center: [0.0, -0.5, 0.0],
                    is_sensor: false,
                    is_static: true,
                    layer: 0b0001,
                    mask: 0xffff_ffff,
                },
                ColliderRow {
                    id: 12,
                    entity: Some(3),
                    name: "trigger_zone".into(),
                    kind: ColliderKind::Sphere { radius: 3.0 },
                    center: [5.0, 1.0, 0.0],
                    is_sensor: true,
                    is_static: true,
                    layer: 0b0100,
                    mask: 0b0010,
                },
            ],
            gravity: [0.0, -9.81, 0.0],
            step_ms: 0.42,
            contact_count: 7,
        }
    }

    #[test]
    fn physics_counts_filter_and_layers() {
        let snap = sample_physics();
        assert_eq!(snap.sensor_count(), 1);
        assert_eq!(snap.static_count(), 2);
        assert_eq!(snap.dynamic_count(), 1);
        let no_sensors = ColliderFilter { show_sensors: false, ..Default::default() };
        assert_eq!(snap.visible(&no_sensors).len(), 2);
        let dynamic_only = ColliderFilter { show_sensors: false, show_static: false, show_dynamic: true };
        assert_eq!(snap.visible(&dynamic_only).len(), 1);
        // Player (layer 2, mask 1) interacts with ground (layer 1, mask all).
        assert!(snap.colliders[0].interacts_with(snap.colliders[1].layer, snap.colliders[1].mask));
        // Player does not interact with trigger layer 4 (mask excludes it).
        assert!(!snap.colliders[0].interacts_with(snap.colliders[2].layer, snap.colliders[2].mask));
        assert_eq!(snap.kind_histogram().len(), 3);
    }
}
