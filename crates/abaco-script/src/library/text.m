% SPDX-License-Identifier: MIT OR Apache-2.0
% Text functions. Text may also be a cell array of texts.

function lib_need_text(name, s)
if ~(ischar(s) || iscellstr(s))
    error('Abaco:type', '`%s` needs text, got %s', name, class(s));
end
end

function s = base2dec(t, b)
if iscell(t)
    s = zeros(numel(t), 1);
    for k = 1:numel(t)
        s(k) = base2dec(t{k}, b);
    end
    return
end
lib_need_text('base2dec', t);
if ~isscalar(b) || b ~= fix(b) || b < 2 || b > 36
    error('Abaco:domain', '`base2dec` needs a base from 2 to 36');
end
t = upper(strtrim(t));
s = 0;
if isempty(t)
    s = NaN;
end
for k = 1:length(t)
    d = double(t(k)) - 48;
    if d > 9
        d = d - 7;
        if d < 10
            d = -1;
        end
    end
    if d < 0 || d >= b
        s = NaN;
        return
    end
    s = s * b + d;
end
end

function c = compose(fmt, varargin)
if nargin == 1
    c = {sprintf(fmt)};
    return
end
a = [varargin{:}];
c = cell(size(a, 1), 1);
for k = 1:size(a, 1)
    if iscell(a)
        row = a(k, :);
        c{k} = sprintf(fmt, row{:});
    else
        c{k} = sprintf(fmt, a(k, :));
    end
end
end

function n = count(s, pat, varargin)
fold = lib_ignore_case('count', varargin);
if iscell(s)
    n = zeros(size(s));
    for k = 1:numel(s)
        n(k) = count(s{k}, pat, 'IgnoreCase', fold);
    end
    return
end
lib_need_text('count', s);
if ~iscell(pat)
    pat = {pat};
end
if fold
    s = lower(s);
    pat = lower(pat);
end
n = 0;
for k = 1:numel(pat)
    if isempty(pat{k})
        error('Abaco:domain', '`count` needs a pattern that is not empty');
    end
    % occurrences that overlap count once, as in a replacement
    n = n + (length(s) - length(strrep(s, pat{k}, ''))) / length(pat{k});
end
end

function fold = lib_ignore_case(name, args)
fold = false;
if isempty(args)
    return
end
if numel(args) ~= 2 || ~strcmpi(args{1}, 'IgnoreCase')
    error('Abaco:argument', '`%s` takes no option but ''IgnoreCase''', name);
end
fold = logical(args{2});
end

function s = dec2base(d, b, len)
if nargin < 3
    len = 0;
end
if ~isscalar(b) || b ~= fix(b) || b < 2 || b > 36
    error('Abaco:domain', '`dec2base` needs a base from 2 to 36');
end
if ~isscalar(d)
    s = cell(numel(d), 1);
    for k = 1:numel(d)
        s{k} = dec2base(d(k), b, len);
    end
    return
end
if ~(d >= 0 && d == fix(d) && d <= flintmax)
    error('Abaco:domain', '`dec2base` needs a whole number from 0 to flintmax');
end
symbols = '0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ';
s = '';
while d > 0
    s = [symbols(mod(d, b) + 1) s];
    d = floor(d / b);
end
s = [repmat('0', 1, max(len, 1) - length(s)) s];
end

function [a, b] = lib_find_between(name, s, from, to)
% the start and end of each piece of `s` between the two marks
a = [];
b = [];
if ischar(from)
    if isempty(from) || isempty(to)
        error('Abaco:domain', '`%s` needs marks that are not empty', name);
    end
    k = 1;
    n = length(s);
    while k <= n
        p = strfind(s(k:n), from);
        if isempty(p)
            return
        end
        start = k + p(1) - 1 + length(from);
        q = strfind(s(start:n), to);
        if isempty(q)
            return
        end
        a(end + 1) = start;
        b(end + 1) = start + q(1) - 2;
        k = start + q(1) - 1 + length(to);
    end
