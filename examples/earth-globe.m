% The Earth as a shaded parametric surface, with a low orbit around it and its ground track
% on the surface. `surf(X, Y, Z)` with full matrices draws any surface: a sphere here, a torus
% or a hull just as well. Kilometres; spherical Earth (radius 6378.137 km), circular orbit.
Re = 6378.137;
[lon, colat] = meshgrid(linspace(0, 2*pi, 61), linspace(0, pi, 31));
X = Re * sin(colat) .* cos(lon);
Y = Re * sin(colat) .* sin(lon);
Z = Re * cos(colat);

a = Re + 800;                      % orbit radius
inc = deg2rad(51.6);               % inclination
u = linspace(0, 2*pi * 1.5, 300);  % one and a half revolutions
ox = a * cos(u);
oy = a * sin(u) * cos(inc);
oz = a * sin(u) * sin(inc);

figure(1);
surf(X, Y, Z);
hold on
plot3(ox, oy, oz, 'r');
% Ground track: the orbit's direction projected down on the surface (non-rotating Earth).
k = Re ./ a;
plot3(k * ox, k * oy, k * oz, 'k');
axis equal
title('Low Earth orbit over a shaded globe');
xlabel('x (km)'); ylabel('y (km)'); zlabel('z (km)');
view(-35, 22);
