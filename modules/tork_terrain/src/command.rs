//! Command-pattern undo/redo for terrain editing.
//!
//! Every edit is a [`TerrainCommand`] holding sparse before/after
//! deltas (never a full heightfield copy), so history memory is
//! proportional to what the brush actually touched. A *stroke*
//! (mouse-down … mouse-up, many dabs) coalesces into one command:
//! the earliest `before` and latest `after` per sample win, and
//! samples that end where they started drop out.

use std::collections::HashMap;

use crate::brush::{paint, sculpt, Brush, HeightDelta, PaintDelta, SculptMode};
use crate::{Terrain, TerrainError};

#[derive(Clone, Debug, PartialEq)]
pub enum TerrainCommand {
    Sculpt(Vec<HeightDelta>),
    Paint(Vec<PaintDelta>),
    /// A coalesced stroke mixing sculpt and paint dabs.
    Stroke {
        heights: Vec<HeightDelta>,
        paints: Vec<PaintDelta>,
    },
}

impl TerrainCommand {
    pub fn is_empty(&self) -> bool {
        match self {
            TerrainCommand::Sculpt(d) => d.is_empty(),
            TerrainCommand::Paint(d) => d.is_empty(),
            TerrainCommand::Stroke { heights, paints } => heights.is_empty() && paints.is_empty(),
        }
    }

    /// Number of samples the command touches (history budgeting).
    pub fn touched(&self) -> usize {
        match self {
            TerrainCommand::Sculpt(d) => d.len(),
            TerrainCommand::Paint(d) => d.len(),
            TerrainCommand::Stroke { heights, paints } => heights.len() + paints.len(),
        }
    }

    fn apply(&self, terrain: &mut Terrain, forward: bool) {
        let (heights, paints): (&[HeightDelta], &[PaintDelta]) = match self {
            TerrainCommand::Sculpt(d) => (d, &[]),
            TerrainCommand::Paint(d) => (&[], d),
            TerrainCommand::Stroke { heights, paints } => (heights, paints),
        };
        for d in heights {
            if d.index < terrain.heightfield.heights().len() {
                terrain.heightfield.heights_mut()[d.index] =
                    if forward { d.after } else { d.before };
            }
        }
        for d in paints {
            terrain
                .paint
                .set_weights(d.x, d.z, if forward { &d.after } else { &d.before });
        }
    }
}

/// Accumulates dabs between `begin_stroke`/`end_stroke`.
#[derive(Default)]
struct StrokeBuilder {
    heights: HashMap<usize, HeightDelta>,
    paints: HashMap<(usize, usize), PaintDelta>,
}

impl StrokeBuilder {
    fn add_heights(&mut self, deltas: Vec<HeightDelta>) {
        for d in deltas {
            match self.heights.get_mut(&d.index) {
                Some(existing) => existing.after = d.after,
                None => {
                    self.heights.insert(d.index, d);
                }
            }
        }
    }
    fn add_paints(&mut self, deltas: Vec<PaintDelta>) {
        for d in deltas {
            match self.paints.get_mut(&(d.x, d.z)) {
                Some(existing) => existing.after = d.after,
                None => {
                    self.paints.insert((d.x, d.z), d);
                }
            }
        }
    }
    fn build(self) -> TerrainCommand {
        let mut heights: Vec<HeightDelta> = self
            .heights
            .into_values()
            .filter(|d| (d.after - d.before).abs() > f32::EPSILON)
            .collect();
        heights.sort_by_key(|d| d.index);
        let mut paints: Vec<PaintDelta> = self
            .paints
            .into_values()
            .filter(|d| {
                d.before
                    .iter()
                    .zip(&d.after)
                    .any(|(a, b)| (a - b).abs() > f32::EPSILON)
            })
            .collect();
        paints.sort_by_key(|d| (d.z, d.x));
        TerrainCommand::Stroke { heights, paints }
    }
}

/// Editor session: owns the terrain plus bounded undo/redo.
pub struct TerrainEditor {
    pub terrain: Terrain,
    undo_stack: Vec<TerrainCommand>,
    redo_stack: Vec<TerrainCommand>,
    stroke: Option<StrokeBuilder>,
    history_limit: usize,
}

impl TerrainEditor {
    pub fn new(terrain: Terrain) -> Self {
        Self::with_history_limit(terrain, 128)
    }

    pub fn with_history_limit(terrain: Terrain, history_limit: usize) -> Self {
        Self {
            terrain,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            stroke: None,
            history_limit: history_limit.max(1),
        }
    }

    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }
    pub fn in_stroke(&self) -> bool {
        self.stroke.is_some()
    }

    fn push_command(&mut self, cmd: TerrainCommand) {
        if cmd.is_empty() {
            return;
        }
        self.undo_stack.push(cmd);
        if self.undo_stack.len() > self.history_limit {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// One sculpt dab; outside a stroke it is its own undo step.
    pub fn sculpt(&mut self, brush: &Brush, mode: SculptMode) -> Result<usize, TerrainError> {
        let deltas = sculpt(&mut self.terrain, brush, mode)?;
        let n = deltas.len();
        match &mut self.stroke {
            Some(s) => s.add_heights(deltas),
            None => self.push_command(TerrainCommand::Sculpt(deltas)),
        }
        Ok(n)
    }

    /// One paint dab; outside a stroke it is its own undo step.
    pub fn paint(&mut self, brush: &Brush, layer: usize) -> Result<usize, TerrainError> {
        let deltas = paint(&mut self.terrain, brush, layer)?;
        let n = deltas.len();
        match &mut self.stroke {
            Some(s) => s.add_paints(deltas),
            None => self.push_command(TerrainCommand::Paint(deltas)),
        }
        Ok(n)
    }

    pub fn begin_stroke(&mut self) {
        if self.stroke.is_none() {
            self.stroke = Some(StrokeBuilder::default());
        }
    }

    /// Close the stroke as a single undoable command. Returns
    /// samples touched (0 for an empty/no-op stroke, which
    /// leaves history untouched).
    pub fn end_stroke(&mut self) -> usize {
        match self.stroke.take() {
            Some(builder) => {
                let cmd = builder.build();
                let n = cmd.touched();
                self.push_command(cmd);
                n
            }
            None => 0,
        }
    }

    /// Undo the last command. No-op (false) mid-stroke or with
    /// empty history — the editor must end the stroke first.
    pub fn undo(&mut self) -> bool {
        if self.stroke.is_some() {
            return false;
        }
        match self.undo_stack.pop() {
            Some(cmd) => {
                cmd.apply(&mut self.terrain, false);
                self.redo_stack.push(cmd);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        if self.stroke.is_some() {
            return false;
        }
        match self.redo_stack.pop() {
            Some(cmd) => {
                cmd.apply(&mut self.terrain, true);
                self.undo_stack.push(cmd);
                true
            }
            None => false,
        }
    }
}
