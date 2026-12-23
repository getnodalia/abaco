% SPDX-License-Identifier: MIT OR Apache-2.0
% Dates as serial numbers (days since 0 January 0000) and as vectors [y m d h mi s].

function n = addtodate(n, q, field)
if q ~= fix(q)
    error('Abaco:domain', '`addtodate` adds whole quantities');
end
v = datevec(n);
switch lower(field)
    case 'year'
        v(1) = v(1) + q;
        v(3) = min(v(3), eomday(v(1), v(2)));
        n = datenum(v);
    case 'month'
        m = v(1) * 12 + v(2) - 1 + q;
        v(1) = floor(m / 12);
        v(2) = mod(m, 12) + 1;
        v(3) = min(v(3), eomday(v(1), v(2)));
        n = datenum(v);
    case 'day'
        n = n + q;
    case 'hour'
        n = n + q / 24;
    case 'minute'
        n = n + q / 1440;
    case 'second'
        n = n + q / 86400;
    case 'millisecond'
        n = n + q / 86400000;
    otherwise
        error('Abaco:argument', '`addtodate` does not know the unit ''%s''', field);
end
end

function s = date()
s = datestr(now, 1);
end

function n = datenum(y, m, d, h, mi, s)
if nargin == 2
    if ~ischar(m)
        error('Abaco:arity', '`datenum` needs a date vector, a text, or year, month and day');
    end
    n = datenum(datevec(y, m));
    return
end
if nargin == 1
    if ischar(y) || iscell(y)
        n = datenum(datevec(y));
        return
    end
    if size(y, 2) == 6
        n = datenum(y(:, 1), y(:, 2), y(:, 3), y(:, 4), y(:, 5), y(:, 6));
    elseif size(y, 2) == 3
        n = datenum(y(:, 1), y(:, 2), y(:, 3));
    else
        n = y;
    end
    return
end
if nargin < 4, h = 0; end
if nargin < 5, mi = 0; end
if nargin < 6, s = 0; end
% months outside 1 to 12 carry into the year, and days before the first count back
y = y + floor((m - 1) / 12);
m = mod(m - 1, 12) + 1;
before = [0 31 59 90 120 151 181 212 243 273 304 334];
leap = (mod(y, 4) == 0 & mod(y, 100) ~= 0) | mod(y, 400) == 0;
n = 365 * y + ceil(y / 4) - ceil(y / 100) + ceil(y / 400);
n = n + reshape(before(floor(m)), size(m)) + (leap & m > 2) + d;
n = n + (h + (mi + s / 60) / 60) / 24;
end

function varargout = datevec(n, fmt)
if ischar(n)
    if nargin > 1
        v = lib_parse_date_as(n, fmt);
    else
        v = lib_parse_date(n);
    end
elseif iscell(n)
    v = zeros(numel(n), 6);
    for k = 1:numel(n)
        if nargin > 1
            v(k, :) = lib_parse_date_as(n{k}, fmt);
        else
            v(k, :) = lib_parse_date(n{k});
        end
    end
else
    n = n(:);
    if any(~isfinite(n))
        error('Abaco:domain', '`datevec` needs finite dates');
    end
    % further out, one day more is the same number of years and the search below would not end
    if any(abs(n) > 1e8)
        error('Abaco:domain', '`datevec`: a serial date goes up to 100 million days either side of year 0');
    end
    % a serial date near today resolves about ten microseconds
    us = round((n - floor(n)) * 86400e6);
    day = floor(n) + (us >= 86400e6);
    us(us >= 86400e6) = 0;
    v = zeros(numel(n), 6);
    for k = 1:numel(n)
        [v(k, 1), v(k, 2), v(k, 3)] = lib_civil(day(k));
        sec = us(k) / 1e6;
        v(k, 4) = floor(sec / 3600);
        v(k, 5) = floor((sec - 3600 * v(k, 4)) / 60);
        v(k, 6) = (us(k) - 3600e6 * v(k, 4) - 60e6 * v(k, 5)) / 1e6;
    end
end
if nargout <= 1
    varargout = {v};
else
    varargout = cell(1, 6);
    for k = 1:6
        varargout{k} = v(:, k);
    end
end
end

function [y, m, d] = lib_civil(n)
% the year, month and day of a serial day, on the Gregorian calendar
y = floor((n - 1) / 365.2425);
while datenum(y + 1, 1, 1) <= n
    y = y + 1;
end
while datenum(y, 1, 1) > n
    y = y - 1;
end
m = 1;
while m < 12 && datenum(y, m + 1, 1) <= n
    m = m + 1;
end
d = n - datenum(y, m, 1) + 1;
end

function v = lib_month_number(name)
months = {'jan', 'feb', 'mar', 'apr', 'may', 'jun', 'jul', 'aug', 'sep', 'oct', 'nov', 'dec'};
v = find(strncmpi(months, name, 3));
if isempty(v) || length(name) < 3
    error('Abaco:date', '`%s` is not the name of a month', name);
end
v = v(1);
end

