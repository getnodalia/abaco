% Hohmann transfer from a 300 km parking orbit to the geostationary orbit.
% Everything is SI: metres, seconds, radians.
mu  = 3.986004418e14;          % Earth, m^3/s^2
r1  = 6378137 + 300e3;         % parking orbit radius
r2  = 42164e3;                 % geostationary radius

h = hohmann(r1, r2);
fprintf('burn 1   %.1f m/s\n', h.dv1);
fprintf('burn 2   %.1f m/s\n', h.dv2);
fprintf('total    %.1f m/s in %.2f h\n', h.dv, h.tof / 3600);

% The transfer ellipse, flown from perigee with the engine's universal-variable propagator.
v_peri = visviva(r1, h.a);
t = linspace(0, h.tof, 200);
[r, v] = orbitprop([r1; 0; 0], [0; v_peri; 0], t);

% Both circular orbits for reference.
th = linspace(0, 2*pi, 200);
plot(r1*cos(th) / 1e3, r1*sin(th) / 1e3, 'b'); hold on
plot(r2*cos(th) / 1e3, r2*sin(th) / 1e3, 'g');
plot(r(1,:) / 1e3, r(2,:) / 1e3, 'r');
axis equal; grid on
title('Hohmann transfer, LEO to GEO');
xlabel('x (km)'); ylabel('y (km)');
legend('parking orbit', 'geostationary orbit', 'transfer');