else
    a = from + 1;
    b = to - 1;
    if from < 0 || to > length(s) + 1 || b < a - 1
        error('Abaco:index', '`%s`: the positions are outside the text', name);
    end
end
end

function [a, b] = lib_edges(name, s, from, to, args)
% as above, with the 'Boundaries' option
inclusive = ~ischar(from);
if ~isempty(args)
    if numel(args) ~= 2 || ~strcmpi(args{1}, 'Boundaries') || ~any(strcmpi(args{2}, {'inclusive', 'exclusive'}))
        error('Abaco:argument', '`%s`: the only option is ''Boundaries'', ''inclusive'' or ''exclusive''', name);
    end
    inclusive = strcmpi(args{2}, 'inclusive');
end
[a, b] = lib_find_between(name, s, from, to);
if inclusive
    if ischar(from)
        a = a - length(from);
        b = b + length(to);
    else
        a = a - 1;
        b = b + 1;
    end
end
if any(a < 1 & b >= a) || any(b > length(s))
    error('Abaco:index', '`%s`: the positions are outside the text', name);
end
end

function c = extractBetween(s, from, to, varargin)
lib_need_text('extractBetween', s);
if iscell(s)
    c = cell(numel(s), 1);
    for k = 1:numel(s)
        one = extractBetween(s{k}, from, to, varargin{:});
        if numel(one) ~= 1
            error('Abaco:size', '`extractBetween`: every text of a cell needs exactly one match');
        end
        c{k} = one{1};
    end
    return
end
[a, b] = lib_edges('extractBetween', s, from, to, varargin);
c = cell(numel(a), 1);
for k = 1:numel(a)
    c{k} = s(a(k):b(k));
end
end

function t = eraseBetween(s, from, to, varargin)
t = lib_change_between('eraseBetween', s, from, to, '', varargin);
end

function t = replaceBetween(s, from, to, new, varargin)
t = lib_change_between('replaceBetween', s, from, to, new, varargin);
end

