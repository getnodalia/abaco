# Aeronautics and spaceflight

Ábaco's aerospace engine is `nodalia-aerospace` (pure Rust, SI units, no `unsafe`, built on
`nodalia-numerics`); `abaco-script` exposes it as functions. What each module was checked against
is in [the crate README](../crates/nodalia-aerospace/README.md); what is and is not covered against
other tools is in [`parity.md`](parity.md). Maturity: **experimental to partially functional**.
Nothing here has been compared with STK, GMAT or MATLAB's Aerospace Toolbox.

## Conventions

* SI everywhere: metres, seconds, kilograms, radians. Only the geodetic and look-angle helpers
  (`lla2ecef`, `ecef2lla`, `lookangles`, `coverage`, `walker`'s inclination) take and return degrees,
  as MATLAB's do.
* State vectors are 3-element columns; `orbitprop` returns 3×n matrices (one column per time).
* The central body is the **last optional argument** of an orbital function: a gravitational
  parameter in m³/s², or a name (`'earth'`, `'moon'`, `'sun'`, `'venus'`, `'mars'`, `'jupiter'`).
  The default is the Earth. Perturbed propagation and `ssoinc`/`j2rates` need a named body.
* Every failure is an error with the numbers that explain it (an eccentricity of 1.2 for an
  elliptical anomaly, an altitude above 86 km for the atmosphere, a Lambert geometry with collinear
  positions, …). Sizes of outputs are capped.

## Functions

| Family | Functions |
|---|---|
| Atmosphere and airspeed | `[T,a,P,rho,nu] = stdatm(h[,dT])` (US Standard Atmosphere 1976, −5 to 86 km geometric), `geopotential(h)`, `pressalt(p)`, `s = airspeed('mach'|'tas'|'cas'|'eas', v, h[,dT])` (fields `mach tas cas eas q`) |
| Aircraft | `stallspeed(W,S,CLmax,rho[,n])`, `[LD,CL] = ldmax(CD0,k)`, `breguet(…)` (jet range), `[wn,zeta] = phugoid(V,LD)`, `[wn,zeta] = shortperiod(…)` |
| Orbit elements | `[E,nu] = kepler(M,e)`, `[r,v] = coe2rv(a,e,i,raan,argp,nu[,body])` (or a 6-vector), `s = rv2coe(r,v[,body])` (or six outputs), `visviva(r,a[,body])`, `orbperiod(a[,body])`, `bodyconst(body)` |
| Propagation | `[r,v] = orbitprop(r0,v0,t[,body])` (universal-variable two-body), `orbitprop(r0,v0,t,opts)` with `opts.j2`, `opts.bc` (ballistic coefficient), `opts.rho0`, `opts.h0`, `opts.H`, `opts.central` for J2 and exponential drag |
| Transfers | `[v1,v2] = lambert(r1,r2,dt[,'retrograde'][,body])`, `hohmann(r1,r2[,body])`, `bielliptic(r1,rb,r2[,body])`, `planechange(v,angle)`; with full revolutions `[v1,v2] = lambertn(r1,r2,dt,N[,'left'|'right'][,'retrograde'][,body])` (two solutions per `N`, `'right'` by default) and `lambertrevs(r1,r2,dt[,'retrograde'][,body])`, the most revolutions that fit |
| Perturbations | `[raandot,argpdot,mdot] = j2rates(a,e,i[,body])`, `ssoinc(a[,e[,body]])` |
| Rockets | `rocketdv(Isp,m0,mf)`, `rocketmass(Isp,dv[,payload])`, `staging(isp,dry,prop,payload)` (vectors, one entry per stage) |
| Time and frames | `juliandate(y,m,d[,h,mi,s])`, `gmst(jd)`, `gast(jd)`, `eci2ecef(jd,r[,'precise'])`, `ecef2eci(jd,r[,'precise'])` (`'precise'` adds IAU 1976 precession and nutation), `[dpsi,deps,eps] = nutation(jd)`, `P = precession(jd)`, `lla2ecef`, `ecef2lla` |
| Attitude | `q = eul2quat(roll,pitch,yaw)` (or one 3-vector, 3-2-1 sequence), `quat2eul(q)`, `quat2dcm(q)`, `dcm2quat(R)`, `quatmultiply(p,q)`, `quatconj(q)`, `quatrotate(q,v)`, `axang2quat(axis,angle)`, `quaterr(p,q)`; quaternions are `[w;x;y;z]` and rotate body axes into the reference frame |
| Rigid-body dynamics | `[Q,W] = rigidbody(I,q0,w0,t[,torque])` (Euler's equations; `torque` is a body-axis 3-vector or a handle `@(t,q,w)`), `X = sixdof(mass,I,x0,t,loads)` (13-state flat-Earth model, state `[u v w q0 q1 q2 q3 p q r xN yE zD]`, `loads(t,x)` returns the non-gravity body-axis `[Fx Fy Fz Mx My Mz]`) |
| Linearisation | `A = jacobianfd(f,x)` (central differences), `[wn,zeta,lambda] = flightmodes(A)` |
| Trim | `xd = sixdofderiv(mass,I,x,loads)` (the 13-state derivative, for your own solvers), `[x,u,info] = trimflight(mass,I,loads,cond,u0,free[,limits])`: the state and controls at which the model does not accelerate; `loads(x,u)` returns the body-axis `[Fx Fy Fz Mx My Mz]`, `cond` is a struct with `V` (m/s, required), `gamma` (climb angle, rad), `psidot` (turn rate, rad/s), `beta` (sideslip, rad) and `h` (altitude, m), `u0` the controls (an initial guess for the free ones), `free` the 1-based indices of the controls to solve for (two for straight flight, four for a turn or a sideslip), `limits` an optional `ncontrols×2` matrix of bounds; `info` has `alpha beta phi theta residual iterations symmetric` |
| Satellite tracking (SGP4 and SDP4) | `s = tleread(line1,line2)` (struct: `catalog`, `epoch` as Julian date, `bstar`, `inc`, `raan`, `ecc`, `argp`, `M`, `n` in rad/min, `period` in seconds; angles in radians, `bstar` in 1/Earth radii), `[r,v] = sgp4(line1,line2,tmin[,'teme'\|'ecef'])` (3×n position in metres and velocity in m/s, `tmin` minutes after the epoch; sets with a period of 225 minutes or more use SDP4 automatically; `'ecef'` rotates by GMST and corrects the velocity for the Earth's rotation) |
| Ephemerides | `[r,v] = planetpos(name, jd[,'equatorial'])` (heliocentric; `mercury venus earth emb mars jupiter saturn uranus neptune`), `[r,v] = moonpos(jd[,'equatorial'])` (geocentric), `[r,v] = sunpos(jd[,'equatorial'])` (geocentric); `jd` is TDB, 1800 to 2050, positions in metres as 3×n columns in the J2000 ecliptic unless `'equatorial'` |
| Time scales | `taiminusutc(jd_utc)`, `utc2tt(jd_utc)`, `tt2tdb(jd_tt)` (leap seconds from 1972, TT = TAI + 32.184 s, TDB periodic term under 2 ms) |
| Launch windows | `[vdep, varr] = porkchop(from, to, departures, arrivals)`: hyperbolic excess speeds (m/s) of the zero-revolution prograde heliocentric Lambert arc for every pair of dates, one row per arrival and one column per departure, `NaN` where the arrival is not after the departure; square the speed for C3 |
| Ground tracking and constellations | `[az,el,range] = lookangles([lat lon h], targets)`, `coverage(h, minElevationDeg[,radius])`, `walker(a, incDeg, T, P, F)` |

`examples/hohmann-leo-geo.m` plans a LEO-to-GEO Hohmann transfer, propagates the transfer ellipse
and plots both orbits. `examples/orbit-3d.m` propagates a J2-perturbed low Earth orbit and draws it
in 3-D around a wireframe Earth (`plot3`), then plots the ground track. `examples/lambert-multirev.m` joins two points with one full revolution, plots both branches and
prints the miss distance of each (0.000 m). `surf` draws `z = f(x,y)`
over a grid, so a sphere cannot be drawn with it; use `plot3` lines. `plotearth([unit])` draws the
Earth as a wireframe (WGS 84 equatorial radius, `'km'` by default or `'m'`) in the current 3-D axes,
and `axis equal` makes the three axes share one scale so the globe stays round.
`examples/molniya-sdp4.m` propagates a Molniya-type and a geostationary set with SDP4 and draws the orbit and both ground tracks. `examples/satellite-tle.m` reads a two-line element set, propagates one day with SGP4, draws the
orbit around the globe and the ground track. `examples/porkchop-earth-mars.m` maps the departure
energy C3 of the Earth to Mars transfer over a grid of launch and arrival dates with `porkchop` and
`imagesc` (which now draws a colour bar), and prints the best pair: the lowest C3 is 13.1 km²/s²,
leaving 80 days after 1 May 2020 and flying 193 days, the July window the 2020 missions used.

| Dark | Light |
|---|---|
| ![An SGP4 orbit around a wireframe Earth, dark theme](images/abaco-sgp4-dark.png) | ![The same figure, light theme](images/abaco-sgp4-light.png) |

| Dark | Light |
|---|---|
| ![A Molniya orbit propagated with SDP4, dark theme](images/abaco-sdp4-dark.png) | ![The same figure, light theme](images/abaco-sdp4-light.png) |

| Dark | Light |
|---|---|
| ![One-revolution Lambert transfers on both branches, dark theme](images/abaco-lambert-dark.png) | ![The same figure, light theme](images/abaco-lambert-light.png) |

| Dark | Light |
|---|---|
| ![The Earth to Mars departure-energy map, dark theme](images/abaco-porkchop-dark.png) | ![The same map, light theme](images/abaco-porkchop-light.png) |

## Trim

`trimflight` (library: `nodalia_aerospace::trim`) finds the steady condition of the 13-state model
for a given airspeed, climb angle and, optionally, turn rate and sideslip. It is a Newton iteration
with a central-difference Jacobian, an LU solve that refuses an ill-conditioned system and a
backtracking line search. A straight, wings-level condition solves for the angle of attack, the
pitch attitude and two controls (typically elevator and throttle); a turn or a sideslip also solves
for the bank angle and uses four controls. An answer that did not reach `1e-9`, a singular
Jacobian (controls that do not move the equations), the wrong number of free controls or a control
outside `limits` is an error, never a plausible-looking number. `examples/flight-trim.m` trims a
made-up light aeroplane over 35 to 70 m/s, plots the elevator and throttle it needs and linearises
the result with `jacobianfd` and `flightmodes`.

Checked against: a trim built backwards (choose the state and controls, solve the loads from the
equations, and recover them) in climb, level flight and descent; the bank angle of a coordinated
level turn, `tan μ = Vψ̇/g` (μ is the bank about the velocity vector); the linearised trimmed model
against the classical Lanchester phugoid, `ω = √2·g/V`, which is exact when the pitch damping is
zero, and against the short-period frequency `ω² = −Cmα·q̄·S·c/Iyy`. The aerodynamics in those
tests are made up and linear: nothing here is compared with flight-test data, a real aerodynamic
database or another tool's trim.

## Block

`RigidBody6Dof` (Ábaco Blocks, Continuous) is the 13-state model as a block: parameters `mass`,
`inertia` (three principal moments) and `initial` (13 values, empty for the default at rest with the
identity attitude); input `[Fx Fy Fz Mx My Mz]` in body axes (gravity is added by the block) and a
13-wide output with the state. `examples/rigid-body-pitch.json` pitches a hovering body with a torque
pulse. The block has no Simulink counterpart, so `.slx`/`.mdl` export refuses it with a message.

Four attitude-control blocks (Continuous and Math) close a loop around a body that only rotates:

| Block | Input → output | Notes |
|---|---|---|
| `RigidBodyAttitude` | torque `[Mx My Mz]` → `[q0 q1 q2 q3 p q r]` | Euler's equations with quaternion kinematics (no gimbal lock, no gravity or translation); parameters `inertia` (three principal moments) and `initial` (7 values, empty = identity at rest) |
| `QuatError` | commanded and current quaternion → `[ex ey ez]` | `2·sign(e0)·vec(q⁻¹ ⊗ q_cmd)`, the rotation vector in body axes by the shorter way round |
| `AttitudePd` | error and body rates → torque | `clamp(Kp·e − Kd·ω)` per axis; parameters `kp`, `kd` and an optional `limit` |
| `QuatToEuler` | quaternion → roll, pitch, yaw (rad) | 3-2-1; at ±90° pitch the roll reads zero |

`examples/attitude-slew.json` slews a 12/18/22 kg·m² body by 110° about a skew axis with a PD law
limited to 2 N·m (critically damped at 0.5 rad/s) and plots the Euler angles, rates and torque.
Checked: a constant torque about a principal axis against its closed form (rotation by `½·(M/I)·t²`),
conservation of angular momentum and kinetic energy while tumbling about the intermediate axis, a
PD slew that ends on the target with zero rates (either quaternion sign), the torque limit, and the
shorter-way-round error. None of the four blocks has a Simulink counterpart; export refuses them.

## Limits

* Frames: by default ECI to ECEF is a rotation by the sidereal angle; `'precise'` adds IAU 1976
  precession, the 49 largest terms of the IAU 1980 nutation and the apparent sidereal time. Polar
  motion is not applied and there is no UT1 − UTC (the IERS value): the frame
  functions take the Julian date as UT1 and use it as TT (`utc2tt` and `tt2tdb` convert dates, but they are not called by those functions), which moves the result by less than a millimetre.
  Checked against Meeus's nutation example (to 0.01″) and Vallado's example 3-15 (to about 5 m; the
  book also applies observed corrections of 0.05″ that are not applied here).
* Lambert: full-revolution transfers are elliptic (up to 100 revolutions), with a left and a right
  branch and no solution below the minimum time of flight. The zero-revolution solver covers every
  transfer angle and hyperbolic arcs. `porkchop` searches zero-revolution prograde arcs only: no
  multi-revolution, no gravity-assist chains, no optimiser over the grid.
* Perturbations: J2 and exponential drag only; no higher geopotential terms, third bodies, solar
  radiation pressure or thermosphere model.
* Rocket ascent (library only): a 2-D point mass over a non-rotating planet; useful for trade
  studies, not a launch-vehicle trajectory.
* 6-DOF: flat Earth, constant gravity, loads supplied by the caller (no aerodynamic database, no
  wind); `jacobianfd` is finite-difference, with a step that limits it to smooth models. The trim
  solver is local (it needs a starting guess that is not wildly off) and covers steady straight and
  turning flight only: no pull-up or other accelerated trim, no discontinuous loads, and the caller
  chooses which controls are free.
* Checked in Script and Blocks against: free fall and hover in closed form, torque-free
  conservation of angular momentum and energy, constant-moment spin-up, quaternion round trips and
  the Euler-angle sequence. No comparison with flight-test data or other tools.
* Ephemerides are low-precision analytic models, for choosing a window and not for navigating:
  the planets use the JPL approximate Keplerian elements for 1800 to 2050, the Moon a short
  simple-lunar-theory series. Measured against the ERFA analytic ephemeris (as used by astropy) at
  seven dates from 1941 to 2049, the tests hold the Moon to 800 km, Mercury to 6 000 km, the Earth
  to 10 000 km, Venus to 12 000 km, Mars to 90 000 km and Jupiter to Neptune to a few million km.
  That is not a comparison with the JPL DE series. Velocities are those of the mean Keplerian
  orbit. The Earth is the barycentre corrected with the Moon (`'emb'` gives the barycentre).
  There is no patched-conic design beyond the closed-form transfers, no low-thrust optimisation
  and no conjunction analysis.
* Time scales: the leap-second table ends at 2017 (37 s); later dates reuse 37 s until the table is
  extended; UTC is continuous within a day (a Julian date cannot express a leap second) and dates
  before 1972 are refused. UT1 − UTC is not modelled. TDB is TT plus the main periodic term only.
* Porkchop plots inherit the ephemeris accuracy: the 2020 Earth to Mars check reproduces the
  July window and a C3 of 13 km²/s² (the missions flew 9 to 15), which is a plausibility check
  and not a mission-design result.
* SGP4 uses the WGS 72 constants the model was fitted with and returns TEME. Sets with a period of
  225 minutes or more (geostationary, GPS, Molniya, Tundra) take the SDP4 lunar-solar and resonance
  terms automatically. Checks: the published vectors of satellite 00005 at 0 and 360 minutes (to
  0.01 m), and, for SDP4, 14 made-up element sets against an independent implementation of the
  same model (the `sgp4` Python package, run as an external program and never read) at times from
  minus 50 000 to 200 000 minutes: positions agree to about 0.05 mm, covering the 12-hour
  resonance (eccentricity above and below 0.7), the 24-hour resonance, the low-inclination branch
  and retrograde orbits. Both are implementations of the same published model, so this checks the
  code and not the model against reality. No TLE download or catalogue, no accuracy claim far from
  the epoch (element sets age within days), and the elements are those of the model, not of a
  numerical propagator with a full force model.
* 3-D figures export to SVG as a fixed view (the one `view(az, el)` set, the default angle
  otherwise): the cube, each axis named with its range, surface cells sorted from far to near,
  and 3-D lines sorted among the cells so a surface hides what is behind it (an orbit passing
  behind the Earth). The sort is by the mean depth of each cell, the painter's algorithm: it is
  right for convex shapes such as a sphere and can misorder interpenetrating or strongly
  non-convex surfaces. There is no lighting or shading apart from the colour by height, no
  perspective, and the app's own view is turned by dragging (it does not read `view`).
  `axis equal` is respected in the app (2-D and 3-D) and in the SVG export.
* `surf(X, Y, Z)` with X, Y and Z all matrices of one size draws a parametric surface (a sphere,
  a torus, a hull); `examples/earth-globe.m` shows the Earth with an orbit around it.
