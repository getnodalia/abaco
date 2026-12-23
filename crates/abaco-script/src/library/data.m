% SPDX-License-Identifier: MIT OR Apache-2.0
% Cleaning and summarising data. Matrices are worked down their columns unless told otherwise.

function d = lib_dim(x)
% the first dimension with more than one element
d = 1;
if size(x, 1) == 1
    d = 2;
end
end

function b = discretize(x, edges, varargin)
if isscalar(edges)
    error('Abaco:argument', '`discretize` needs the bin edges; a number of bins alone is not supported');
end
if any(diff(edges(:)) <= 0)
    error('Abaco:domain', '`discretize`: the edges must increase');
end
right = false;
values = [];
k = 1;
while k <= numel(varargin)
    if ischar(varargin{k}) && strcmpi(varargin{k}, 'IncludedEdge') && k < numel(varargin)
        right = strcmpi(varargin{k + 1}, 'right');
        k = k + 2;
    elseif isnumeric(varargin{k}) && k == 1
        values = varargin{k};
        k = k + 1;
    else
        error('Abaco:argument', '`discretize`: the only option is ''IncludedEdge''');
    end
end
n = numel(edges) - 1;
if ~isempty(values) && numel(values) ~= n
    error('Abaco:size', '`discretize` needs one value for each of the %d bins', n);
end
b = NaN(size(x));
for k = 1:n
    if right
        in = x > edges(k) & x <= edges(k + 1);
        if k == 1
            in = in | x == edges(1);
        end
    else
        in = x >= edges(k) & x < edges(k + 1);
        if k == n
            in = in | x == edges(end);
        end
    end
    if isempty(values)
        b(in) = k;
    else
        b(in) = values(k);
    end
end
end

function [y, filled] = fillmissing(x, method, varargin)
if ~ischar(method)
    error('Abaco:argument', '`fillmissing` needs a method such as ''linear'', ''previous'' or ''constant''');
end
method = lower(method);
if strcmp(method, 'constant')
    if isempty(varargin)
        error('Abaco:arity', '`fillmissing` with ''constant'' needs the value to put in');
    end
    value = varargin{1};
    varargin(1) = [];
end
if ~any(strcmp(method, {'constant', 'previous', 'next', 'nearest', 'linear', 'spline', 'pchip', 'makima'}))
    error('Abaco:argument', '`fillmissing` does not know the method ''%s''', method);
end
if numel(varargin) > 1
    error('Abaco:argument', '`fillmissing` takes a method and a dimension, and no other options');
end
dim = lib_dim(x);
if ~isempty(varargin)
    dim = varargin{1};
end
filled = isnan(x);
if strcmp(method, 'constant') && isscalar(value)
    y = x;
    y(filled) = value;
    return
end
if dim == 2
    x = x';
end
y = x;
n = size(x, 1);
for j = 1:size(x, 2)
    c = x(:, j);
    gap = find(isnan(c));
    good = find(~isnan(c));
    if isempty(gap) || isempty(good)
        continue
    end
    switch method
        case 'constant'
            c(gap) = value(j);
        case 'previous'
            for k = gap'
                if k > 1
                    c(k) = c(k - 1);
                end
            end
        case 'next'
            for k = gap(end:-1:1)'
                if k < n
                    c(k) = c(k + 1);
                end
            end
        otherwise
            if numel(good) == 1
                if strcmp(method, 'nearest')
                    c(gap) = c(good);
                end
            else
                c(gap) = interp1(good, c(good), gap, method, 'extrap');
            end
    end
    y(:, j) = c;
end
if dim == 2
    y = y';
end
end

function m = geomean(x, varargin)
if any(x(:) < 0)
    error('Abaco:domain', '`geomean` needs values that are not negative');
end
m = exp(mean(log(x), varargin{:}));
end

function m = harmmean(x, varargin)
if any(x(:) < 0)
    error('Abaco:domain', '`harmmean` needs values that are not negative');
end
m = 1 ./ mean(1 ./ x, varargin{:});
end

function t = islocalmax(x, dim)
if nargin < 2
    dim = lib_dim(x);
end
t = lib_local_max(x, dim);
end

function t = islocalmin(x, dim)
if nargin < 2
    dim = lib_dim(x);
end
t = lib_local_max(-x, dim);
end

function t = lib_local_max(x, dim)
if dim == 2
    x = x';
end
t = false(size(x));
n = size(x, 1);
for j = 1:size(x, 2)
    k = 2;
    while k < n
        last = k;
        while last < n && x(last + 1, j) == x(k, j)
            last = last + 1;
        end
        % the middle of a flat top stands for all of it
        if last < n && x(k, j) > x(k - 1, j) && x(last, j) > x(last + 1, j)
            t(floor((k + last) / 2), j) = true;
        end
        k = last + 1;
    end
