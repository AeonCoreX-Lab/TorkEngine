//! Simcade driving assists, each independently toggleable.
//! All assists only ever *reduce* driver demand or add a bounded
//! corrective yaw moment — they cannot create energy.

use crate::math::clamp;

#[derive(Clone, Copy, Debug)]
pub struct Assists {
    pub abs: bool,
    pub tcs: bool,
    pub stability: bool,
    pub auto_countersteer: bool,
    /// TCS: max allowed driven-wheel slip ratio before cutting.
    pub tcs_slip_limit: f32,
    /// Stability yaw-moment gain, Nm per (rad/s) of yaw error.
    pub stability_gain: f32,
    /// Countersteer strength 0..1.
    pub countersteer_strength: f32,
}

impl Default for Assists {
    fn default() -> Self {
        Assists {
            abs: true,
            tcs: true,
            stability: true,
            auto_countersteer: true,
            tcs_slip_limit: 0.14,
            stability_gain: 9000.0,
            countersteer_strength: 0.55,
        }
    }
}

impl Assists {
    pub fn all_off() -> Self {
        Assists {
            abs: false,
            tcs: false,
            stability: false,
            auto_countersteer: false,
            ..Assists::default()
        }
    }

    /// ABS: scale brake torque down as a wheel approaches lock
    /// (slip ratio below -0.12), releasing almost fully at lock.
    pub fn abs_brake_scale(&self, kappa: f32, wheel_speed_m_s: f32) -> f32 {
        if !self.abs || wheel_speed_m_s.abs() < 1.5 {
            return 1.0;
        }
        if kappa > -0.12 {
            1.0
        } else {
            clamp(1.0 - (-kappa - 0.12) * 4.5, 0.08, 1.0)
        }
    }

    /// TCS: throttle scale given the worst driven-wheel slip ratio.
    pub fn tcs_throttle_scale(&self, worst_driven_kappa: f32) -> f32 {
        if !self.tcs {
            return 1.0;
        }
        if worst_driven_kappa <= self.tcs_slip_limit {
            1.0
        } else {
            clamp(
                1.0 - (worst_driven_kappa - self.tcs_slip_limit) * 2.6,
                0.18,
                1.0,
            )
        }
    }

    /// TCS wheel braking: real traction control also brakes the
    /// spinning driven wheel, which pulls slip down far faster
    /// than a throttle cut alone. Returns brake torque, Nm.
    pub fn tcs_brake_torque(&self, kappa: f32) -> f32 {
        if !self.tcs || kappa <= self.tcs_slip_limit {
            return 0.0;
        }
        clamp((kappa - self.tcs_slip_limit) * 1400.0, 0.0, 550.0)
    }

    /// Stability: corrective yaw moment (Nm) driving actual yaw rate
    /// toward the bicycle-model target for the current steer/speed.
    pub fn stability_yaw_moment(
        &self,
        steer_rad: f32,
        speed_m_s: f32,
        wheelbase_m: f32,
        yaw_rate: f32,
    ) -> f32 {
        if !self.stability {
            return 0.0;
        }
        let target = speed_m_s * steer_rad.tan() / wheelbase_m.max(0.5);
        let target = clamp(target, -1.6, 1.6);
        clamp(
            (target - yaw_rate) * self.stability_gain,
            -9000.0,
            9000.0,
        )
    }

    /// Auto-countersteer: extra steer angle opposing rear slip
    /// (drift), bounded so the driver can still override.
    pub fn countersteer_rad(&self, rear_slip_angle_rad: f32, max_steer_rad: f32) -> f32 {
        if !self.auto_countersteer {
            return 0.0;
        }
        // Rear sliding left (positive alpha) needs steering right.
        clamp(
            -rear_slip_angle_rad * self.countersteer_strength,
            -max_steer_rad * 0.6,
            max_steer_rad * 0.6,
        )
    }
}
