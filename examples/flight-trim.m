% Trim and linearise a light aeroplane. `trimflight` finds the angle of attack, pitch attitude,
% elevator and throttle at which the 6-DOF model is in steady flight; the trim is then linearised
% with `jacobianfd` and `sixdofderiv`, and the short-period and phugoid modes are compared with
% the classical approximations (`shortperiod`, `phugoid`). A made-up aeroplane, SI units.
m = 1100;  S = 16.2;  b = 10.9;  cbar = 1.5;  I = [1285 1825 2666];
P = struct('cl0', 0.31, 'cla', 5.0, 'clde', 0.43, 'cd0', 0.031, 'k', 0.054, ...
           'cm0', 0.04, 'cma', -0.9, 'cmde', -1.28, 'cmq', -12, 'tmax', 3200);

function F = loads(x, u, P, S, b, cbar)
  V = norm(x(1:3));  alpha = atan2(x(3), x(1));
  [T, a, p, rho] = stdatm(-x(13));               % density at the altitude of the state
  qbar = 0.5 * rho * V^2;
  CL = P.cl0 + P.cla * alpha + P.clde * u(1);
  CD = P.cd0 + P.k * CL^2;
  Cm = P.cm0 + P.cma * alpha + P.cmde * u(1) + P.cmq * x(9) * cbar / (2 * V);
  L = qbar * S * CL;  D = qbar * S * CD;
  F = [-D * cos(alpha) + L * sin(alpha) + P.tmax * u(2); 0; ...
       -D * sin(alpha) - L * cos(alpha); 0; qbar * S * cbar * Cm; 0];
end

lf = @(x, u) loads(x, u, P, S, b, cbar);
limits = [deg2rad(-25) deg2rad(25); 0 1; -0.4 0.4; -0.4 0.4];   % elevator, throttle, aileron, rudder

% A trim curve: level flight from 35 to 70 m/s at 1500 m.
V = 35:5:70;
alpha = zeros(size(V)); de = zeros(size(V)); thr = zeros(size(V));
for k = 1:numel(V)
  [x, u, info] = trimflight(m, I, lf, struct('V', V(k), 'h', 1500), [0 0.5 0 0], [1 2], limits);
  alpha(k) = rad2deg(info.alpha);  de(k) = rad2deg(u(1));  thr(k) = 100 * u(2);
end
fprintf('   V (m/s)  alpha (deg)  elevator (deg)  throttle (%%)\n');
fprintf('%9.0f %12.2f %15.2f %14.1f\n', [V; alpha; de; thr]);

% Linearise at 50 m/s, level: states u, w, q and the pitch quaternion (q0, q2).
[x0, u0, info] = trimflight(m, I, lf, struct('V', 50, 'h', 1500), [0 0.5 0 0], [1 2], limits);
f = @(x) sixdofderiv(m, I, x, lf(x, u0));
A = jacobianfd(f, x0);
sel = [1 3 9 4 6];
[wn, zeta, lam] = flightmodes(A(sel, sel));
[~, order] = sort(wn);  wn = wn(order);  zeta = zeta(order);   % the zero mode is the quaternion norm
fprintf('\nAt 50 m/s: alpha %.2f deg, pitch %.2f deg, throttle %.0f %%\n', ...
        rad2deg(info.alpha), rad2deg(info.theta), 100 * u0(2));
[wn_classic, z_classic] = phugoid(50, 10);
fprintf('phugoid       wn %.3f rad/s, zeta %.3f   (classical %.3f)\n', wn(2), zeta(2), ...
        wn_classic);
fprintf('short period  wn %.2f rad/s, zeta %.3f\n', wn(end-1), zeta(end-1));

figure(1);
plot(V, alpha, 'o-', V, de, 's-'); grid on
legend('angle of attack', 'elevator');
title('Level-flight trim'); xlabel('airspeed (m/s)'); ylabel('degrees');
figure(2);
plot(V, thr, 'o-'); grid on
title('Throttle for level flight'); xlabel('airspeed (m/s)'); ylabel('throttle (%)');
