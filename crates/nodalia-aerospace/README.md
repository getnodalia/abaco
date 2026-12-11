# nodalia-aerospace

The aeronautics and space engine of Nodalia's engineering apps. Pure Rust, no `unsafe`, no C or
Fortran underneath, built on `nodalia-numerics`. Every failure is an error with the numbers that
explain it; nothing returns a plausible-looking wrong answer. Units are SI everywhere (metres,
seconds, kilograms, radians) unless a function says otherwise.

**Maturity: experimental to partially functional.** Each row says what it was checked against; none
of it has been compared with STK, GMAT, MATLAB's Aerospace Toolbox or any other tool.

| Module | What it does | Verified against |
|---|---|---|
| `atmosphere` | US Standard Atmosphere 1976 from −5 km to 86 km (geopotential and geometric altitude, temperature offsets, speed of sound, Sutherland viscosity), pressure and density altitude | The published base-layer table (T, p at each layer base), the geometric-altitude table values at 5 and 10 km, inversion round trips, out-of-range errors |
| `airspeed` | Mach, CAS, EAS, TAS conversions with isentropic pitot (subsonic) and Rayleigh (supersonic) relations | `qc/p` of 4.640 at Mach 2, CAS 136.4 m/s at Mach 0.8 and 11 km, round trips between every pair |
| `bodies` | Gravitational parameter, radius, J2 and rotation rate of the Sun, Earth, Moon, Venus, Mars and Jupiter | Constants typed from published values (see the module); not re-derived |
| `kepler` | Classical elements ⇄ state vectors, Kepler's equation (elliptic and hyperbolic), anomalies, vis-viva, universal-variable two-body propagation (Stumpff functions, Laguerre–Conway) | Element round trips including equatorial, circular and retrograde cases, a full period returns the initial state, energy and angular momentum conserved, hyperbolic orbits |
| `lambert` | Zero-revolution Lambert problem in the Lancaster–Blanchard variable (every transfer angle, elliptic, parabolic and hyperbolic arcs), prograde and retrograde; multi-revolution transfers (both branches) in the Lancaster–Blanchard variable, and the number of revolutions that fit | A textbook example, and every solution (also with 1–3 revolutions, both branches and senses) is propagated forward to the target position, with the number of revolutions checked against the orbit period; a circular orbit is recovered as one branch |
| `maneuver` | Hohmann, bi-elliptic, plane change, combined manoeuvres, interplanetary Hohmann, escape burns, spheres of influence | LEO to GEO (2 426 + 1 467 m/s, 5.28 h), the 1 513 m/s plane change, a bi-elliptic transfer that beats Hohmann only beyond a radius ratio of about 15.6, Earth to Mars, the Earth's sphere of influence |
| `perturb` | J2 secular rates, sun-synchronous and critical inclination, a numerical propagator with J2 and exponential drag | Nodal regression of about −5°/day at 400 km, the published sun-synchronous inclinations, the 63.435° critical inclination, the numerical J2 propagator against the secular node drift and against the two-body solution without perturbations, drag lowering a circular orbit |
| `rocket` | Tsiolkovsky, mass ratios, staging, optimal payload split, a 2-D point-mass ascent simulation | The rocket equation, the closed-form optimal staging, a vertical burn against the rocket equation minus gravity loss, a two-stage vehicle reaching orbit in the ideal model |
| `frames` | Julian date, GMST (IAU 1982), ECI ⇄ ECEF (rotation about the pole only, or with IAU 1976 precession, the 49 largest IAU 1980 nutation terms and apparent sidereal time), WGS84 geodetic coordinates, look angles, coverage cone, Walker constellations, geostationary radius | Julian dates, a textbook sidereal time, geodetic round trips and known points, look angles overhead and in the cardinal directions, the coverage circle, the 42 164 km geostationary radius, the Walker pattern, Meeus's nutation and obliquity example, and Vallado's precession/nutation/sidereal-angle example reproduced to a few metres |
| `sgp4` | Two-line element parsing (checksums, implied decimals) and SGP4 (near-Earth) and SDP4 (deep-space: lunar-solar terms, 12-hour and 24-hour resonances, in `sgp4_deep`) after Spacetrack Report #3 and Vallado's 2006 revision, WGS 72, TEME output in metres | The published verification vectors of satellite 00005 at 0 and 360 minutes (0.01 m, 1e-5 m/s); 14 deep-space sets against an independent implementation of the same model (about 0.05 mm over −50 000 to 200 000 min); refusal of bad checksums and mismatched catalogue numbers |
| `timescales` | UTC, TAI, TT and TDB as Julian dates, with the leap seconds from 1972 | The published leap-second dates, TT − UTC = 69.184 s in 2020, TDB − TT under 2 ms, refusal before 1972 |
| `ephemeris` | Heliocentric planets (JPL approximate Keplerian elements, 1800–2050), geocentric Moon (short series) and Sun, in the J2000 ecliptic or equator | The ERFA analytic ephemeris at seven dates from 1941 to 2049, with the limits stated in the module's test (Moon 800 km, inner planets up to 12 000 km, Mars 90 000 km, outer planets millions of km) |
| `mission` | Porkchop search: heliocentric Lambert arcs between two planets over a grid of dates, with the excess speeds at both ends | The 2020 Earth to Mars window (July, C3 about 13 km²/s², about 190 days), the refusal of equal bodies and out-of-range dates |
| `attitude` | Quaternions, direction cosine matrices, Euler 321, error quaternion, rigid-body Euler equations | Round trips through every representation and attitude family, gimbal lock, the short-way error quaternion, torque-free momentum and energy conserved, the axisymmetric precession rate, a PD controller settling |
| `performance` | Stall speed, best L/D, minimum drag and power, rate of climb, turns, Breguet range and endurance, phugoid and short-period approximations | Closed forms (stall, best glide, minimum power slower than minimum drag by the fourth root of three, Breguet); the phugoid and short-period approximations |
| `trim` | Steady-flight trim of the 13-state model: angle of attack, attitude and free controls for a given airspeed, climb angle, turn rate and sideslip (Newton, finite-difference Jacobian, LU with a conditioning check, backtracking, optional control bounds) | A trim built backwards recovered in climb, level flight and descent; the bank angle of a coordinated turn against `tan μ = Vψ̇/g`; refusal of unreachable conditions, wrong numbers of free controls and non-finite loads; a NaN/infinity sweep |
| `flight` | A 13-state rigid-body 6-DOF model (flat Earth, quaternion attitude), a central-difference Jacobian and modal analysis | Ballistic flight against the projectile formulas, free fall and hover, torque-free rotation keeping the quaternion unit, a linearised longitudinal model against Lanchester's phugoid, the Jacobian of a known function |

