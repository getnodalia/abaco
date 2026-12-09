// SPDX-License-Identifier: MIT OR Apache-2.0
//! Physical constants of the standard gravitational bodies. Values are the published ones
//! (IAU 2015 nominal values where they exist, WGS 84 for the Earth's shape, DE-series masses
//! for the others); each field says what it is.

/// Standard gravitational acceleration, m/s² (CGPM 1901).
pub const G0: f64 = 9.806_65;

/// A central body.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Body {
    /// Name, lower case.
    pub name: &'static str,
    /// Gravitational parameter `GM`, m³/s².
    pub mu: f64,
    /// Equatorial radius, m.
    pub radius: f64,
    /// Second zonal harmonic `J2`, dimensionless.
    pub j2: f64,
    /// Sidereal rotation rate, rad/s.
    pub rotation_rate: f64,
}

/// The Sun (`GM` IAU 2015 nominal; radius is the nominal solar radius).
pub const SUN: Body = Body {
    name: "sun",
    mu: 1.327_124_4e20,
    radius: 6.957e8,
    j2: 2.2e-7,
    rotation_rate: 2.865e-6,
};
/// The Earth (`GM` and `J2` from EGM96/WGS 84, equatorial radius WGS 84).
pub const EARTH: Body = Body {
    name: "earth",
    mu: 3.986_004_418e14,
    radius: 6_378_137.0,
    j2: 1.082_626_68e-3,
    rotation_rate: 7.292_115_0e-5,
};
/// The Moon.
pub const MOON: Body = Body {
    name: "moon",
    mu: 4.902_800_066e12,
    radius: 1_737_400.0,
    j2: 2.032_4e-4,
    rotation_rate: 2.661_7e-6,
};
/// Venus.
pub const VENUS: Body = Body {
    name: "venus",
    mu: 3.248_585_92e14,
    radius: 6_051_800.0,
    j2: 4.458e-6,
    rotation_rate: -2.992_4e-7,
};
/// Mars.
pub const MARS: Body = Body {
    name: "mars",
    mu: 4.282_837_4e13,
    radius: 3_396_200.0,
    j2: 1.960_45e-3,
    rotation_rate: 7.088_2e-5,
};
/// Jupiter (radius at the 1-bar level).
pub const JUPITER: Body = Body {
    name: "jupiter",
    mu: 1.266_865_34e17,
    radius: 71_492_000.0,
    j2: 1.469_6e-2,
    rotation_rate: 1.758_5e-4,
};

/// Every body the engine knows.
pub const ALL: [Body; 6] = [SUN, EARTH, MOON, VENUS, MARS, JUPITER];

/// The body called `name` (case-insensitive).
pub fn by_name(name: &str) -> Option<Body> {
    ALL.iter()
        .copied()
        .find(|b| b.name.eq_ignore_ascii_case(name.trim()))
}

/// Length of the Julian year in seconds (365.25 days).
pub const JULIAN_YEAR: f64 = 365.25 * 86_400.0;
/// Length of the tropical year in seconds (365.242 19 days), the period of a sun-synchronous node.
pub const TROPICAL_YEAR: f64 = 365.242_19 * 86_400.0;
