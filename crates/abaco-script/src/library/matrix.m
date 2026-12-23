% SPDX-License-Identifier: MIT OR Apache-2.0
% Matrices: construction, norms, elimination, iterative solvers.

function [lower, upper] = bandwidth(a, kind)
[i, j] = find(a);
low = max([0; i(:) - j(:)]);
up = max([0; j(:) - i(:)]);
if nargin > 1
    if strcmpi(kind, 'lower')
        lower = low;
    elseif strcmpi(kind, 'upper')
        lower = up;
    else
        error('Abaco:argument', '`bandwidth` knows ''lower'' and ''upper''');
    end
else
    lower = low;
    upper = up;
end
end

function [x, flag, relres, iter] = bicgstab(a, b, tol, maxit, varargin)
if nargin < 3 || isempty(tol), tol = 1e-6; end
if nargin < 4 || isempty(maxit), maxit = min(numel(b), 20); end
[solve, x] = lib_solver_start('bicgstab', b, varargin);
nb = norm(b);
flag = 0;
iter = 0;
if nb == 0
    x = zeros(size(b));
    relres = 0;
    return
end
r = b - lib_apply(a, x);
s0 = r;
rho = 1; alpha = 1; omega = 1;
v = zeros(size(b));
p = v;
best = x;
bestres = norm(r) / nb;
relres = bestres;
while relres > tol
    if iter >= maxit
        flag = 1;
        break
    end
    iter = iter + 1;
    rho1 = s0' * r;
    if rho1 == 0 || ~isfinite(rho1)
        flag = 4;
        break
    end
    beta = (rho1 / rho) * (alpha / omega);
    rho = rho1;
    p = r + beta * (p - omega * v);
    ph = solve(p);
    v = lib_apply(a, ph);
    alpha = rho / (s0' * v);
    if ~isfinite(alpha)
        flag = 4;
        break
    end
    s = r - alpha * v;
    sh = solve(s);
    t = lib_apply(a, sh);
    if norm(s) == 0
        omega = 0;
        x = x + alpha * ph;
    else
        omega = (t' * s) / (t' * t);
        x = x + alpha * ph + omega * sh;
    end
    % the true residual, not the one the recurrence predicts
    r = s - omega * t;
    relres = norm(b - lib_apply(a, x)) / nb;
    if relres < bestres
        best = x;
        bestres = relres;
    end
    if omega == 0 && relres > tol
        flag = 4;
        break
    end
end
x = best;
relres = bestres;
lib_solver_end('bicgstab', nargout, flag, iter, relres);
end

function [x, flag, relres, iter] = gmres(a, b, restart, tol, maxit, varargin)
n = numel(b);
if nargin < 3, restart = []; end
if nargin < 4 || isempty(tol), tol = 1e-6; end
if isempty(restart) || restart >= n
    inner = n;
    if nargin < 5 || isempty(maxit), maxit = min(n, 10); end
    inner = min(maxit, n);
    outer = 1;
    whole = isempty(restart);
else
    inner = restart;
    if nargin < 5 || isempty(maxit), maxit = min(ceil(n / restart), 10); end
    outer = maxit;
end
[solve, x] = lib_solver_start('gmres', b, varargin);
nb = norm(b);
iter = [0 0];
flag = 1;
if nb == 0
    x = zeros(size(b));
    flag = 0;
    relres = 0;
    return
end
relres = norm(b - lib_apply(a, x)) / nb;
if relres <= tol
    flag = 0;
    return
end
for cycle = 1:outer
    r = solve(b - lib_apply(a, x));
    beta = norm(r);
    q = zeros(n, inner + 1);
    h = zeros(inner + 1, inner);
    q(:, 1) = r / beta;
    for k = 1:inner
        w = solve(lib_apply(a, q(:, k)));
        % twice, so rounding does not spoil the orthogonality
        for pass = 1:2
            c = q(:, 1:k)' * w;
            w = w - q(:, 1:k) * c;
            h(1:k, k) = h(1:k, k) + c;
        end
        h(k + 1, k) = norm(w);
        rhs = zeros(k + 1, 1);
        rhs(1) = beta;
        y = h(1:k + 1, 1:k) \ rhs;
        iter = [cycle k];
        estimate = norm(rhs - h(1:k + 1, 1:k) * y);
        if h(k + 1, k) <= eps * norm(h(1:k, k)) || estimate <= tol * beta / max(1, relres) || k == inner
            trial = x + q(:, 1:k) * y;
            res = norm(b - lib_apply(a, trial)) / nb;
            if res <= tol || k == inner || h(k + 1, k) <= eps * norm(h(1:k, k))
                break
            end
        end
        q(:, k + 1) = w / h(k + 1, k);
    end
    x = trial;
    relres = res;
    if relres <= tol
        flag = 0;
        break
    end
end
lib_solver_end('gmres', nargout, flag, iter(end), relres);
end

function y = lib_apply(a, x)
if isnumeric(a)
    y = a * x;
else
    y = feval(a, x);
end
end

function [solve, x] = lib_solver_start(name, b, args)
% the preconditioner as a function, and the first guess
if size(b, 2) ~= 1
    error('Abaco:size', '`%s` needs the right-hand side as a column', name);
end
m1 = [];
m2 = [];
x = zeros(size(b));
if numel(args) >= 1, m1 = args{1}; end
if numel(args) >= 2, m2 = args{2}; end
if numel(args) >= 3 && ~isempty(args{3}), x = args{3}; end
if isempty(m1) && isempty(m2)
    solve = @(r) r;
elseif isempty(m2)
    solve = @(r) lib_precondition(m1, r);
else
    solve = @(r) lib_precondition(m2, lib_precondition(m1, r));
end
end

function z = lib_precondition(m, r)
if isnumeric(m)
    z = m \ r;
else
    z = feval(m, r);
end
end

function lib_solver_end(name, outputs, flag, iter, relres)
if outputs < 2 && flag ~= 0
    warning('`%s` stopped after %d iterations with a relative residual of %.2g: the solution does not meet the tolerance', name, iter, relres);
end
end

function c = condest(a)
if size(a, 1) ~= size(a, 2)
    error('Abaco:size', '`condest` needs a square matrix');
end
% exact here, through the inverse
a = full(a);
c = norm(a, 1) * norm(inv(a), 1);
end

function h = hadamard(n)
if ~isscalar(n) || n < 1 || n ~= fix(n) || n > 4096 || log2(n) ~= fix(log2(n))
    error('Abaco:domain', '`hadamard` is available for powers of two up to 4096');
end
h = 1;
while size(h, 1) < n
    h = [h h; h -h];
end
end

function h = invhilb(n)
if ~isscalar(n) || n < 0 || n ~= fix(n) || n > 500
    error('Abaco:domain', '`invhilb` needs a whole number up to 500');
end
h = zeros(n);
p = n;
for i = 1:n
    if i > 1
        p = ((n - i + 1) * p * (n + i - 1)) / (i - 1) ^ 2;
    end
    r = p * p;
    h(i, i) = r / (2 * i - 1);
    for j = i + 1:n
        r = -((n - j + 1) * r * (n + j - 1)) / (j - 1) ^ 2;
        h(i, j) = r / (i + j - 1);
        h(j, i) = h(i, j);
    end
end
end

function t = ishermitian(a, kind)
if size(a, 1) ~= size(a, 2)
    t = false;
elseif nargin > 1 && strcmpi(kind, 'skew')
    t = isequal(a, -a');
else
    t = isequal(a, a');
end
end

function [x, e, w] = lscov(a, b, v)
if nargin < 3
    v = ones(size(a, 1), 1);
end
if isvector(v)
    if any(v < 0)
        error('Abaco:domain', '`lscov` needs weights that are not negative');
    end
    f = sqrt(v(:));
    a = a .* f;
    b = b .* f;
else
    c = chol(v, 'lower');
    a = c \ a;
    b = c \ b;
end
x = a \ b;
if nargout > 1
    n = size(a, 1) - size(a, 2);
    w = sum(abs(b - a * x) .^ 2, 1) / max(n, 1);
    e = sqrt(diag(inv(a' * a)) * w);
end
end

function x = lsqminnorm(a, b)
x = pinv(full(a)) * b;
end

function [x, resnorm, residual] = lsqnonneg(a, b)
% the active-set method of Lawson and Hanson
n = size(a, 2);
if size(a, 1) ~= size(b, 1) || size(b, 2) ~= 1
    error('Abaco:size', '`lsqnonneg` needs a column with one value for each row of the matrix');
end
tol = 10 * eps * norm(a, 1) * max(size(a));
free = false(n, 1);
x = zeros(n, 1);
w = a' * (b - a * x);
rounds = 0;
while any(~free) && any(w(~free) > tol)
    trial = w;
    trial(free) = -Inf;
    [~, k] = max(trial);
    free(k) = true;
    z = zeros(n, 1);
    z(free) = a(:, free) \ b;
    while any(z(free) <= 0)
        rounds = rounds + 1;
        if rounds > 10 * n
            error('Abaco:convergence', '`lsqnonneg` did not settle after %d changes of the active set', rounds);
        end
        q = z <= 0 & free;
        step = min(x(q) ./ (x(q) - z(q)));
        x = x + step * (z - x);
        free = free & abs(x) >= tol;
        x(~free) = 0;
        z = zeros(n, 1);
        z(free) = a(:, free) \ b;
    end
    x = z;
    w = a' * (b - a * x);
end
residual = b - a * x;
resnorm = residual' * residual;
end

function c = mat2cell(a, r, k)
if nargin < 3
    k = size(a, 2);
end
if sum(r) ~= size(a, 1) || sum(k) ~= size(a, 2)
    error('Abaco:size', '`mat2cell`: the pieces must add up to %d by %d', size(a, 1), size(a, 2));
end
c = cell(numel(r), numel(k));
row = 0;
for i = 1:numel(r)
    col = 0;
    for j = 1:numel(k)
        c{i, j} = a(row + 1:row + r(i), col + 1:col + k(j));
        col = col + k(j);
    end
    row = row + r(i);
end
end

function n = nzmax(a)
n = nnz(a);
end

function z = pagemtimes(x, varargin)
if numel(varargin) == 1
    y = varargin{1};
    tx = 'none';
    ty = 'none';
elseif numel(varargin) == 3
    tx = varargin{1};
    y = varargin{2};
    ty = varargin{3};
else
    error('Abaco:arity', '`pagemtimes` takes (X, Y) or (X, op, Y, op)');
end
if ~strcmpi(tx, 'none'), x = pagetranspose(x); end
if ~strcmpi(ty, 'none'), y = pagetranspose(y); end
if ndims(x) > 3 || ndims(y) > 3
    error('Abaco:size', '`pagemtimes` works on arrays of up to three dimensions');
end
px = size(x, 3);
py = size(y, 3);
if px ~= py && px ~= 1 && py ~= 1
    error('Abaco:size', '`pagemtimes`: one array has %d pages and the other %d', px, py);
end
z = zeros(size(x, 1), size(y, 2), max(px, py));
for k = 1:max(px, py)
    z(:, :, k) = x(:, :, min(k, px)) * y(:, :, min(k, py));
end
end

function y = pagetranspose(x)
if ndims(x) > 3
    error('Abaco:size', '`pagetranspose` works on arrays of up to three dimensions');
end
y = permute(x, [2 1 3]);
end

function [r, pivots] = rref(a, tol)
[m, n] = size(a);
if nargin < 2
    tol = max(m, n) * eps * norm(a, Inf);
end
r = a;
pivots = [];
i = 1;
for j = 1:n
    if i > m
        break
    end
    [p, k] = max(abs(r(i:m, j)));
    k = k + i - 1;
    if p <= tol
        r(i:m, j) = 0;
        continue
    end
    pivots(end + 1) = j;
    r([i k], j:n) = r([k i], j:n);
    r(i, j:n) = r(i, j:n) / r(i, j);
    for q = [1:i - 1, i + 1:m]
        r(q, j:n) = r(q, j:n) - r(q, j) * r(i, j:n);
    end
    i = i + 1;
end
end

function a = rosser()
a = [611 196 -192 407 -8 -52 -49 29
    196 899 113 -192 -71 -43 -8 -44
    -192 113 899 196 61 49 8 52
    407 -192 196 611 8 44 59 -23
    -8 -71 61 8 411 -599 208 208
    -52 -43 49 44 -599 411 208 208
    -49 -8 8 59 208 208 99 -911
    29 -44 52 -23 208 208 -911 99];
end

function r = spfun(f, s)
[i, j, v] = find(s);
r = sparse(i, j, feval(f, v), size(s, 1), size(s, 2));
end

function s = sprand(m, n, density)
s = lib_sprand(m, n, density, @rand);
end

function s = sprandn(m, n, density)
s = lib_sprand(m, n, density, @randn);
end

function s = lib_sprand(m, n, density, draw)
if density < 0 || density > 1
    error('Abaco:domain', 'the density must be from 0 to 1');
end
k = round(m * n * density);
if m * n > 1e6
    % repeated places are few in a matrix this large; draw until there are enough
    at = [];
    while numel(at) < k
        at = unique([at; ceil(rand(k - numel(at), 1) * m * n)]);
    end
else
    at = randperm(m * n, k)';
end
s = sparse(mod(at - 1, m) + 1, floor((at - 1) / m) + 1, draw(k, 1), m, n);
end

function n = vecnorm(a, p, dim)
if nargin < 2 || isempty(p)
    p = 2;
end
if nargin < 3
    dim = lib_dim(a);
end
if ~isscalar(p) || ~(p > 0)
    error('Abaco:domain', '`vecnorm` needs a positive p');
end
a = abs(a);
if p == Inf
    n = max(a, [], dim);
elseif p == 1
    n = sum(a, dim);
else
    % scaled, so large and small values neither overflow nor vanish
    top = max(a, [], dim);
    unit = top;
    unit(unit == 0 | ~isfinite(unit)) = 1;
    n = unit .* sum((a ./ unit) .^ p, dim) .^ (1 / p);
end
end

function varargout = eigs(a, k, which)
% through all the eigenvalues, so for matrices that fit in memory full
if nargin < 2
    k = 6;
end
if nargin < 3
    which = 'largestabs';
end
[v, d] = eig(lib_full('eigs', a));
d = diag(d);
if isnumeric(which)
    key = abs(d - which);
else
    switch lower(which)
        case {'largestabs', 'lm'}, key = -abs(d);
        case {'smallestabs', 'sm'}, key = abs(d);
        case {'largestreal', 'lr', 'la'}, key = -real(d);
        case {'smallestreal', 'sr', 'sa'}, key = real(d);
        otherwise
            error('Abaco:argument', '`eigs` does not know which eigenvalues are ''%s''', which);
    end
end
[~, at] = sort(key);
at = at(1:min(k, numel(at)));
if nargout > 1
    varargout = {v(:, at), diag(d(at))};
else
    varargout = {d(at)};
end
end

function varargout = svds(a, k)
if nargin < 2
    k = 6;
end
[u, s, v] = svd(lib_full('svds', a), 'econ');
k = min(k, size(s, 1));
if nargout > 1
    varargout = {u(:, 1:k), s(1:k, 1:k), v(:, 1:k)};
else
    s = diag(s);
    varargout = {s(1:k)};
end
end

function a = lib_full(name, a)
if ~isnumeric(a)
    error('Abaco:type', '`%s` needs the matrix itself', name);
end
if max(size(a)) > 2000
    error('Abaco:limit', '`%s` works through the full matrix, up to 2000 rows; this one has %d', name, max(size(a)));
end
a = full(a);
end
