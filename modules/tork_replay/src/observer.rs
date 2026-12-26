//! Observer tools: free camera and x-ray outline selection.
//!
//! Broadcast/observer mode needs two things this module provides as
//! pure logic (rendering lives in the engine):
//!
//! - [`FreeCamera`]: a fly camera with yaw/pitch look, local-axis
//!   movement, speed scaling, and smoothed follow of a target player.
//! - X-ray outline selection: which players get a through-wall
//!   outline, in which colour, so an observer can read the round at
//!   a glance (enemies one colour, teammates another).
//!
//! Note the deliberate contrast with `tork_compnet`'s anti-wallhack
//! culling: observers are *trusted* and receive everyone; players
//! are not and receive only the visible. X-ray outlines must only
//! ever be enabled on observer clients — that policy is the game's,
//! this module just computes the selection.
//!
//! Coordinate convention: right-handed, Y up, yaw 0 faces -Z,
//! positive yaw turns left (counter-clockwise from above), positive
//! pitch looks up. Angles in degrees at this API boundary.

/// Observer free-fly camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FreeCamera {
    pub position: [f32; 3],
    pub yaw_deg: f32,
    pub pitch_deg: f32,
    /// Base fly speed, metres per second.
    pub speed: f32,
}

impl Default for FreeCamera {
    fn default() -> Self {
        FreeCamera {
            position: [0.0, 2.0, 0.0],
            yaw_deg: 0.0,
            pitch_deg: 0.0,
            speed: 10.0,
        }
    }
}

impl FreeCamera {
    pub fn new(position: [f32; 3], yaw_deg: f32, pitch_deg: f32) -> Self {
        let mut cam = FreeCamera {
            position,
            yaw_deg,
            pitch_deg,
            ..FreeCamera::default()
        };
        cam.clamp_pitch();
        cam
    }

    fn clamp_pitch(&mut self) {
        self.pitch_deg = self.pitch_deg.clamp(-89.0, 89.0);
    }

    /// Apply mouse-look deltas in degrees. Yaw wraps to (-180, 180].
    pub fn look(&mut self, delta_yaw_deg: f32, delta_pitch_deg: f32) {
        self.yaw_deg += delta_yaw_deg;
        while self.yaw_deg > 180.0 {
            self.yaw_deg -= 360.0;
        }
        while self.yaw_deg <= -180.0 {
            self.yaw_deg += 360.0;
        }
        self.pitch_deg += delta_pitch_deg;
        self.clamp_pitch();
    }

    /// Unit forward vector the camera faces.
    pub fn forward(&self) -> [f32; 3] {
        let yaw = self.yaw_deg.to_radians();
        let pitch = self.pitch_deg.to_radians();
        [
            -yaw.sin() * pitch.cos(),
            pitch.sin(),
            -yaw.cos() * pitch.cos(),
        ]
    }

    /// Unit right vector (level, ignores pitch — standard fly-cam).
    pub fn right(&self) -> [f32; 3] {
        let yaw = self.yaw_deg.to_radians();
        [yaw.cos(), 0.0, -yaw.sin()]
    }

    /// Move in camera-local axes. Each axis is -1..=1 (clamped);
    /// `up` is world-up. `speed_scale` supports boost (e.g. 3.0 while
    /// holding shift) and slow precision movement (0.2).
    pub fn move_local(
        &mut self,
        forward: f32,
        right: f32,
        up: f32,
        speed_scale: f32,
        dt_seconds: f32,
    ) {
        let f = self.forward();
        let r = self.right();
        let step = self.speed * speed_scale.max(0.0) * dt_seconds.max(0.0);
        let (forward, right, up) = (
            forward.clamp(-1.0, 1.0),
            right.clamp(-1.0, 1.0),
            up.clamp(-1.0, 1.0),
        );
        for i in 0..3 {
            self.position[i] += (f[i] * forward + r[i] * right) * step;
        }
        self.position[1] += up * step;
    }

    /// Smoothly follow a target position (e.g. spectated player),
    /// keeping `offset` from it. `smoothing` is the fraction of the
    /// remaining distance closed per second, frame-rate independent
    /// via exponential decay; 1.0 snaps instantly... values above 1
    /// are clamped. Returns the new position.
    pub fn follow(&mut self, target: [f32; 3], offset: [f32; 3], smoothing: f32, dt_seconds: f32) -> [f32; 3] {
        let desired = [
            target[0] + offset[0],
            target[1] + offset[1],
            target[2] + offset[2],
        ];
        let t = 1.0 - (1.0 - smoothing.clamp(0.0, 1.0)).powf(dt_seconds.max(0.0));
        for i in 0..3 {
            self.position[i] += (desired[i] - self.position[i]) * t;
        }
        self.position
    }

