% A low Earth orbit with J2, seen in 3-D and as a ground track.
% Everything is SI (m, s, rad) except the geodetic coordinates, which are degrees.
Re = 6378137;
a  = Re + 420e3;
[r0, v0] = coe2rv(a, 0.001, deg2rad(51.6), deg2rad(40), deg2rad(30), 0);
T  = orbperiod(a);
fprintf('period %.1f min, nodal drift %.2f deg/day\n', T / 60, ...
        rad2deg(j2rates(a, 0.001, deg2rad(51.6))) * 86400);

t = linspace(0, 3 * T, 400);
opts.j2 = 1;
[r, v] = orbitprop(r0, v0, t, opts);

% Figure 1: the Earth as a wireframe of parallels and meridians, and the orbit around it, in km.
% (`surf` draws z = f(x, y) over a grid, so a sphere is drawn with lines.)
figure(1)
ph = linspace(0, 2*pi, 100);
hold on
for la = deg2rad(-60:30:60)
  plot3(Re*cos(la)*cos(ph) / 1e3, Re*cos(la)*sin(ph) / 1e3, Re*sin(la)*ones(size(ph)) / 1e3, 'k');
end
for lo = deg2rad(0:30:150)
  plot3(Re*cos(ph)*cos(lo) / 1e3, Re*cos(ph)*sin(lo) / 1e3, Re*sin(ph) / 1e3, 'k');
end
plot3(r(1,:) / 1e3, r(2,:) / 1e3, r(3,:) / 1e3, 'r');
title('Three orbits with J2');
xlabel('x (km)'); ylabel('y (km)'); zlabel('z (km)');

% Figure 2: the ground track. The Earth turns under the orbit by the sidereal angle.
figure(2)
jd0 = juliandate(2026, 12, 9, 12, 0, 0);
track = zeros(numel(t), 3);
for k = 1:numel(t)
  e = eci2ecef(jd0 + t(k) / 86400, r(:, k));
  track(k, :) = ecef2lla(e')';
end
plot(track(:, 2), track(:, 1), '.');
grid on
title('Ground track');
xlabel('longitude (deg)'); ylabel('latitude (deg)');
