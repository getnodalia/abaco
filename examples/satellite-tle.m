% A satellite from a two-line element set, propagated with SGP4 for one day: its orbit in 3-D
% around the Earth, and its ground track. The element set is the first of the SGP4 verification
% set (not a current object). Positions are in metres, in the TEME frame unless 'ecef' is asked.
l1 = '1 00005U 58002B   00179.78495062  .00000023  00000-0  28098-4 0  4753';
l2 = '2 00005  34.2682 348.7242 1859667 331.7664  19.3264 10.82419157413667';

s = tleread(l1, l2);
fprintf('period %.1f min, eccentricity %.4f, inclination %.2f deg\n', ...
        s.period / 60, s.ecc, rad2deg(s.inc));

t = linspace(0, 1440, 800);              % minutes after the epoch
[r, v] = sgp4(l1, l2, t);                % TEME
[re, ve] = sgp4(l1, l2, t, 'ecef');      % Earth-fixed

figure(1);
plotearth(); hold on
plot3(r(1,:) / 1e3, r(2,:) / 1e3, r(3,:) / 1e3, 'r');
axis equal
title('One day of SGP4'); xlabel('x (km)'); ylabel('y (km)'); zlabel('z (km)');

lat = zeros(size(t)); lon = zeros(size(t));
for k = 1:numel(t)
  g = ecef2lla(re(:,k));
  lat(k) = g(1); lon(k) = g(2);
end
figure(2);
plot(lon, lat, '.');
axis([-180 180 -90 90]); grid on
title('Ground track'); xlabel('longitude (deg)'); ylabel('latitude (deg)');
