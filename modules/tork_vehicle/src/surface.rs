//! Surface grip table. Values are simcade tuning constants chosen
//! for feel (relative ordering matches real surfaces), not measured
//! friction coefficients.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Asphalt,
    WetAsphalt,
    Mud,
    Sand,
    Ice,
}

#[derive(Clone, Copy, Debug)]
pub struct SurfaceProps {
    /// Peak friction coefficient.
    pub mu: f32,
    /// Rolling-resistance coefficient (fraction of load).
    pub rolling_resistance: f32,
    /// Extra drag in deep/loose surfaces, N per (m/s) per wheel.
    pub loose_drag: f32,
    /// Tire wear rate multiplier.
    pub wear_rate: f32,
    /// Tire heating multiplier (loose surfaces scrub more).
    pub heat_rate: f32,
}

impl Surface {
    pub fn props(self) -> SurfaceProps {
        match self {
            Surface::Asphalt => SurfaceProps {
                mu: 1.05,
                rolling_resistance: 0.012,
                loose_drag: 0.0,
                wear_rate: 1.0,
                heat_rate: 1.0,
            },
            Surface::WetAsphalt => SurfaceProps {
                mu: 0.62,
                rolling_resistance: 0.014,
                loose_drag: 2.0,
                wear_rate: 0.7,
                heat_rate: 0.6,
            },
            Surface::Mud => SurfaceProps {
                mu: 0.48,
                rolling_resistance: 0.06,
                loose_drag: 55.0,
                wear_rate: 0.5,
                heat_rate: 1.3,
            },
            Surface::Sand => SurfaceProps {
                mu: 0.55,
                rolling_resistance: 0.09,
                loose_drag: 75.0,
                wear_rate: 0.8,
                heat_rate: 1.4,
            },
            Surface::Ice => SurfaceProps {
                mu: 0.16,
                rolling_resistance: 0.006,
                loose_drag: 0.0,
                wear_rate: 0.25,
                heat_rate: 0.35,
            },
        }
    }
}
