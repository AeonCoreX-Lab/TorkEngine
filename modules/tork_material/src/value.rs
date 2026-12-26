//! Typed parameter values.
//!
//! Colour is a distinct type from `Vec4` even though both pack as four
//! floats: setting a colour parameter from a plain vector (or reading
//! one back as a vector) is a type error, because the two mean
//! different things in a shader and mixing them is a real bug class.

/// A typed material parameter value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ParamValue {
    Float(f32),
    Vec2([f32; 2]),
    Vec3([f32; 3]),
    Vec4([f32; 4]),
    /// RGBA colour, linear-space components (conversion is the
    /// caller's job; this crate stores what it is given).
    Colour([f32; 4]),
    Bool(bool),
    Int(i32),
}

impl ParamValue {
    pub fn type_name(&self) -> &'static str {
        match self {
            ParamValue::Float(_) => "float",
            ParamValue::Vec2(_) => "vec2",
            ParamValue::Vec3(_) => "vec3",
            ParamValue::Vec4(_) => "vec4",
            ParamValue::Colour(_) => "colour",
            ParamValue::Bool(_) => "bool",
            ParamValue::Int(_) => "int",
        }
    }

    /// Same variant (type), regardless of payload.
    pub fn same_type(&self, other: &ParamValue) -> bool {
        self.type_name() == other.type_name()
    }

    /// All float components finite. Non-finite values are rejected at
    /// set time: a NaN in a uniform buffer poisons every pixel it
    /// touches and is almost never intended.
    pub fn is_finite(&self) -> bool {
        match self {
            ParamValue::Float(v) => v.is_finite(),
            ParamValue::Vec2(v) => v.iter().all(|x| x.is_finite()),
            ParamValue::Vec3(v) => v.iter().all(|x| x.is_finite()),
            ParamValue::Vec4(v) | ParamValue::Colour(v) => v.iter().all(|x| x.is_finite()),
            ParamValue::Bool(_) | ParamValue::Int(_) => true,
        }
    }

    /// Linear interpolation towards `other` at `t` in `0.0..=1.0`.
    /// Float-like types lerp component-wise. `Bool`/`Int` have no
    /// meaningful midpoint: they hold the start value until `t >= 0.5`,
    /// then switch. Mismatched types return `self` (callers validate
    /// types before starting a transition).
    pub fn lerp(&self, other: &ParamValue, t: f32) -> ParamValue {
        let t = t.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * t;
        match (self, other) {
            (ParamValue::Float(a), ParamValue::Float(b)) => ParamValue::Float(mix(*a, *b)),
            (ParamValue::Vec2(a), ParamValue::Vec2(b)) => {
                ParamValue::Vec2([mix(a[0], b[0]), mix(a[1], b[1])])
            }
            (ParamValue::Vec3(a), ParamValue::Vec3(b)) => {
                ParamValue::Vec3([mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])])
            }
            (ParamValue::Vec4(a), ParamValue::Vec4(b)) => {
                ParamValue::Vec4([mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), mix(a[3], b[3])])
            }
            (ParamValue::Colour(a), ParamValue::Colour(b)) => {
                ParamValue::Colour([mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2]), mix(a[3], b[3])])
            }
            (ParamValue::Bool(_), ParamValue::Bool(b)) => {
                if t >= 0.5 { ParamValue::Bool(*b) } else { *self }
            }
            (ParamValue::Int(_), ParamValue::Int(b)) => {
                if t >= 0.5 { ParamValue::Int(*b) } else { *self }
            }
            _ => *self,
        }
    }
}