## Limits, stated plainly

* No polar motion and no UT1 − UTC: ECI to ECEF is a rotation by GMST (`eci_to_ecef`) or, with
  `eci_to_ecef_precise`, precession and nutation as well; both take the Julian date as UT1 and use it
  as TT, which costs less than a millimetre. Nutation is truncated to the 49 largest terms (a few
  milliarcseconds left out). Adequate for coverage and look angles, not for precise orbit
  determination.
* SGP4/SDP4: constants are WGS 72 and output is TEME. The deep-space code is checked against another
  implementation of the same published model, not against tracking data.
* Multi-revolution Lambert covers elliptic transfers up to 100 revolutions (there is no hyperbolic
  multi-revolution case). The porkchop search uses zero-revolution prograde arcs only.
* The ephemerides are for choosing windows, not for navigation: they were checked against ERFA's
  analytic ephemeris and not against JPL DE. Leap seconds after 2017 are assumed none.
* `perturb` has J2 and exponential drag only: no higher harmonics, third bodies or solar pressure.
* The ascent model is two-dimensional, a point mass over a non-rotating planet: it shows the trade
  between staging, thrust and gravity losses, not a launch-vehicle trajectory.
* The 6-DOF model is flat-Earth, with aerodynamic loads supplied by the caller; there is no
  aerodynamic database, no actuator or sensor model and no wind.
* The atmosphere stops at 86 km; there is no thermosphere model, so drag at orbital altitude uses an
  exponential atmosphere that the caller sets.
* Reference values were taken from published textbooks and standard tables; they are listed in the
  tests that use them.

## Licence

`MIT OR Apache-2.0`.
