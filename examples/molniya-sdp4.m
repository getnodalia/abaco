% Two deep-space orbits propagated with SDP4: a Molniya-type orbit (12-hour period, eccentricity
% 0.74, inclined 63.4 degrees) and a geostationary satellite with a small inclination. The element
% sets are made up for the example (they are not current objects). Positions are in metres, in the
% TEME frame, and 'ecef' gives the Earth-fixed track.
m1 = '1 00001U 00001A   20100.50000000  .00000000  00000-0 00000-0 0  999 0';
m2 = '2 00001  63.4000 120.0000 7400000 270.0000  10.0000  2.00614000    14';
g1 = '1 00004U 00001A   20300.50000000  .00000000  00000-0 00000-0 0  999 5';
g2 = '2 00004   7.5000  85.0000 0003000 100.0000 200.0000  1.00270000    18';

sm = tleread(m1, m2);
fprintf('Molniya period %.1f min, eccentricity %.2f\n', sm.period / 60, sm.ecc);

t = linspace(0, 1440, 600);
[rm, vm] = sgp4(m1, m2, t);
[rme, vme] = sgp4(m1, m2, t, 'ecef');
[rge, vge] = sgp4(g1, g2, t, 'ecef');
fprintf('Molniya apogee radius %.0f km, perigee radius %.0f km\n', ...
        max(sqrt(sum(rm.^2))) / 1e3, min(sqrt(sum(rm.^2))) / 1e3);

figure(1);
plotearth(); hold on
plot3(rm(1,:) / 1e3, rm(2,:) / 1e3, rm(3,:) / 1e3, 'r');
axis equal
title('Molniya orbit, one day of SDP4'); xlabel('x (km)'); ylabel('y (km)'); zlabel('z (km)');

latm = zeros(size(t)); lonm = zeros(size(t));
latg = zeros(size(t)); long = zeros(size(t));
for k = 1:numel(t)
  a = ecef2lla(rme(:,k)); latm(k) = a(1); lonm(k) = a(2);
  b = ecef2lla(rge(:,k)); latg(k) = b(1); long(k) = b(2);
end
figure(2);
plot(lonm, latm, '.', long, latg, 'o');
axis([-180 180 -90 90]); grid on
legend('Molniya', 'geostationary');
title('Ground tracks'); xlabel('longitude (deg)'); ylabel('latitude (deg)');
