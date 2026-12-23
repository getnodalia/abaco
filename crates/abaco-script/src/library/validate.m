% SPDX-License-Identifier: MIT OR Apache-2.0
% Checks on arguments, and structs.

function mustBeFinite(x)
lib_must(all(isfinite(x(:))), 'the value must be finite');
end

function mustBeInteger(x)
lib_must(all(isfinite(x(:)) & x(:) == fix(x(:))), 'the value must be a whole number');
end

function mustBeMember(x, s)
lib_must(all(reshape(ismember(x, s), 1, [])), 'the value must be one of those allowed');
end

function mustBeNonempty(x)
lib_must(~isempty(x), 'the value must not be empty');
end

function mustBeNonnegative(x)
lib_must(all(x(:) >= 0), 'the value must not be negative');
end

function mustBeNumeric(x)
lib_must(isnumeric(x), 'the value must be a number or an array of numbers');
end

function mustBePositive(x)
lib_must(all(x(:) > 0), 'the value must be positive');
end

function lib_must(ok, message)
if ~ok
    error('Abaco:validation', message);
end
end

function s = orderfields(s)
names = sort(fieldnames(s));
t = struct();
for k = 1:numel(names)
    t.(names{k}) = s.(names{k});
end
s = t;
end

function validateattributes(a, classes, attributes, varargin)
name = 'the input';
for k = 1:numel(varargin)
    if ischar(varargin{k}) && ~isempty(varargin{k})
        name = varargin{k};
    end
end
if ~isempty(classes)
    ok = false;
    for k = 1:numel(classes)
        c = classes{k};
        ok = ok || isa(a, c) || (strcmp(c, 'numeric') && isnumeric(a)) || (strcmp(c, 'float') && isfloat(a));
    end
    if ~ok
        error('Abaco:validation', 'expected %s to be of class %s, but it is %s', name, strjoin(classes, ' or '), class(a));
    end
end
k = 1;
while k <= numel(attributes)
    want = attributes{k};
    limit = [];
    if any(strcmp(want, {'>', '>=', '<', '<=', 'numel', 'size', 'ncols', 'nrows', 'ndims'}))
        if k == numel(attributes)
            error('Abaco:arity', '`validateattributes`: ''%s'' needs a value', want);
        end
        k = k + 1;
        limit = attributes{k};
    end
    switch want
        case 'scalar', ok = isscalar(a);
        case 'vector', ok = isvector(a);
        case 'row', ok = isrow(a);
        case 'column', ok = iscolumn(a);
        case '2d', ok = ndims(a) == 2;
        case 'square', ok = size(a, 1) == size(a, 2);
        case 'nonempty', ok = ~isempty(a);
        case 'real', ok = isreal(a);
        case 'finite', ok = all(isfinite(a(:)));
        case 'nonnan', ok = ~any(isnan(a(:)));
        case 'binary', ok = all(a(:) == 0 | a(:) == 1);
        case 'even', ok = all(mod(a(:), 2) == 0);
        case 'odd', ok = all(mod(a(:), 2) == 1);
        case 'integer', ok = all(isfinite(a(:)) & a(:) == fix(a(:)));
        case 'positive', ok = all(a(:) > 0);
        case 'nonnegative', ok = all(a(:) >= 0);
        case 'nonzero', ok = all(a(:) ~= 0);
        case 'increasing', ok = all(diff(a(:)) > 0);
        case 'decreasing', ok = all(diff(a(:)) < 0);
        case 'nondecreasing', ok = all(diff(a(:)) >= 0);
        case 'nonincreasing', ok = all(diff(a(:)) <= 0);
        case 'nonsparse', ok = ~issparse(a);
        case '>', ok = all(a(:) > limit);
        case '>=', ok = all(a(:) >= limit);
        case '<', ok = all(a(:) < limit);
        case '<=', ok = all(a(:) <= limit);
        case 'numel', ok = numel(a) == limit;
        case 'ncols', ok = size(a, 2) == limit;
        case 'nrows', ok = size(a, 1) == limit;
        case 'ndims', ok = ndims(a) == limit;
        case 'size'
            s = size(a);
            ok = numel(s) == numel(limit) && all(isnan(limit) | s == limit);
        otherwise
            error('Abaco:argument', '`validateattributes` does not know the attribute ''%s''', want);
    end
    if ~ok
        if isempty(limit)
            error('Abaco:validation', 'expected %s to be %s', name, want);
        else
            error('Abaco:validation', 'expected %s to be %s %s', name, want, mat2str(limit));
        end
    end
    k = k + 1;
end
end

function s = validatestring(s, options, varargin)
hit = find(strncmpi(s, options, length(s)));
if numel(hit) > 1
    % a full match wins, and so does the shortest of options that begin like it
    whole = find(strcmpi(s, options));
    if numel(whole) == 1
        hit = whole;
    else
        [~, k] = min(strlength(options(hit)));
        short = options{hit(k)};
        if all(strncmpi(short, options(hit), length(short)))
            hit = hit(k);
        end
    end
end
if numel(hit) ~= 1
    error('Abaco:validation', '''%s'' must be one of: %s', s, strjoin(options, ', '));
end
s = options{hit};
end