end
if dim == 2
    t = t';
end
end

function t = ismissing(x, marks)
if iscell(x)
    t = false(size(x));
    for k = 1:numel(x)
        t(k) = ischar(x{k}) && isempty(x{k});
        if nargin > 1
            t(k) = any(strcmp(x{k}, marks));
        end
    end
elseif ischar(x)
    t = isspace(x);
elseif islogical(x)
    t = false(size(x));
elseif nargin > 1
    t = false(size(x));
    for m = reshape(marks, 1, [])
        if isnan(m)
            t = t | isnan(x);
        else
            t = t | x == m;
        end
    end
else
    t = isnan(x);
end
end

function [t, low, high, center] = isoutlier(x, method, dim)
if nargin < 2
    method = 'median';
elseif ~ischar(method)
    dim = method;
    method = 'median';
end
if ~exist('dim', 'var')
    dim = lib_dim(x);
end
switch lower(method)
    case 'median'
        center = median(x, dim, 'omitnan');
        % 1.4826 makes the median deviation of a normal sample its standard deviation
        spread = -1 / (sqrt(2) * erfcinv(3 / 2)) * median(abs(x - center), dim, 'omitnan');
        low = center - 3 * spread;
        high = center + 3 * spread;
    case 'mean'
        center = mean(x, dim, 'omitnan');
        spread = std(x, 0, dim, 'omitnan');
        low = center - 3 * spread;
        high = center + 3 * spread;
    case 'quartiles'
        q1 = quantile(x, 0.25, dim);
        q3 = quantile(x, 0.75, dim);
        center = median(x, dim, 'omitnan');
        low = q1 - 1.5 * (q3 - q1);
        high = q3 + 1.5 * (q3 - q1);
    otherwise
        error('Abaco:argument', '`isoutlier` knows ''median'', ''mean'' and ''quartiles''');
end
t = x < low | x > high;
end

function r = issortedrows(a)
r = isequal(a, sortrows(a));
end

function [m, at] = maxk(x, k, dim)
if nargin < 3
    dim = lib_dim(x);
end
[m, at] = lib_first(x, k, dim, 'descend');
end

function [m, at] = mink(x, k, dim)
if nargin < 3
    dim = lib_dim(x);
end
[m, at] = lib_first(x, k, dim, 'ascend');
end

function [m, at] = lib_first(x, k, dim, order)
if ~isscalar(k) || k ~= fix(k) || k < 0
    error('Abaco:domain', 'the number of elements must be a whole number that is not negative');
end
% NaN goes last whatever the order
key = x;
if strcmp(order, 'descend')
    key(isnan(x)) = -Inf;
else
    key(isnan(x)) = Inf;
end
[~, at] = sort(key, dim, order);
k = min(k, size(x, dim));
if dim == 1
    at = at(1:k, :);
    m = zeros(k, size(x, 2));
    for j = 1:size(x, 2)
        m(:, j) = x(at(:, j), j);
    end
else
    at = at(:, 1:k);
    m = zeros(size(x, 1), k);
    for i = 1:size(x, 1)
        m(i, :) = x(i, at(i, :));
    end
end
end

function m = moment(x, order, dim)
if nargin < 3
    dim = lib_dim(x);
end
m = mean((x - mean(x, dim)) .^ order, dim);
end

function [m, at] = nanmax(x, varargin)
[m, at] = max(x, varargin{:});
end

function m = nanmean(x, varargin)
m = mean(x, varargin{:}, 'omitnan');
end

function m = nanmedian(x, varargin)
m = median(x, varargin{:}, 'omitnan');
end

function [m, at] = nanmin(x, varargin)
[m, at] = min(x, varargin{:});
end

function m = nanstd(x, varargin)
m = std(x, varargin{:}, 'omitnan');
end

function m = nansum(x, varargin)
m = sum(x, varargin{:}, 'omitnan');
end

function m = nanvar(x, varargin)
m = var(x, varargin{:}, 'omitnan');
end

function [y, c, s] = normalize(x, varargin)
dim = lib_dim(x);
if ~isempty(varargin) && ~ischar(varargin{1})
    dim = varargin{1};
    varargin(1) = [];
end
method = 'zscore';
if ~isempty(varargin)
    method = lower(varargin{1});
    varargin(1) = [];
end
opt = [];
if ~isempty(varargin)
    opt = varargin{1};
