//! A* over the built tiles: 8-directional, no corner cutting,
//! octile heuristic scaled by the minimum area cost (admissible),
//! deterministic `(f, h, cell index)` tie-breaking. Plus grid-DDA
//! line-of-sight and greedy string-pulling smoothing.

use crate::mesh::{NavMesh, Path, PathOptions, PathStatus};
use crate::vec2::Vec2;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

const SQRT2: f32 = std::f32::consts::SQRT_2;
// Fixed neighbour order — part of the determinism guarantee.
const DIRS: [(i64, i64); 8] = [
    (1, 0),
    (-1, 0),
    (0, 1),
    (0, -1),
    (1, 1),
    (1, -1),
    (-1, 1),
    (-1, -1),
];

#[derive(PartialEq)]
struct OpenEntry {
    f: f32,
    h: f32,
    index: usize,
}

impl Eq for OpenEntry {}
impl PartialOrd for OpenEntry {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for OpenEntry {
    // BinaryHeap is a max-heap; invert so the smallest (f, h, index)
    // pops first.
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .f
            .total_cmp(&self.f)
            .then_with(|| other.h.total_cmp(&self.h))
            .then_with(|| other.index.cmp(&self.index))
    }
}

fn heuristic(mesh: &NavMesh, x: usize, y: usize, goal: (usize, usize)) -> f32 {
    let dx = (x as f32 - goal.0 as f32).abs();
    let dy = (y as f32 - goal.1 as f32).abs();
    let (min, max) = if dx < dy { (dx, dy) } else { (dy, dx) };
    // Octile distance scaled by the cheapest area cost anywhere,
    // which keeps it admissible even through cheap cells.
    ((max - min) + SQRT2 * min) * mesh.cell_size() * mesh.min_area_cost()
}

pub(crate) fn find_path(
    mesh: &NavMesh,
    start: (usize, usize),
    goal: (usize, usize),
    options: PathOptions,
) -> Option<Path> {
    let (w, h) = (mesh.width(), mesh.height());
    let index = |x: usize, y: usize| y * w + x;
    let mut g_score = vec![f32::INFINITY; w * h];
    let mut came_from = vec![usize::MAX; w * h];
    let mut closed = vec![false; w * h];
    let mut open = BinaryHeap::new();

    let start_i = index(start.0, start.1);
    let goal_i = index(goal.0, goal.1);
    g_score[start_i] = 0.0;
    let h0 = heuristic(mesh, start.0, start.1, goal);
    open.push(OpenEntry {
        f: h0,
        h: h0,
        index: start_i,
    });

    // Closest-to-goal cell reached, for partial paths. Compared by
    // (heuristic, index) for determinism.
    let mut best_partial = start_i;
    let mut best_partial_h = h0;
    let mut reached_goal = start_i == goal_i;

    while let Some(entry) = open.pop() {
        let cur = entry.index;
        if closed[cur] {
            continue;
        }
        closed[cur] = true;
        if cur == goal_i {
            reached_goal = true;
            break;
        }
        let (cx, cy) = (cur % w, cur / w);
        for (dx, dy) in DIRS {
            let nx = cx as i64 + dx;
            let ny = cy as i64 + dy;
            if nx < 0 || ny < 0 || nx >= w as i64 || ny >= h as i64 {
                continue;
            }
            let (nx, ny) = (nx as usize, ny as usize);
            if !mesh.is_walkable_cell(nx, ny) {
                continue;
            }
            let diagonal = dx != 0 && dy != 0;
            if diagonal
                && (!mesh.is_walkable_cell((cx as i64 + dx) as usize, cy)
                    || !mesh.is_walkable_cell(cx, (cy as i64 + dy) as usize))
            {
                continue; // no corner cutting
            }
            let step = if diagonal { SQRT2 } else { 1.0 } * mesh.cell_size();
            let tentative = g_score[cur] + step * mesh.area_cost(nx, ny);
            let ni = index(nx, ny);
            if tentative < g_score[ni] {
                g_score[ni] = tentative;
                came_from[ni] = cur;
                let hh = heuristic(mesh, nx, ny, goal);
                if hh < best_partial_h || (hh == best_partial_h && ni < best_partial) {
                    best_partial_h = hh;
                    best_partial = ni;
                }
                open.push(OpenEntry {
                    f: tentative + hh,
                    h: hh,
                    index: ni,
                });
            }
        }
    }

    let (end_i, status) = if reached_goal {
        (goal_i, PathStatus::Complete)
    } else if options.allow_partial {
        (best_partial, PathStatus::Partial)
    } else {
        return None;
    };

    // Reconstruct start..=end.
    let mut cells = Vec::new();
    let mut cur = end_i;
    loop {
        cells.push((cur % w, cur / w));
        if cur == start_i {
            break;
        }
        cur = came_from[cur];
        if cur == usize::MAX {
            return None; // unreachable in practice; never fabricate
        }
    }
    cells.reverse();

    let waypoints = if options.smooth {
        smooth(mesh, &cells)
    } else {
        cells.iter().map(|&(x, y)| mesh.cell_center(x, y)).collect()
    };

    Some(Path {
        status,
        waypoints,
        cost: g_score[end_i],
        cells,
        mesh_version: mesh.version(),
    })
}