    /// Point the camera at a world position.
    pub fn look_at(&mut self, target: [f32; 3]) {
        let d = [
            target[0] - self.position[0],
            target[1] - self.position[1],
            target[2] - self.position[2],
        ];
        let horizontal = (d[0] * d[0] + d[2] * d[2]).sqrt();
        if horizontal < 1e-6 && d[1].abs() < 1e-6 {
            return; // target is the camera itself; keep orientation
        }
        self.yaw_deg = (-d[0]).atan2(-d[2]).to_degrees();
        self.pitch_deg = d[1].atan2(horizontal).to_degrees();
        self.clamp_pitch();
    }
}

/// Which players receive x-ray outlines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XrayMode {
    Off,
    /// Everyone (full broadcast x-ray).
    All,
    /// Only the opposing team of the observed player.
    EnemiesOnly,
    /// Only the observed player's team.
    TeammatesOnly,
}

/// Outline colour by relationship to the observed player. The actual
/// RGB values are a presentation choice; the *category* is the logic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OutlineColor {
    Enemy,
    Teammate,
    /// The observed player themself (usually highlighted distinctly).
    SelfPlayer,
}

/// A player considered for outline selection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OutlineCandidate {
    pub player: u64,
    pub team: u32,
    pub position: [f32; 3],
    pub alive: bool,
}

/// A selected outline to render.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outline {
    pub player: u64,
    pub color: OutlineColor,
    /// Distance from the camera, for fading/sorting.
    pub distance: f32,
}

