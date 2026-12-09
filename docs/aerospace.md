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
| Satellite tracking (SGP4) | `s = tleread(line1,line2)` (struct: `catalog`, `epoch` as Julian date, `bstar`, `inc`, `raan`, `ecc`, `argp`, `M`, `n` in rad/min, `period` in seconds; angles in radians, `bstar` in 1/Earth radii), `[r,v] = sgp4(line1,line2,tmin[,'teme'\|'ecef'])` (3×n position in metres and velocity in m/s, `tmin` minutes after the epoch; `'ecef'` rotates by GMST and corrects the velocity for the Earth's rotation) |
| Ground tracking and constellations | `[az,el,range] = lookangles([lat lon h], targets)`, `coverage(h, minElevationDeg[,radius])`, `walker(a, incDeg, T, P, F)` |

`examples/hohmann-leo-geo.m` plans a LEO-to-GEO Hohmann transfer, propagates the transfer ellipse
and plots both orbits. `examples/orbit-3d.m` propagates a J2-perturbed low Earth orbit and draws it
in 3-D around a wireframe Earth (`plot3`), then plots the ground track. `examples/lambert-multirev.m` joins two points with one full revolution, plots both branches and
prints the miss distance of each (0.000 m). `surf` draws `z = f(x,y)`
over a grid, so a sphere cannot be drawn with it; use `plot3` lines. `plotearth([unit])` draws the
Earth as a wireframe (WGS 84 equatorial radius, `'km'` by default or `'m'`) in the current 3-D axes,
and `axis equal` makes the three axes share one scale so the globe stays round.
`examples/satellite-tle.m` reads a two-line element set, propagates one day with SGP4, draws the
orbit around the globe and the ground track.

| Dark | Light |
|---|---|
| ![An SGP4 orbit around a wireframe Earth, dark theme](images/abaco-sgp4-dark.png) | ![The same figure, light theme](images/abaco-sgp4-light.png) |

| Dark | Light |
|---|---|
| ![One-revolution Lambert transfers on both branches, dark theme](images/abaco-lambert-dark.png) | ![The same figure, light theme](images/abaco-lambert-light.png) |

## Block

`RigidBody6Dof` (Ábaco Blocks, Continuous) is the 13-state model as a block: parameters `mass`,
`inertia` (three principal moments) and `initial` (13 values, empty for the default at rest with the
identity attitude); input `[Fx Fy Fz Mx My Mz]` in body axes (gravity is added by the block) and a
13-wide output with the state. `examples/rigid-body-pitch.json` pitches a hovering body with a torque
pulse. The block has no Simulink counterpart, so `.slx`/`.mdl` export refuses it with a message.

## Limits

* Frames: by default ECI to ECEF is a rotation by the sidereal angle; `'precise'` adds IAU 1976
  precession, the 49 largest terms of the IAU 1980 nutation and the apparent sidereal time. Polar
  motion is not applied and there are no time-scale conversions (UT1, TT, UTC leap seconds): the
  Julian date is taken as UT1 and used as TT, which moves the result by less than a millimetre.
  Checked against Meeus's nutation example (to 0.01″) and Vallado's example 3-15 (to about 5 m; the
  book also applies observed corrections of 0.05″ that are not applied here).
* Lambert: full-revolution transfers are elliptic (up to 100 revolutions), with a left and a right
  branch and no solution below the minimum time of flight; there is no porkchop search.
* Perturbations: J2 and exponential drag only; no higher geopotential terms, third bodies, solar
  radiation pressure or thermosphere model.
* Rocket ascent (library only): a 2-D point mass over a non-rotating planet; useful for trade
  studies, not a launch-vehicle trajectory.
* 6-DOF: flat Earth, constant gravity, loads supplied by the caller (no aerodynamic database, no
  wind, no trim solver); `jacobianfd` is finite-difference, with a step that limits it to smooth
  models.
* Checked in Script and Blocks against: free fall and hover in closed form, torque-free
  conservation of angular momentum and energy, constant-moment spin-up, quaternion round trips and
  the Euler-angle sequence. No comparison with flight-test data or other tools.
* No interplanetary ephemerides, no patched-conic trajectory design beyond the closed-form
  transfers, no low-thrust optimisation, no conjunction analysis.
* SGP4 is the near-Earth model only (periods under 225 minutes), with the WGS 72 constants the model
  was fitted with, and it returns TEME. A deep-space set (SDP4: geostationary, Molniya, GPS) is
  refused with an error rather than propagated badly. There is no TLE download or catalogue, and
  the checks are the published vectors of satellite 00005 at 0 and 360 minutes (to 0.01 m) and
  the refusals; no comparison with other implementations, and no accuracy claim far from the epoch
  (element sets age within days).
* 3-D axes are not exported to SVG (the file says so); `axis equal` is respected in the app (2-D
  and 3-D) and in the SVG export.
