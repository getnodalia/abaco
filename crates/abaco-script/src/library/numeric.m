% SPDX-License-Identifier: MIT OR Apache-2.0
% Integration in several variables, series, fractions and fits.

function q = dblquad(f, xa, xb, ya, yb, varargin)
q = integral2(f, xa, xb, ya, yb);
end

function l = del2(u, h)
if nargin < 2
    h = 1;
end
if ~isscalar(h) || h == 0
    error('Abaco:argument', '`del2` takes one spacing that is not zero');
end
if isvector(u)
    l = reshape(lib_second(u(:), h), size(u)) / 4;
else
    l = (lib_second(u, h) + lib_second(u', h)') / 4;
end
end

function d = lib_second(u, h)
% second differences down the columns, carried in a straight line to the ends
n = size(u, 1);
d = zeros(size(u));
if n < 3
    return
end
d(2:n - 1, :) = (u(3:n, :) - 2 * u(2:n - 1, :) + u(1:n - 2, :)) / h ^ 2;
if n == 3
    d(1, :) = d(2, :);
    d(3, :) = d(2, :);
else
    d(1, :) = 2 * d(2, :) - d(3, :);
    d(n, :) = 2 * d(n - 1, :) - d(n - 2, :);
end
end

function d = divergence(varargin)
[x, y, u, v] = lib_field('divergence', varargin);
[ux, ~] = gradient(u, x, y);
[~, vy] = gradient(v, x, y);
d = ux + vy;
end

function [c, w] = curl(varargin)
[x, y, u, v] = lib_field('curl', varargin);
[~, uy] = gradient(u, x, y);
[vx, ~] = gradient(v, x, y);
c = vx - uy;
% and the angular velocity, half of it
w = c / 2;
end

function [x, y, u, v] = lib_field(name, args)
if numel(args) == 2
    u = args{1};
    v = args{2};
    x = 1:size(u, 2);
    y = 1:size(u, 1);
elseif numel(args) == 4
    x = args{1};
    y = args{2};
    u = args{3};
    v = args{4};
    if ~isvector(x), x = x(1, :); end
    if ~isvector(y), y = y(:, 1); end
else
    error('Abaco:arity', '`%s` works on plane fields: (U, V) or (X, Y, U, V)', name);
end
end

function p = legendre(n, x, kind)
if nargin < 3
    kind = 'unnorm';
end
if ~isscalar(n) || n ~= fix(n) || n < 0 || n > 1000
    error('Abaco:domain', '`legendre` needs a degree that is a whole number up to 1000');
end
x = x(:)';
if any(abs(x) > 1) || ~isreal(x)
    error('Abaco:domain', '`legendre` needs values from -1 to 1');
end
s = sqrt((1 - x) .* (1 + x));
p = zeros(n + 1, numel(x));
% fully normalised all the way, which neither overflows nor underflows early
top = sqrt(1 / 2) * ones(size(x));
for m = 0:n
    if m > 0
        top = top .* s * sqrt((2 * m + 1) / (2 * m));
    end
    a = top;
    if n > m
        b = x .* a * sqrt(2 * m + 3);
        for l = m + 2:n
            c = sqrt((4 * l ^ 2 - 1) / (l ^ 2 - m ^ 2));
            d = sqrt(((l - 1) ^ 2 - m ^ 2) / (4 * (l - 1) ^ 2 - 1));
            e = c * (x .* b - d * a);
            a = b;
            b = e;
        end
        a = b;
    end
    switch lower(kind)
        case 'norm'
            f = 1;
        case 'sch'
            f = sqrt(2 / (2 * n + 1));
            if m > 0
                f = f * sqrt(2);
            end
        case 'unnorm'
            f = (-1) ^ m * sqrt(2 / (2 * n + 1)) * exp((gammaln(n + m + 1) - gammaln(n - m + 1)) / 2);
        otherwise
            error('Abaco:argument', '`legendre` knows ''norm'' and ''sch''');
    end
    p(m + 1, :) = f * a;
end
end

function [beta, r] = nlinfit(x, y, f, beta0)
beta = lsqcurvefit(f, beta0, x, y);
r = y - feval(f, beta, x);
end

function q = quad2d(f, xa, xb, ya, yb, varargin)
q = integral2(f, xa, xb, ya, yb);
end

function q = quadl(f, a, b, varargin)
q = integral(f, a, b);
end

function q = quadv(f, a, b, varargin)
q = integral(f, a, b, 'ArrayValued', true);
end

function varargout = rat(x, tol)
% a continued fraction; with two outputs, the fraction itself
if nargin < 2
    tol = 1e-6 * sum(abs(x(isfinite(x))));
end
n = zeros(size(x));
d = zeros(size(x));
t = '';
for k = 1:numel(x)
    [n(k), d(k), t] = lib_rat(x(k), tol);
end
if nargout > 1
    varargout = {n, d};
elseif isscalar(x)
    varargout = {t};
else
    error('Abaco:size', '`rat` writes one number at a time; ask for two outputs to get all the fractions');
end
end

function [n, d, t] = lib_rat(x, tol)
if ~isfinite(x)
    n = sign(x);
    d = 0;
    if isnan(x)
        n = 0;
    end
    t = num2str(x);
    return
end
c = [1 0; 0 1];
rest = x;
t = '';
for k = 1:50
    w = round(rest);
    frac = rest - w;
    c = [c * [w; 1], c(:, 1)];
    if k == 1
        t = sprintf('%d', w);
    else
        t = [t sprintf(' + 1/(%d', w)];
    end
    if frac == 0 || abs(x - c(1, 1) / c(2, 1)) < max(tol, eps(x))
        break
    end
    rest = 1 / frac;
end
t = [t repmat(')', 1, k - 1)];
n = c(1, 1) * sign(c(2, 1));
d = abs(c(2, 1));
end

function t = rats(x)
[n, d] = rat(x, 1e-10 * max([abs(x(isfinite(x))), 0]));
t = '';
for k = 1:numel(x)
    if d(k) == 1
        t = [t sprintf('%14d', n(k))];
    elseif d(k) == 0
        t = [t sprintf('%14s', num2str(x(k)))];
    else
        t = [t sprintf('%14s', sprintf('%d/%d', n(k), d(k)))];
    end
end
end

function [b, bint, r] = regress(y, x, alpha)
if nargin < 3
    alpha = 0.05;
end
[n, p] = size(x);
if size(y, 2) ~= 1 || size(y, 1) ~= n
    error('Abaco:size', '`regress` needs y as a column with one value for each row of X');
end
b = x \ y;
r = y - x * b;
free = n - p;
if free > 0
    s = sqrt(sum(r .^ 2) / free);
    e = s * sqrt(diag(inv(x' * x)));
    half = tinv(1 - alpha / 2, free) * e;
else
    half = NaN(p, 1);
end
bint = [b - half, b + half];
end

function x = tinv(p, v)
% Student's distribution, from the inverse of its cumulative function
x = zeros(size(p));
for k = 1:numel(p)
    q = p(k);
    if ~(q >= 0 && q <= 1)
        x(k) = NaN;
    elseif q == 0.5
        x(k) = 0;
    elseif q == 0 || q == 1
        x(k) = sign(q - 0.5) * Inf;
    else
        tail = min(q, 1 - q);
        high = 1;
        while tcdf(-high, v) > tail
            high = 2 * high;
        end
        x(k) = sign(q - 0.5) * fzero(@(t) tcdf(-t, v) - tail, [0 high]);
    end
end
end

function [r, p, k] = residue(b, a)
b = lib_trim(b);
a = lib_trim(a);
if isempty(a)
    error('Abaco:domain', '`residue`: the denominator is zero');
end
b = b / a(1);
a = a / a(1);
k = [];
if numel(b) >= numel(a)
    [k, b] = deconv(b, a);
    b = lib_trim(b);
end
p = roots(a);
p = p(:);
n = numel(p);
% poles closer than this are one pole that rounding has spread
used = false(n, 1);
q = zeros(n, 1);
power = zeros(n, 1);
at = 0;
for i = 1:n
    if used(i)
        continue
    end
    near = ~used & abs(p - p(i)) <= 1e-3 * max(abs(p(i)), 1e-3);
    m = sum(near);
    c = mean(p(near));
    if abs(imag(c)) <= 1e-12 * abs(c)
        c = real(c);
    end
    used = used | near;
    for j = 1:m
        at = at + 1;
        q(at) = c;
        power(at) = j;
    end
end
p = q;
if n == 0
    r = [];
    return
end
% each term over the common denominator is a column; the numerator picks the mixture
s = zeros(n);
for i = 1:n
    rest = 1;
    for j = 1:n
        % drop as many factors of this pole as the term has
        same = p(j) == p(i) && power(j) <= power(i);
        if ~same
            rest = conv(rest, [1 -p(j)]);
        end
    end
    s(n - numel(rest) + 1:n, i) = rest(:);
end
b = [zeros(1, n - numel(b)) b];
r = s \ b(:);
end

function c = lib_trim(c)
c = c(:)';
first = find(c ~= 0, 1);
if isempty(first)
    c = [];
else
    c = c(first:end);
end
end

function q = triplequad(f, xa, xb, ya, yb, za, zb, varargin)
q = integral3(f, xa, xb, ya, yb, za, zb);
end
