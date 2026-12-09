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
| `lambert` | Zero-revolution Lambert problem by the universal-variable method, prograde and retrograde | A textbook example, and every solution is propagated forward to the target position |
| `maneuver` | Hohmann, bi-elliptic, plane change, combined manoeuvres, interplanetary Hohmann, escape burns, spheres of influence | LEO to GEO (2 426 + 1 467 m/s, 5.28 h), the 1 513 m/s plane change, a bi-elliptic transfer that beats Hohmann only beyond a radius ratio of about 15.6, Earth to Mars, the Earth's sphere of influence |
| `perturb` | J2 secular rates, sun-synchronous and critical inclination, a numerical propagator with J2 and exponential drag | Nodal regression of about −5°/day at 400 km, the published sun-synchronous inclinations, the 63.435° critical inclination, the numerical J2 propagator against the secular node drift and against the two-body solution without perturbations, drag lowering a circular orbit |
| `rocket` | Tsiolkovsky, mass ratios, staging, optimal payload split, a 2-D point-mass ascent simulation | The rocket equation, the closed-form optimal staging, a vertical burn against the rocket equation minus gravity loss, a two-stage vehicle reaching orbit in the ideal model |
| `frames` | Julian date, GMST (IAU 1982), ECI ⇄ ECEF (rotation about the pole only), WGS84 geodetic coordinates, look angles, coverage cone, Walker constellations, geostationary radius | Julian dates, a textbook sidereal time, geodetic round trips and known points, look angles overhead and in the cardinal directions, the coverage circle, the 42 164 km geostationary radius, the Walker pattern |
| `attitude` | Quaternions, direction cosine matrices, Euler 321, error quaternion, rigid-body Euler equations | Round trips through every representation and attitude family, gimbal lock, the short-way error quaternion, torque-free momentum and energy conserved, the axisymmetric precession rate, a PD controller settling |
| `performance` | Stall speed, best L/D, minimum drag and power, rate of climb, turns, Breguet range and endurance, phugoid and short-period approximations | Closed forms (stall, best glide, minimum power slower than minimum drag by the fourth root of three, Breguet); the phugoid and short-period approximations |
| `flight` | A 13-state rigid-body 6-DOF model (flat Earth, quaternion attitude), a central-difference Jacobian and modal analysis | Ballistic flight against the projectile formulas, free fall and hover, torque-free rotation keeping the quaternion unit, a linearised longitudinal model against Lanchester's phugoid, the Jacobian of a known function |

## Limits, stated plainly

* No precession, nutation or polar motion: ECI to ECEF is a rotation by GMST, adequate for coverage and look-angle
  estimates, not for precise orbit determination.
* The Lambert solver handles only transfers of less than one revolution; multi-revolution solutions
  are not implemented.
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