function v = lib_parse_date(s)
s = strtrim(s);
v = [];
t = regexp(s, '^(\d{4})[-/](\d{1,2})[-/](\d{1,2})(.*)$', 'tokens', 'once');
if ~isempty(t)
    v = [str2double(t{1}), str2double(t{2}), str2double(t{3})];
    rest = t{4};
end
if isempty(v)
    t = regexp(s, '^(\d{1,2})-([A-Za-z]{3,})-(\d{4})(.*)$', 'tokens', 'once');
    if ~isempty(t)
        v = [str2double(t{3}), lib_month_number(t{2}), str2double(t{1})];
        rest = t{4};
    end
end
if isempty(v)
    t = regexp(s, '^(\d{1,2})/(\d{1,2})/(\d{4})(.*)$', 'tokens', 'once');
    if ~isempty(t)
        v = [str2double(t{3}), str2double(t{1}), str2double(t{2})];
        rest = t{4};
    end
end
if isempty(v)
    t = regexp(s, '^([A-Za-z]{3,})[-. ]+(\d{1,2})[-, ]+(\d{4})(.*)$', 'tokens', 'once');
    if ~isempty(t)
        v = [str2double(t{3}), lib_month_number(t{1}), str2double(t{2})];
        rest = t{4};
    end
end
if isempty(v)
    error('Abaco:date', 'the date ''%s'' is not in a form that is recognised; give its format, as in datenum(text, ''dd/mm/yyyy'')', s);
end
v = [v, 0, 0, 0];
rest = strtrim(regexprep(rest, '^T', ''));
if ~isempty(rest)
    t = regexp(rest, '^(\d{1,2}):(\d{1,2})(:(\d{1,2}(\.\d+)?))?\s*([AaPp][Mm])?$', 'tokens', 'once');
    if isempty(t)
        error('Abaco:date', 'the time ''%s'' is not in a form that is recognised', rest);
    end
    v(4) = str2double(t{1});
    v(5) = str2double(t{2});
    last = regexp(rest, ':\d{1,2}:(\d{1,2}(\.\d+)?)', 'tokens', 'once');
    if ~isempty(last)
        v(6) = str2double(last{1});
    end
    v(4) = lib_half_day(v(4), rest);
end
lib_check_date(v, s);
end

function h = lib_half_day(h, s)
if ~isempty(regexp(s, '[Pp][Mm]\s*$', 'once'))
    if h < 12
        h = h + 12;
    end
elseif ~isempty(regexp(s, '[Aa][Mm]\s*$', 'once')) && h == 12
    h = 0;
end
end

function lib_check_date(v, s)
if v(2) < 1 || v(2) > 12 || v(3) < 1 || v(3) > eomday(v(1), v(2)) || v(4) > 24 || v(5) > 59 || v(6) >= 61
    error('Abaco:date', 'there is no date ''%s''', s);
end
end

function v = lib_parse_date_as(s, fmt)
% each token of the format reads its digits or letters from the text
now_v = clock;
v = [now_v(1), 1, 1, 0, 0, 0];
k = 1;
f = 1;
s = strtrim(s);
while f <= length(fmt)
    [tok, f] = lib_date_token(fmt, f);
    rest = s(min(k, length(s) + 1):end);
    switch tok
        case {'yyyy', 'yy', 'mm', 'dd', 'HH', 'MM', 'SS', 'FFF'}
            width = length(tok);
            got = regexp(rest, sprintf('^\\d{1,%d}', width), 'match', 'once');
            if isempty(got)
                error('Abaco:date', 'the date ''%s'' does not follow the format ''%s''', s, fmt);
            end
            x = str2double(got);
            switch tok
                case 'yyyy'
                    v(1) = x;
                case 'yy'
                    % the hundred years around this one
                    v(1) = x + 100 * round((now_v(1) - x) / 100);
                case 'mm'
                    v(2) = x;
                case 'dd'
                    v(3) = x;
                case 'HH'
                    v(4) = x;
                case 'MM'
                    v(5) = x;
                case 'SS'
                    v(6) = v(6) + x;
                case 'FFF'
                    v(6) = v(6) + x / 10 ^ length(got);
            end
            k = k + length(got);
        case {'mmm', 'mmmm', 'ddd', 'dddd'}
            got = regexp(rest, '^[A-Za-z]+', 'match', 'once');
            if isempty(got)
                error('Abaco:date', 'the date ''%s'' does not follow the format ''%s''', s, fmt);
            end
            if tok(1) == 'm'
                v(2) = lib_month_number(got);
            end
            k = k + length(got);
        case {'AM', 'PM'}
            v(4) = lib_half_day(v(4), rest(1:min(2, length(rest))));
            k = k + 2;
        otherwise
            if isempty(rest) || rest(1) ~= tok
                error('Abaco:date', 'the date ''%s'' does not follow the format ''%s''', s, fmt);
            end
            k = k + 1;
    end
end
lib_check_date(v, s);
end