end
if numel(varargin) > 1
    error('Abaco:argument', '`normalize` takes one method and its option here');
end
c = 0;
s = 1;
switch method
    case 'zscore'
        if isempty(opt) || strcmpi(opt, 'std')
            c = mean(x, dim, 'omitnan');
            s = std(x, 0, dim, 'omitnan');
        elseif strcmpi(opt, 'robust')
            c = median(x, dim, 'omitnan');
            s = median(abs(x - c), dim, 'omitnan');
        else
            error('Abaco:argument', '`normalize` with ''zscore'' knows ''std'' and ''robust''');
        end
        s(s == 0) = 1;
    case 'norm'
        if isempty(opt)
            opt = 2;
        end
        s = vecnorm(x, opt, dim);
    case 'range'
        if isempty(opt)
            opt = [0 1];
        end
        low = min(x, [], dim);
        s = (max(x, [], dim) - low) / (opt(2) - opt(1));
        s(s == 0) = 1;
        c = low - opt(1) * s;
    case 'center'
        if isempty(opt) || strcmpi(opt, 'mean')
            c = mean(x, dim, 'omitnan');
        elseif strcmpi(opt, 'median')
            c = median(x, dim, 'omitnan');
        elseif isnumeric(opt)
            c = opt;
        else
            error('Abaco:argument', '`normalize` with ''center'' knows ''mean'', ''median'' or a number');
        end
    case 'scale'
        if isempty(opt) || strcmpi(opt, 'std')
            s = std(x, 0, dim, 'omitnan');
        elseif strcmpi(opt, 'mad')
            s = median(abs(x - median(x, dim, 'omitnan')), dim, 'omitnan');
        elseif strcmpi(opt, 'first')
            if dim == 1
                s = x(1, :);
            else
                s = x(:, 1);
            end
        elseif isnumeric(opt)
            s = opt;
        else
            error('Abaco:argument', '`normalize` with ''scale'' knows ''std'', ''mad'', ''first'' or a number');
        end
    otherwise
        error('Abaco:argument', '`normalize` does not know the method ''%s''', method);
end
y = (x - c) ./ s;
end

function [y, gone] = rmmissing(x, dim)
gone = ismissing(x);
if isvector(x)
    y = x(~gone);
    return
end
if nargin < 2
    dim = 1;
end
if dim == 1
    gone = any(gone, 2);
    y = x(~gone, :);
else
    gone = any(gone, 1);
    y = x(:, ~gone);
end
end

function [y, out] = rmoutliers(x, varargin)
out = isoutlier(x, varargin{:});
if isvector(x)
    y = x(~out);
else
    out = any(out, 2);
    y = x(~out, :);
end
end

function x = standardizeMissing(x, marks)
x(ismissing(x, marks)) = NaN;
end

function [b, at] = topkrows(a, k, col, order)
if nargin < 3
    col = 1:size(a, 2);
end
if nargin < 4
    order = 'descend';
end
if strcmpi(order, 'descend')
    col = -abs(col);
end
[b, at] = sortrows(a, col);
k = min(k, size(a, 1));
b = b(1:k, :);
at = at(1:k);
end

function m = trimmean(x, percent, dim)
if nargin < 3
    dim = lib_dim(x);
end
if ~isscalar(percent) || percent < 0 || percent >= 100
    error('Abaco:domain', '`trimmean` needs a percentage from 0 to less than 100');
end
n = size(x, dim);
% half a value more is dropped at each end only when it rounds to a whole one
k = n * percent / 200;
k0 = round(k - eps(n));
x = sort(x, dim);
if dim == 1
    m = mean(x(k0 + 1:n - k0, :), 1);
else
    m = mean(x(:, k0 + 1:n - k0), 2);
end
end

function [u, at, back] = uniquetol(x, tol)
if nargin < 2
    tol = 1e-12;
end
row = size(x, 1) == 1;
[s, order] = sort(x(:));
tol = tol * max([abs(s(isfinite(s))); 0]);
u = [];
at = [];
back = zeros(numel(s), 1);
for k = 1:numel(s)
    if isempty(u) || ~(s(k) - u(end) <= tol)
        u(end + 1, 1) = s(k);
        at(end + 1, 1) = order(k);
    end
    back(order(k)) = numel(u);
end
if row
    u = u';
end
end

function [c, lags] = xcov(x, y, varargin)
if nargin < 2
    [c, lags] = xcorr(x - mean(x));
elseif ischar(y) || isscalar(y)
    [c, lags] = xcorr(x - mean(x), y, varargin{:});
else
    [c, lags] = xcorr(x - mean(x), y - mean(y), varargin{:});
end
end
