//! Build-profile descriptor for the flight profile.
//!
//! External flight/geospatial libraries are recorded here as
//! *optional* and *verify-before-link*, and are never enabled by
//! default. This module links nothing; it is the machine-readable
//! statement of that policy so build tooling and audits can check
//! it. Default physics is Jolt and there is exactly one renderer,
//! per TorkEngine policy.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepRole {
    FlightDynamics,
    GeospatialTiles,
}

#[derive(Clone, Copy, Debug)]
pub struct ExternalDep {
    pub name: &'static str,
    pub role: DepRole,
    /// Licence as understood, with its verification status. The
    /// exact licence/version must be verified from the upstream
    /// source before any linking.
    pub license_note: &'static str,
    pub optional: bool,
    pub default_enabled: bool,
    pub verify_before_link: bool,
}

#[derive(Clone, Debug)]
pub struct FlightBuildProfile {
    pub deps: Vec<ExternalDep>,
    pub default_physics: &'static str,
    pub renderer_count: u32,
}

/// The flight-sim build profile as shipped: no external flight or
/// geospatial library is on by default.
pub fn flight_build_profile() -> FlightBuildProfile {
    FlightBuildProfile {
        deps: vec![
            ExternalDep {
                name: "JSBSim",
                role: DepRole::FlightDynamics,
                license_note: "LGPL (exact version/terms unverified; verify from upstream source before linking)",
                optional: true,
                default_enabled: false,
                verify_before_link: true,
            },
            ExternalDep {
                name: "Cesium Native",
                role: DepRole::GeospatialTiles,
                license_note: "Apache-2.0 expected (unverified; verify from upstream source before linking)",
                optional: true,
                default_enabled: false,
                verify_before_link: true,
            },
        ],
        default_physics: "Jolt",
        renderer_count: 1,
    }
}

impl FlightBuildProfile {
    pub fn dep(&self, name: &str) -> Option<&ExternalDep> {
        self.deps.iter().find(|d| d.name == name)
    }

    /// Policy check: no external dependency may be default-enabled,
    /// every external dependency must be optional and marked
    /// verify-before-link, physics default stays Jolt, one renderer.
    pub fn validate(&self) -> Result<(), String> {
        for d in &self.deps {
            if d.default_enabled {
                return Err(format!("{} must never be default-enabled", d.name));
            }
            if !d.optional {
                return Err(format!("{} must stay optional", d.name));
            }
            if !d.verify_before_link {
                return Err(format!("{} must be verify-before-link", d.name));
            }
        }
        if self.default_physics != "Jolt" {
            return Err("default physics must stay Jolt".to_string());
        }
        if self.renderer_count != 1 {
            return Err("exactly one renderer".to_string());
        }
        Ok(())
    }
}
