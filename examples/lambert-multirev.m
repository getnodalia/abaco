% Lambert's problem with one full revolution: two solutions join the same two points in the same time.
% Everything is SI: metres, seconds, radians.
mu = 3.986004418e14;                  % Earth, m^3/s^2
r1 = [7.0e6; 0; 0];                   % departure
r2 = [0; 9.0e6; 1.0e6];               % arrival
T  = 2*pi*sqrt(8e6^3 / mu);           % the period of an orbit of roughly this size
dt = 1.6 * T;

fprintf('revolutions that fit in %.0f s: %d\n', dt, lambertrevs(r1, r2, dt));

[a1, b1] = lambertn(r1, r2, dt, 1, 'left');
[a2, b2] = lambertn(r1, r2, dt, 1, 'right');
fprintf('left  branch departure speed %.1f m/s\n', norm(a1));
fprintf('right branch departure speed %.1f m/s\n', norm(a2));

t = linspace(0, dt, 400);
[rl, vl] = orbitprop(r1, a1, t);
[rr, vr] = orbitprop(r1, a2, t);
fprintf('miss distance, left %.3f m, right %.3f m\n', norm(rl(:,end) - r2), norm(rr(:,end) - r2));

th = linspace(0, 2*pi, 200);
plot(6378137*cos(th) / 1e3, 6378137*sin(th) / 1e3, 'k'); hold on
plot(rl(1,:) / 1e3, rl(2,:) / 1e3, 'r');
plot(rr(1,:) / 1e3, rr(2,:) / 1e3, 'b');
plot(r1(1) / 1e3, r1(2) / 1e3, 'ko');
plot(r2(1) / 1e3, r2(2) / 1e3, 'ks');
axis equal; grid on
title('One-revolution Lambert: both branches');
xlabel('x (km)'); ylabel('y (km)');
legend('Earth', 'left branch', 'right branch', 'departure', 'arrival');