/// Greedy string pulling: from the current cell, jump to the
/// farthest later cell with clear line-of-sight.
fn smooth(mesh: &NavMesh, cells: &[(usize, usize)]) -> Vec<Vec2> {
    if cells.len() <= 2 {
        return cells.iter().map(|&(x, y)| mesh.cell_center(x, y)).collect();
    }
    let mut out = Vec::new();
    let mut anchor = 0;
    out.push(mesh.cell_center(cells[0].0, cells[0].1));
    while anchor < cells.len() - 1 {
        let mut farthest = anchor + 1;
        for probe in (anchor + 2)..cells.len() {
            if line_clear_cells(mesh, cells[anchor], cells[probe]) {
                farthest = probe;
            } else {
                break;
            }
        }
        out.push(mesh.cell_center(cells[farthest].0, cells[farthest].1));
        anchor = farthest;
    }
    out
}

/// Grid DDA (Amanatides & Woo) between cell centres. Blocked cells
/// on the way fail the test; an exact corner crossing additionally
/// requires both orthogonal side cells to be walkable.
pub(crate) fn line_clear_cells(
    mesh: &NavMesh,
    a: (usize, usize),
    b: (usize, usize),
) -> bool {
    if !mesh.is_walkable_cell(a.0, a.1) || !mesh.is_walkable_cell(b.0, b.1) {
        return false;
    }
    let (mut x, mut y) = (a.0 as i64, a.1 as i64);
    let (bx, by) = (b.0 as i64, b.1 as i64);
    let dx = bx - x;
    let dy = by - y;
    let step_x = dx.signum();
    let step_y = dy.signum();
    // Parametric distance between cell-boundary crossings, in units
    // where the whole segment is 1. Centres are half a cell from the
    // first boundary.
    let t_delta_x = if dx != 0 {
        1.0 / dx.abs() as f64
    } else {
        f64::INFINITY
    };
    let t_delta_y = if dy != 0 {
        1.0 / dy.abs() as f64
    } else {
        f64::INFINITY
    };
    let mut t_max_x = t_delta_x * 0.5;
    let mut t_max_y = t_delta_y * 0.5;

    while x != bx || y != by {
        if (t_max_x - t_max_y).abs() < 1e-12 {
            // Exact corner crossing.
            if !mesh.is_walkable_cell((x + step_x) as usize, y as usize)
                || !mesh.is_walkable_cell(x as usize, (y + step_y) as usize)
            {
                return false;
            }
            x += step_x;
            y += step_y;
            t_max_x += t_delta_x;
            t_max_y += t_delta_y;
        } else if t_max_x < t_max_y {
            x += step_x;
            t_max_x += t_delta_x;
        } else {
            y += step_y;
            t_max_y += t_delta_y;
        }
        if x < 0 || y < 0 || !mesh.is_walkable_cell(x as usize, y as usize) {
            return false;
        }
    }
    true
}