function t = lib_change_between(name, s, from, to, new, args)
lib_need_text(name, s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = lib_change_between(name, s{k}, from, to, new, args);
    end
    return
end
[a, b] = lib_edges(name, s, from, to, args);
t = s;
for k = numel(a):-1:1
    t = [t(1:a(k) - 1) new t(b(k) + 1:end)];
end
end

function t = extractAfter(s, pat)
lib_need_text('extractAfter', s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = extractAfter(s{k}, pat);
    end
    return
end
if ischar(pat)
    p = strfind(s, pat);
    if isempty(p)
        t = '';
        return
    end
    pat = p(1) + length(pat) - 1;
elseif pat < 1 || pat > length(s)
    error('Abaco:index', '`extractAfter`: position %g is outside the text', pat);
end
t = s(pat + 1:end);
end

function t = extractBefore(s, pat)
lib_need_text('extractBefore', s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = extractBefore(s{k}, pat);
    end
    return
end
if ischar(pat)
    p = strfind(s, pat);
    if isempty(p)
        t = '';
        return
    end
    pat = p(1);
elseif pat < 1 || pat > length(s) + 1
    error('Abaco:index', '`extractBefore`: position %g is outside the text', pat);
end
t = s(1:pat - 1);
end

function t = insertAfter(s, at, new)
t = lib_insert('insertAfter', s, at, new, true);
end

function t = insertBefore(s, at, new)
t = lib_insert('insertBefore', s, at, new, false);
end

function t = lib_insert(name, s, at, new, after)
lib_need_text(name, s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = lib_insert(name, s{k}, at, new, after);
    end
    return
end
if ischar(at)
    if isempty(at)
        error('Abaco:domain', '`%s` needs a mark that is not empty', name);
    end
    if after
        t = strrep(s, at, [at new]);
    else
        t = strrep(s, at, [new at]);
    end
    return
end
if at < 1 || at > length(s)
    error('Abaco:index', '`%s`: position %g is outside the text', name, at);
end
if after
    at = at + 1;
end
t = [s(1:at - 1) new s(at:end)];
end

function r = isstring(x)
% there is one kind of text, and its class is char
r = false;
end

function r = isstrprop(s, kind)
if iscell(s)
    r = cell(size(s));
    for k = 1:numel(s)
        r{k} = isstrprop(s{k}, kind);
    end
    return
end
switch lower(kind)
    case 'alpha'
        r = isletter(s);
    case 'alphanum'
        r = isletter(s) | isdigit(s);
    case 'digit'
        r = isdigit(s);
    case 'lower'
        r = islower(s);
    case 'upper'
        r = isupper(s);
    case 'wspace'
        r = isspace(s);
    case 'xdigit'
        d = double(s);
        r = isdigit(s) | (d >= 65 & d <= 70) | (d >= 97 & d <= 102);
    case 'punct'
        d = double(s);
        r = d > 32 & d < 127 & ~isletter(s) & ~isdigit(s);
    case 'cntrl'
        d = double(s);
        r = d < 32 | d == 127;
    otherwise
        error('Abaco:argument', '`isstrprop` does not know the kind ''%s''', kind);
end
end

function t = join(c, sep)
if nargin < 2
    sep = ' ';
end
if ~iscell(c)
    t = c;
    return
end
if size(c, 1) > 1 && size(c, 2) > 1
    t = cell(size(c, 1), 1);
    for k = 1:size(c, 1)
        t{k} = strjoin(c(k, :), sep);
    end
else
    t = {strjoin(reshape(c, 1, []), sep)};
end
end

function c = newline()
c = char(10);
end

function t = pad(s, varargin)
lib_need_text('pad', s);
n = -1;
side = 'right';
fill = ' ';
seen = false;
for k = 1:numel(varargin)
    a = varargin{k};
    if ~ischar(a)
        n = a;
    elseif any(strcmpi(a, {'left', 'right', 'both'})) && ~seen
        side = lower(a);
        seen = true;
    elseif length(a) == 1
        fill = a;
    else
        error('Abaco:argument', '`pad` takes a width, a side (left, right or both) and one character');
    end
end
if iscell(s)
    if n < 0
        n = max([0, strlength(reshape(s, 1, []))]);
    end
    t = s;
    for k = 1:numel(s)
        t{k} = pad(s{k}, n, side, fill);
    end
    return
end
gap = n - length(s);
t = s;
if gap <= 0
    return
end
switch side
    case 'right'
        t = [s repmat(fill, 1, gap)];
    case 'left'
        t = [repmat(fill, 1, gap) s];
    case 'both'
        t = [repmat(fill, 1, floor(gap / 2)) s repmat(fill, 1, ceil(gap / 2))];
end
end

function t = regexptranslate(op, s)
switch lower(op)
    case 'escape'
        special = '\^$.|?*+()[]{}';
    case 'wildcard'
        special = '\^$.|+()[]{}';
    otherwise
        error('Abaco:argument', '`regexptranslate` knows ''escape'' and ''wildcard''');
end
t = '';
for k = 1:length(s)
    c = s(k);
    if any(special == c)
        t = [t '\' c];
    elseif c == '*'
        t = [t '.*'];
    elseif c == '?'
        t = [t '.'];
    else
        t = [t c];
    end
end
end

function t = replace(s, old, new)
lib_need_text('replace', s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = replace(s{k}, old, new);
    end
    return
end
if ~iscell(old)
    old = {old};
end
if ~iscell(new)
    new = repmat({new}, size(old));
end
if numel(old) ~= numel(new)
    error('Abaco:size', '`replace` needs one new text, or one for each old text');
end
if numel(old) == 1
    t = strrep(s, old{1}, new{1});
    return
end
% all at once, the longest first, so a replacement is never replaced again
[~, order] = sort(strlength(reshape(old, 1, [])), 'descend');
t = '';
k = 1;
while k <= length(s)
    hit = false;
    for j = order
        w = old{j};
        if ~isempty(w) && k + length(w) - 1 <= length(s) && strcmp(s(k:k + length(w) - 1), w)
            t = [t new{j}];
            k = k + length(w);
            hit = true;
            break
        end
    end
    if ~hit
        t = [t s(k)];
        k = k + 1;
    end
end
end

function t = reverse(s)
lib_need_text('reverse', s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = reverse(s{k});
    end
    return
end
t = s(end:-1:1);
end

function c = split(s, sep)
lib_need_text('split', s);
if iscell(s)
    if numel(s) ~= 1
        error('Abaco:size', '`split` takes one text here; split the texts of a cell one by one');
    end
    s = s{1};
end
if nargin < 2
    % white space next to white space counts as one separator; the ends give empty pieces
    c = regexp(s, '\s+', 'split')';
else
    if ~iscell(sep)
        sep = {sep};
    end
    pattern = '';
    [~, order] = sort(strlength(reshape(sep, 1, [])), 'descend');
    for j = order
        if ~isempty(pattern)
            pattern = [pattern '|'];
        end
        pattern = [pattern regexptranslate('escape', sep{j})];
    end
    c = regexp(s, pattern, 'split')';
end
end

function c = splitlines(s)
lib_need_text('splitlines', s);
c = regexp(s, '\r\n|\n|\r', 'split')';
end

function t = strip(s, varargin)
lib_need_text('strip', s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = strip(s{k}, varargin{:});
    end
    return
end
side = 'both';
drop = '';
for k = 1:numel(varargin)
    a = varargin{k};
    if any(strcmpi(a, {'left', 'right', 'both'}))
        side = lower(a);
    elseif length(a) == 1
        drop = a;
    else
        error('Abaco:argument', '`strip` takes a side (left, right or both) and one character');
    end
end
if isempty(drop)
    keep = find(~isspace(s));
else
    keep = find(s ~= drop);
end
if isempty(keep)
    t = '';
    return
end
a = 1;
b = length(s);
if ~strcmp(side, 'right')
    a = keep(1);
end
if ~strcmp(side, 'left')
    b = keep(end);
end
t = s(a:b);
end

function t = strjust(s, side)
if nargin < 2
    side = 'right';
end
lib_need_text('strjust', s);
if iscell(s)
    t = s;
    for k = 1:numel(s)
        t{k} = strjust(s{k}, side);
    end
    return
end
body = strtrim(s);
gap = length(s) - length(body);
switch lower(side)
    case 'right'
        left = gap;
    case 'left'
        left = 0;
    case 'center'
        left = floor(gap / 2);
    otherwise
        error('Abaco:argument', '`strjust` knows left, right and center');
end
t = [repmat(' ', 1, left) body repmat(' ', 1, gap - left)];
end

function n = strlength(s)
lib_need_text('strlength', s);
if iscell(s)
    n = zeros(size(s));
    for k = 1:numel(s)
        n(k) = length(s{k});
    end
else
    n = length(s);
end
end

function t = string(x)
% text stays text; a number or a logical becomes one, and arrays become cells of them
if ischar(x) || iscellstr(x)
    t = x;
elseif isscalar(x) && islogical(x)
    if x
        t = 'true';
    else
        t = 'false';
    end
elseif isscalar(x) && isnumeric(x)
    t = num2str(x);
elseif iscell(x) || isnumeric(x) || islogical(x)
    t = cell(size(x));
    for k = 1:numel(x)
        if iscell(x)
            t{k} = string(x{k});
        else
            t{k} = string(x(k));
        end
    end
else
    error('Abaco:type', '`string` cannot turn a %s into text', class(x));
end
end
