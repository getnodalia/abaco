% SPDX-License-Identifier: MIT OR Apache-2.0
% Coordinates and plane geometry.

function [x, y, z] = pol2cart(theta, r, z)
if nargin == 1
    if size(theta, 2) > 2
        z = theta(:, 3);
    end
    r = theta(:, 2);
    theta = theta(:, 1);
    x = [r .* cos(theta), r .* sin(theta)];
    if exist('z', 'var')
        x = [x z];
    end
    return
end
x = r .* cos(theta);
y = r .* sin(theta);
end

function [theta, r, z] = cart2pol(x, y, z)
if nargin == 1
    m = x;
    theta = [atan2(m(:, 2), m(:, 1)), hypot(m(:, 1), m(:, 2)), m(:, 3:end)];
    return
end
theta = atan2(y, x);
r = hypot(x, y);
end

function [az, el, r] = cart2sph(x, y, z)
flat = hypot(x, y);
r = hypot(flat, z);
el = atan2(z, flat);
az = atan2(y, x);
end

function [x, y, z] = sph2cart(az, el, r)
z = r .* sin(el);
flat = r .* cos(el);
x = flat .* cos(az);
y = flat .* sin(az);
end

function [k, area] = convhull(x, y)
if nargin == 1
    if size(x, 2) ~= 2
        error('Abaco:size', '`convhull` works on points in the plane: two columns');
    end
    y = x(:, 2);
    x = x(:, 1);
end
x = x(:);
y = y(:);
n = numel(x);
if numel(y) ~= n || n < 3
    error('Abaco:size', '`convhull` needs at least three points');
end
[~, order] = sortrows([x y]);
order = order(:)';
% the lower side and then the upper one, turning left all the way
chain = [];
for side = 1:2
    part = [];
    for p = order
        while numel(part) >= 2 && lib_turn(x, y, part(end - 1), part(end), p) <= 0
            part(end) = [];
        end
        part(end + 1) = p;
    end
    chain = [chain part(1:end - 1)];
    order = order(end:-1:1);
end
if numel(chain) < 3
    error('Abaco:domain', '`convhull`: the points lie on a line');
end
k = [chain chain(1)]';
area = polyarea(x(chain), y(chain));
end

function t = lib_turn(x, y, a, b, c)
t = (x(b) - x(a)) * (y(c) - y(a)) - (y(b) - y(a)) * (x(c) - x(a));
end

function [in, on] = inpolygon(xq, yq, xv, yv)
xv = xv(:);
yv = yv(:);
n = numel(xv);
if numel(yv) ~= n || n < 3
    error('Abaco:size', '`inpolygon` needs at least three corners, with as many x as y');
end
in = false(size(xq));
on = false(size(xq));
j = n;
for i = 1:n
    dx = xv(j) - xv(i);
    dy = yv(j) - yv(i);
    side = dx * (yq - yv(i)) - dy * (xq - xv(i));
    size_of = eps * 4 * (abs(dx) * (abs(yq) + abs(yv(i))) + abs(dy) * (abs(xq) + abs(xv(i))));
    within = xq >= min(xv(i), xv(j)) & xq <= max(xv(i), xv(j)) & yq >= min(yv(i), yv(j)) & yq <= max(yv(i), yv(j));
    on = on | (abs(side) <= size_of & within);
    if dy ~= 0
        crosses = (yv(i) > yq) ~= (yv(j) > yq);
        left = xq < dx * (yq - yv(i)) / dy + xv(i);
        in = xor(in, crosses & left);
    end
    j = i;
end
in = in | on;
end

function a = polyarea(x, y)
if isvector(x)
    x = x(:);
    y = y(:);
end
if any(size(x) ~= size(y))
    error('Abaco:size', '`polyarea` needs as many x as y');
end
% from the first corner, so a polygon far from the origin keeps its digits
x = x - x(1, :);
y = y - y(1, :);
next = [2:size(x, 1), 1];
a = abs(sum(x .* y(next, :) - x(next, :) .* y, 1)) / 2;
end

function a = rectint(r, s)
a = zeros(size(r, 1), size(s, 1));
for i = 1:size(r, 1)
    for j = 1:size(s, 1)
        w = min(r(i, 1) + r(i, 3), s(j, 1) + s(j, 3)) - max(r(i, 1), s(j, 1));
        h = min(r(i, 2) + r(i, 4), s(j, 2) + s(j, 4)) - max(r(i, 2), s(j, 2));
        a(i, j) = max(w, 0) * max(h, 0);
    end
end
end