function [tok, f] = lib_date_token(fmt, f)
tokens = {'yyyy', 'yy', 'mmmm', 'mmm', 'mm', 'dddd', 'ddd', 'dd', 'HH', 'MM', 'SS', 'FFF', 'AM', 'PM'};
for j = 1:numel(tokens)
    n = length(tokens{j});
    if f + n - 1 <= length(fmt) && strcmp(fmt(f:f + n - 1), tokens{j})
        tok = tokens{j};
        f = f + n;
        return
    end
end
tok = fmt(f);
f = f + 1;
end

function s = datestr(n, fmt)
if ischar(n) || iscell(n)
    n = datenum(n);
elseif size(n, 2) == 6 || (size(n, 2) == 3 && all(all(n(:, 1) < 10000)))
    n = datenum(n);
end
n = n(:);
if nargin < 2 || isempty(fmt)
    if all(n == floor(n))
        fmt = 1;
    else
        fmt = 0;
    end
end
if isnumeric(fmt)
    known = {'dd-mmm-yyyy HH:MM:SS', 'dd-mmm-yyyy', 'mm/dd/yy', 'mmm', '', 'mm', 'mm/dd', 'dd', 'ddd', '', 'yyyy', 'yy', 'mmmyy', 'HH:MM:SS', 'HH:MM:SS PM', 'HH:MM', 'HH:MM PM', '', '', 'dd/mm', 'dd/mm/yy', 'mmm.dd,yyyy HH:MM:SS', 'mmm.dd,yyyy', 'mm/dd/yyyy', 'dd/mm/yyyy', 'yy/mm/dd', 'yyyy/mm/dd', '', 'mmmyyyy', 'yyyy-mm-dd', 'yyyymmddTHHMMSS', 'yyyy-mm-dd HH:MM:SS'};
    if ~isscalar(fmt) || fmt ~= fix(fmt) || fmt < 0 || fmt > 31 || isempty(known{fmt + 1})
        error('Abaco:argument', '`datestr` has no format with that number; give it as text, such as ''yyyy-mm-dd''');
    end
    fmt = known{fmt + 1};
elseif ~ischar(fmt)
    error('Abaco:type', '`datestr` takes its format as text or a number');
end
if numel(n) ~= 1
    s = cell(numel(n), 1);
    for k = 1:numel(n)
        s{k} = datestr(n(k), fmt);
    end
    return
end
months = {'January', 'February', 'March', 'April', 'May', 'June', 'July', 'August', 'September', 'October', 'November', 'December'};
days = {'Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'};
% to the millisecond, so 11:59:59.9999 is noon
v = datevec(round(n * 86400000) / 86400000);
ms = round(v(6) * 1000);
half = ~isempty(strfind(fmt, 'AM')) || ~isempty(strfind(fmt, 'PM'));
s = '';
f = 1;
while f <= length(fmt)
    [tok, f] = lib_date_token(fmt, f);
    switch tok
        case 'yyyy'
            tok = sprintf('%04d', v(1));
        case 'yy'
            tok = sprintf('%02d', mod(v(1), 100));
        case 'mmmm'
            tok = months{v(2)};
        case 'mmm'
            tok = months{v(2)}(1:3);
        case 'mm'
            tok = sprintf('%02d', v(2));
        case 'dddd'
            tok = days{weekday(n)};
        case 'ddd'
            tok = days{weekday(n)}(1:3);
        case 'dd'
            tok = sprintf('%02d', v(3));
        case 'HH'
            if half
                tok = sprintf('%2d', mod(v(4) - 1, 12) + 1);
            else
                tok = sprintf('%02d', v(4));
            end
        case 'MM'
            tok = sprintf('%02d', v(5));
        case 'SS'
            tok = sprintf('%02d', floor(ms / 1000));
        case 'FFF'
            tok = sprintf('%03d', mod(ms, 1000));
        case {'AM', 'PM'}
            if v(4) >= 12
                tok = 'PM';
            else
                tok = 'AM';
            end
    end
    s = [s tok];
end
end

function d = eomday(y, m)
if any(m(:) < 1 | m(:) > 12 | m(:) ~= fix(m(:)))
    error('Abaco:domain', '`eomday` needs months from 1 to 12');
end
len = [31 28 31 30 31 30 31 31 30 31 30 31];
leap = (mod(y, 4) == 0 & mod(y, 100) ~= 0) | mod(y, 400) == 0;
d = reshape(len(m), size(m)) + (m == 2 & leap);
end

function s = etime(t1, t0)
% the seconds from t0 to t1, both as `clock` gives them
s = 86400 * (datenum(t1(1), t1(2), t1(3)) - datenum(t0(1), t0(2), t0(3)));
s = s + 3600 * (t1(4) - t0(4)) + 60 * (t1(5) - t0(5)) + t1(6) - t0(6);
end

function [n, name] = weekday(d, long)
if ischar(d) || iscell(d)
    d = datenum(d);
end
n = mod(floor(d) - 2, 7) + 1;
names = {'Sunday', 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday'};
if nargout > 1
    if ~isscalar(n)
        error('Abaco:size', '`weekday` names one day at a time');
    end
    name = names{n};
    if nargin < 2 || ~strcmpi(long, 'long')
        name = name(1:3);
    end
end
end