/// Select x-ray outlines for an observer watching `observed_player`
/// (on `observed_team`) from `camera_position`.
///
/// Dead players are never outlined. Players beyond `max_range` are
/// skipped (outline clutter control on large maps). Results are
/// sorted nearest-first so the renderer can cap or fade by distance.
pub fn select_xray_outlines(
    camera_position: [f32; 3],
    observed_player: u64,
    observed_team: u32,
    candidates: &[OutlineCandidate],
    mode: XrayMode,
    max_range: f32,
) -> Vec<Outline> {
    if mode == XrayMode::Off {
        return Vec::new();
    }
    let mut outlines: Vec<Outline> = candidates
        .iter()
        .filter(|c| c.alive)
        .filter_map(|c| {
            let color = if c.player == observed_player {
                OutlineColor::SelfPlayer
            } else if c.team == observed_team {
                OutlineColor::Teammate
            } else {
                OutlineColor::Enemy
            };
            let included = match mode {
                XrayMode::Off => false,
                XrayMode::All => true,
                XrayMode::EnemiesOnly => color == OutlineColor::Enemy,
                XrayMode::TeammatesOnly => color != OutlineColor::Enemy,
            };
            if !included {
                return None;
            }
            let d = [
                c.position[0] - camera_position[0],
                c.position[1] - camera_position[1],
                c.position[2] - camera_position[2],
            ];
            let distance = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if distance > max_range {
                return None;
            }
            Some(Outline {
                player: c.player,
                color,
                distance,
            })
        })
        .collect();
    outlines.sort_by(|a, b| a.distance.partial_cmp(&b.distance).unwrap_or(std::cmp::Ordering::Equal));
    outlines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_look_wraps_yaw_and_clamps_pitch() {
        let mut cam = FreeCamera::default();
        cam.look(270.0, 0.0);
        assert_eq!(cam.yaw_deg, -90.0);
        cam.look(0.0, 200.0);
        assert_eq!(cam.pitch_deg, 89.0);
        cam.look(0.0, -400.0);
        assert_eq!(cam.pitch_deg, -89.0);
    }

    #[test]
    fn camera_forward_and_movement_axes() {
        // Yaw 0 faces -Z.
        let mut cam = FreeCamera::new([0.0, 2.0, 0.0], 0.0, 0.0);
        assert_eq!(cam.forward(), [0.0, 0.0, -1.0]);
        assert_eq!(cam.right(), [1.0, 0.0, 0.0]);
        cam.move_local(1.0, 0.0, 0.0, 1.0, 1.0); // 10 m/s for 1 s
        assert_eq!(cam.position, [0.0, 2.0, -10.0]);
        cam.move_local(0.0, 1.0, 1.0, 0.5, 1.0); // strafe+rise at half speed
        assert_eq!(cam.position, [5.0, 7.0, -10.0]);
        // Yaw 90 (turned left) faces -X.
        let cam2 = FreeCamera::new([0.0, 0.0, 0.0], 90.0, 0.0);
        let f = cam2.forward();
        assert!((f[0] + 1.0).abs() < 1e-6 && f[2].abs() < 1e-6);
        // Pitch up: forward gains +Y.
        let cam3 = FreeCamera::new([0.0, 0.0, 0.0], 0.0, 45.0);
        assert!(cam3.forward()[1] > 0.7);
    }

    #[test]
    fn camera_follow_converges_and_look_at() {
        let mut cam = FreeCamera::new([0.0, 0.0, 0.0], 0.0, 0.0);
        // Instant follow.
        cam.follow([10.0, 0.0, 0.0], [0.0, 2.0, 5.0], 1.0, 0.016);
        assert_eq!(cam.position, [10.0, 2.0, 5.0]);
        // Smoothed follow approaches but does not overshoot.
        let mut cam2 = FreeCamera::new([0.0, 0.0, 0.0], 0.0, 0.0);
        let mut prev_x = 0.0;
        for _ in 0..600 {
            cam2.follow([10.0, 0.0, 0.0], [0.0, 0.0, 0.0], 0.9, 1.0 / 60.0);
            assert!(cam2.position[0] >= prev_x && cam2.position[0] <= 10.0);
            prev_x = cam2.position[0];
        }
        assert!((cam2.position[0] - 10.0).abs() < 0.01);
        // Look at a point to the -Z: yaw 0, level pitch.
        let mut cam3 = FreeCamera::new([0.0, 2.0, 0.0], 90.0, 30.0);
        cam3.look_at([0.0, 2.0, -10.0]);
        assert!(cam3.yaw_deg.abs() < 1e-4);
        assert!(cam3.pitch_deg.abs() < 1e-4);
        // Look at own position: orientation unchanged.
        cam3.look_at(cam3.position);
        assert!(cam3.yaw_deg.abs() < 1e-4);
    }

    fn roster() -> Vec<OutlineCandidate> {
        vec![
            OutlineCandidate { player: 1, team: 0, position: [0.0, 0.0, 0.0], alive: true },
            OutlineCandidate { player: 2, team: 0, position: [5.0, 0.0, 0.0], alive: true },
            OutlineCandidate { player: 3, team: 1, position: [20.0, 0.0, 0.0], alive: true },
            OutlineCandidate { player: 4, team: 1, position: [10.0, 0.0, 0.0], alive: false },
            OutlineCandidate { player: 5, team: 1, position: [500.0, 0.0, 0.0], alive: true },
        ]
    }

    #[test]
    fn xray_selection_modes_colours_and_range() {
        let cam = [0.0, 2.0, 0.0];
        let all = select_xray_outlines(cam, 1, 0, &roster(), XrayMode::All, 100.0);
        // Dead (4) and out-of-range (5) excluded; nearest first.
        let players: Vec<u64> = all.iter().map(|o| o.player).collect();
        assert_eq!(players, vec![1, 2, 3]);
        assert_eq!(all[0].color, OutlineColor::SelfPlayer);
        assert_eq!(all[1].color, OutlineColor::Teammate);
        assert_eq!(all[2].color, OutlineColor::Enemy);

        let enemies = select_xray_outlines(cam, 1, 0, &roster(), XrayMode::EnemiesOnly, 100.0);
        assert_eq!(enemies.len(), 1);
        assert_eq!(enemies[0].player, 3);

        let team = select_xray_outlines(cam, 1, 0, &roster(), XrayMode::TeammatesOnly, 100.0);
        let players: Vec<u64> = team.iter().map(|o| o.player).collect();
        assert_eq!(players, vec![1, 2]);

        assert!(select_xray_outlines(cam, 1, 0, &roster(), XrayMode::Off, 100.0).is_empty());
        // Unlimited range includes the far enemy.
        let far = select_xray_outlines(cam, 1, 0, &roster(), XrayMode::All, f32::INFINITY);
        assert_eq!(far.len(), 4);
    }
}
