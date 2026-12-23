% SPDX-License-Identifier: MIT OR Apache-2.0
% Calculations over the variables and the groups of rows of a table.

function o = lib_table_options(name, args, known)
% 'Name', value pairs as a struct with every known name; those not given are [].
o = struct();
for k = 1:numel(known)
    o.(known{k}) = [];
end
if mod(numel(args), 2) ~= 0
    error('Abaco:arity', '`%s`: the options go in pairs, a name and a value', name);
end
for k = 1:2:numel(args)
    at = [];
    if ischar(args{k})
        at = find(strcmpi(args{k}, known));
    end
    if isempty(at)
        error('Abaco:arity', '`%s`: the options are %s', name, strjoin(known, ', '));
    end
    o.(known{at}) = args{k + 1};
end
end

function lib_need_table(name, t)
if ~istable(t)
    error('Abaco:type', '`%s` needs a table', name);
end
end

function names = lib_table_vars(t, v)
% The names of the variables that v chooses.
p = t(:, v);
names = p.Properties.VariableNames;
end

function s = lib_fun_name(f, k)
s = func2str(f);
if s(1) == '@'
    s = s(2:end);
end
if ~isvarname(s)
    s = 'Fun';
    if k > 0
        s = sprintf('fun%d', k);
    end
end
end

function v = lib_stack_rows(name, parts)
% The results of the groups, one above the other.
v = parts{1};
if ischar(v)
    v = parts;
    return
end
w = size(v, 2);
for k = 2:numel(parts)
    if ischar(parts{k}) || size(parts{k}, 2) ~= w
        error('Abaco:size', '`%s`: the function gives results of different widths', name);
    end
end
v = vertcat(parts{:});
end

function out = varfun(f, t, varargin)
lib_need_table('varfun', t);
o = lib_table_options('varfun', varargin, {'InputVariables', 'GroupingVariables', 'OutputFormat'});
grouped = ~isempty(o.GroupingVariables);
by = {};
if grouped
    by = lib_table_vars(t, o.GroupingVariables);
end
if isempty(o.InputVariables)
    vars = setdiff(t.Properties.VariableNames, by, 'stable');
elseif isa(o.InputVariables, 'function_handle')
    vars = {};
    for n = t.Properties.VariableNames
        if o.InputVariables(t.(n{1}))
            vars{end + 1} = n{1};
        end
    end
else
    vars = lib_table_vars(t, o.InputVariables);
end
form = 'table';
if ~isempty(o.OutputFormat)
    form = validatestring(o.OutputFormat, {'table', 'uniform', 'cell'});
end
if grouped
    [order, from, to, keys] = lib_groups(t(:, by), false);
else
    order = (1:height(t))';
    from = 1;
    to = height(t);
end
c = cell(numel(from), numel(vars));
for j = 1:numel(vars)
    x = t.(vars{j});
    for k = 1:numel(from)
        c{k, j} = f(x(order(from(k):to(k)), :));
    end
end
if strcmp(form, 'cell')
    out = c;
    return
end
if strcmp(form, 'uniform')
    for k = 1:numel(c)
        if numel(c{k}) ~= 1 || iscell(c{k})
            error('Abaco:size', '`varfun`: with ''uniform'' the function must give one number');
        end
    end
    out = cell2mat(c);
    return
end
name = lib_fun_name(f, 0);
if grouped
    [out, rows] = lib_group_rows('varfun', keys, to - from + 1, c);
else
    out = table();
end
for j = 1:numel(vars)
    if isempty(from)
        out.([name '_' vars{j}]) = zeros(0, 1);
    else
        out.([name '_' vars{j}]) = lib_stack_rows('varfun', c(:, j));
    end
end
end

function [out, rows] = lib_group_rows(name, keys, count, c)
% The keys and sizes of the groups, repeated when a group gives several rows.
rows = ones(numel(count), 1);
for k = 1:size(c, 1)
    if size(c, 2) > 0 && ~ischar(c{k, 1})
        rows(k) = size(c{k, 1}, 1);
    end
end
at = repelem((1:numel(count))', rows);
out = keys(at, :);
out.GroupCount = reshape(count(at), [], 1);
end

function out = rowfun(f, t, varargin)
lib_need_table('rowfun', t);
o = lib_table_options('rowfun', varargin, {'InputVariables', 'GroupingVariables', ...
    'OutputFormat', 'OutputVariableNames', 'NumOutputs', 'SeparateInputs', 'ExtractCellContents'});
grouped = ~isempty(o.GroupingVariables);
by = {};
if grouped
    by = lib_table_vars(t, o.GroupingVariables);
end
if isempty(o.InputVariables)
    vars = setdiff(t.Properties.VariableNames, by, 'stable');
else
    vars = lib_table_vars(t, o.InputVariables);
end
names = o.OutputVariableNames;
if ischar(names)
    names = {names};
end
n = max(1, numel(names));
if ~isempty(o.NumOutputs)
    n = o.NumOutputs;
end
form = 'table';
if ~isempty(o.OutputFormat)
    form = validatestring(o.OutputFormat, {'table', 'uniform', 'cell'});
end
apart = isempty(o.SeparateInputs) || o.SeparateInputs;
open = ~isempty(o.ExtractCellContents) && o.ExtractCellContents;
if grouped
    [order, from, to, keys] = lib_groups(t(:, by), false);
else
    order = (1:height(t))';
    from = order;
    to = order;
end
data = cell(1, numel(vars));
for j = 1:numel(vars)
    data{j} = t.(vars{j});
end
c = cell(numel(from), n);
for k = 1:numel(from)
    at = order(from(k):to(k));
    args = cell(1, numel(vars));
    for j = 1:numel(vars)
        x = data{j};
        if open && iscell(x) && numel(at) == 1
            args{j} = x{at};
        else
            args{j} = x(at, :);
        end
    end
    if ~apart
        args = {horzcat(args{:})};
    end
    if n == 0
        f(args{:});
    else
        [c{k, 1:n}] = f(args{:});
    end
end
if strcmp(form, 'cell')
    out = c;
    return
end
if strcmp(form, 'uniform')
    for k = 1:numel(c)
        if numel(c{k}) ~= 1 || iscell(c{k})
            error('Abaco:size', '`rowfun`: with ''uniform'' the function must give one number');
        end
    end
    out = cell2mat(c);
    return
end
if grouped
    out = lib_group_rows('rowfun', keys, to - from + 1, c);
else
    out = table();
end
for j = 1:n
    name = sprintf('Var%d', j);
    if ~isempty(names)
        name = names{j};
    elseif grouped
        name = sprintf('Var%d', j + numel(by) + 1);
    end
    if isempty(from)
        out.(name) = zeros(0, 1);
    else
        out.(name) = lib_stack_rows('rowfun', c(:, j));
    end
end
if ~grouped && ~isempty(t.Properties.RowNames) && height(out) == height(t)
    out.Properties.RowNames = t.Properties.RowNames;
end
end

function g = groupsummary(t, by, method, vars, varargin)
lib_need_table('groupsummary', t);
if nargin < 2
    error('Abaco:arity', '`groupsummary` needs a table and its grouping variables');
end
o = struct('IncludeMissingGroups', []);
if nargin == 3 && ischar(method) && strcmpi(method, 'IncludeMissingGroups')
    error('Abaco:arity', '`groupsummary`: the options go in pairs, a name and a value');
elseif nargin >= 4 && ischar(method) && strcmpi(method, 'IncludeMissingGroups')
    o = lib_table_options('groupsummary', [{method, vars}, varargin], {'IncludeMissingGroups'});
    method = {};
    vars = [];
elseif nargin >= 5 && ischar(vars) && strcmpi(vars, 'IncludeMissingGroups') && mod(numel(varargin), 2) == 1
    o = lib_table_options('groupsummary', [{vars}, varargin], {'IncludeMissingGroups'});
    vars = [];
elseif nargin >= 5
    o = lib_table_options('groupsummary', varargin, {'IncludeMissingGroups'});
end
keep = isempty(o.IncludeMissingGroups) || o.IncludeMissingGroups;
if nargin < 3
    method = {};
end
given = nargin >= 4 && ~isempty(vars);
by = lib_table_vars(t, by);
if ~iscell(method)
    method = {method};
end
if given
    vars = lib_table_vars(t, vars);
else
    vars = {};
    for n = setdiff(t.Properties.VariableNames, by, 'stable')
        x = t.(n{1});
        if isnumeric(x) || islogical(x)
            vars{end + 1} = n{1};
        end
    end
end
known = {'mean', 'sum', 'min', 'max', 'range', 'median', 'mode', 'var', 'std', 'nummissing', 'numunique', 'nnz'};
if numel(method) == 1 && ischar(method{1}) && strcmp(method{1}, 'all')
    method = known;
end
[order, from, to, g] = lib_groups(t(:, by), keep);
g.GroupCount = to - from + 1;
if isempty(method)
    return
end
for v = vars
    x = t.(v{1});
    for m = 1:numel(method)
        f = method{m};
        if ischar(f)
            f = validatestring(f, known);
            name = f;
        else
            name = lib_fun_name(f, 0);
            if strcmp(name, 'Fun')
                name = sprintf('fun%d', m);
            end
        end
        c = cell(numel(from), 1);
        for k = 1:numel(from)
            c{k} = lib_group_value(f, x(order(from(k):to(k)), :));
        end
        if isempty(from)
            g.([name '_' v{1}]) = zeros(0, 1);
        else
            r = lib_stack_rows('groupsummary', c);
            if size(r, 1) ~= numel(from)
                error('Abaco:size', '`groupsummary`: the method must give one row per group');
            end
            g.([name '_' v{1}]) = r;
        end
    end
end
end

function y = lib_group_value(f, x)
if ~ischar(f)
    y = f(x);
    return
end
switch f
    case 'nummissing'
        y = sum(ismissing(x), 1);
        return
    case 'numunique'
        y = numel(unique(x(~ismissing(x))));
        return
end
if iscell(x)
    error('Abaco:type', '`groupsummary`: the method `%s` needs numbers', f);
end
if isdatetime(x) || isduration(x)
    y = lib_group_times(f, x);
    return
end
if ~isa(x, 'single') && ~isinteger(x)
    x = double(x);
end
y = zeros(1, size(x, 2));
for j = 1:size(x, 2)
    c = x(:, j);
    c = c(~isnan(c));
    switch f
        case 'sum'
            y(j) = sum(c);
        case 'nnz'
            y(j) = nnz(c);
        otherwise
            if isempty(c)
                y(j) = NaN;
                continue
            end
            switch f
                case 'mean'
                    y(j) = mean(c);
                case 'min'
                    y(j) = min(c);
                case 'max'
                    y(j) = max(c);
                case 'range'
                    y(j) = max(c) - min(c);
                case 'median'
                    y(j) = median(c);
                case 'mode'
                    y(j) = mode(c);
                case 'var'
                    y(j) = var(double(c));
                case 'std'
                    y(j) = std(double(c));
            end
    end
end
end

function y = lib_group_times(f, x)
% one value per column, NaT where the group has no times
y = [];
for j = 1:size(x, 2)
    c = x(:, j);
    c = c(~ismissing(c));
    if isempty(c)
        c = x(1:min(1, end), j);
    end
    switch f
        case {'mean', 'min', 'max', 'median', 'mode', 'std', 'sum'}
            v = feval(f, c);
        case 'range'
            v = max(c) - min(c);
        otherwise
            error('Abaco:type', '`%s` has no meaning for a %s', f, class(x));
    end
    y = [y, v];
end
end

function g = groupcounts(t, by, varargin)
if ~istable(t)
    [order, from, to, keys] = lib_groups(table(t(:), 'VariableNames', {'x'}), true);
    g = to - from + 1;
    return
end
if nargin < 2
    error('Abaco:arity', '`groupcounts` needs the grouping variables of the table');
end
o = lib_table_options('groupcounts', varargin, {'IncludeMissingGroups'});
keep = isempty(o.IncludeMissingGroups) || o.IncludeMissingGroups;
[order, from, to, g] = lib_groups(t(:, by), keep);
g.GroupCount = to - from + 1;
g.Percent = 100 * g.GroupCount / max(1, sum(g.GroupCount));
end

function varargout = splitapply(f, varargin)
if nargin < 3
    error('Abaco:arity', '`splitapply` needs a function, data and the groups');
end
g = varargin{end};
data = varargin(1:end - 1);
if numel(data) == 1 && istable(data{1})
    t = data{1};
    data = cell(1, width(t));
    for j = 1:width(t)
        data{j} = t.(j);
    end
end
row = isrow(g) && numel(g) > 1;
for j = 1:numel(data)
    n = size(data{j}, 1);
    if row
        n = size(data{j}, 2);
    end
    if n ~= numel(g)
        error('Abaco:size', '`splitapply`: the data and the groups have different lengths');
    end
end
k = g(~isnan(g));
top = max([0; k(:)]);
if any(k ~= fix(k)) || any(k < 1) || numel(unique(k)) ~= top
    error('Abaco:value', '`splitapply`: the groups are numbers from 1 with none left out, as findgroups gives them');
end
[s, order] = sort(g(:));
order = order(~isnan(s));
s = s(~isnan(s));
to = [find(diff(s) ~= 0); numel(s)];
from = [1; to(1:end - 1) + 1];
n = max(1, nargout);
c = cell(top, n);
for k = 1:top
    at = order(from(k):to(k));
    args = cell(1, numel(data));
    for j = 1:numel(data)
        x = data{j};
        if row
            args{j} = x(:, at);
        else
            args{j} = x(at, :);
        end
    end
    [c{k, 1:n}] = f(args{:});
end
varargout = cell(1, n);
for j = 1:n
    for k = 1:top
        if size(c{k, j}, 1) ~= 1 && ~row || row && size(c{k, j}, 2) ~= 1
            error('Abaco:size', '`splitapply`: the function must give one result per group; put it in a cell');
        end
    end
    if row
        varargout{j} = horzcat(c{:, j});
    else
        varargout{j} = lib_stack_rows('splitapply', c(:, j));
    end
end
end

function [s, from] = stack(t, vars, varargin)
lib_need_table('stack', t);
o = lib_table_options('stack', varargin, {'NewDataVariableName', 'IndexVariableName', 'ConstantVariables'});
vars = lib_table_vars(t, vars);
if isempty(o.ConstantVariables)
    rest = setdiff(t.Properties.VariableNames, vars, 'stable');
else
    rest = lib_table_vars(t, o.ConstantVariables);
end
value = o.NewDataVariableName;
if isempty(value)
    value = strjoin(vars, '_');
end
index = o.IndexVariableName;
if isempty(index)
    index = [value '_Indicator'];
end
m = numel(vars);
n = height(t);
from = repelem((1:n)', m * ones(n, 1));
s = t(from, rest);
s.Properties.RowNames = {};
s.(index) = repmat(vars(:), n, 1);
parts = cell(1, m);
for j = 1:m
    parts{j} = t.(vars{j});
    if size(parts{j}, 2) ~= 1
        error('Abaco:size', '`stack`: `%s` has several columns', vars{j});
    end
end
all = vertcat(parts{:});
at = reshape(reshape(1:n * m, n, m)', [], 1);
s.(value) = all(at);
end

function [w, from] = unstack(t, value, index, varargin)
lib_need_table('unstack', t);
if nargin < 3
    error('Abaco:arity', '`unstack` needs a table, the variable with the values and the one with their names');
end
o = lib_table_options('unstack', varargin, {'GroupingVariables', 'AggregationFunction', 'NewDataVariableNames'});
value = lib_table_vars(t, value);
index = lib_table_vars(t, index);
if numel(value) ~= 1 || numel(index) ~= 1
    error('Abaco:arity', '`unstack` takes one variable of values and one of names');
end
if isempty(o.GroupingVariables)
    by = setdiff(t.Properties.VariableNames, [value index], 'stable');
else
    by = lib_table_vars(t, o.GroupingVariables);
end
[name, ~, col] = unique(t(:, index));
col = col(:);
heads = name.(1);
if ~iscell(heads)
    heads = arrayfun(@(x) sprintf('x%g', x), heads, 'UniformOutput', false);
end
if ~isempty(o.NewDataVariableNames)
    heads = o.NewDataVariableNames;
    if numel(heads) ~= height(name)
        error('Abaco:size', '`unstack`: %d new variables need as many names', height(name));
    end
end
if isempty(by)
    row = ones(height(t), 1);
    w = table();
    first = ones(min(1, height(t)), 1);
else
    [w, first, row] = unique(t(:, by), 'stable');
    row = row(:);
end
from = first;
w.Properties.RowNames = {};
x = t.(value{1});
f = o.AggregationFunction;
for j = 1:numel(heads)
    at = find(col == j);
    r = row(at);
    if iscell(x) || isdatetime(x)
        if iscell(x)
            y = repmat({''}, numel(first), 1);
        else
            y = NaT(numel(first), 1);
        end
        if numel(unique(r)) ~= numel(r) && isempty(f)
            error('Abaco:value', '`unstack`: several values go to the same place; give an ''AggregationFunction''');
        end
    else
        y = NaN(numel(first), 1);
        if isduration(x)
            y = seconds(y);
            y.Format = x.Format;
        end
        if isempty(f)
            f = @sum;
        end
    end
    if numel(unique(r)) == numel(r) && isempty(o.AggregationFunction)
        y(r) = x(at);
    else
        [r, order] = sort(r);
        at = at(order);
        to = [find(diff(r) ~= 0); numel(r)];
        start = [1; to(1:end - 1) + 1];
        for k = 1:numel(to)
            y(r(to(k))) = f(x(at(start(k):to(k))));
        end
    end
    w.(heads{j}) = y;
end
end

function varargout = summary(t)
lib_need_table('summary', t);
s = struct();
for n = t.Properties.VariableNames
    x = t.(n{1});
    e = struct('Size', size(x), 'Type', class(x));
    k = find(strcmp(n{1}, t.Properties.VariableNames));
    if ~isempty(t.Properties.VariableUnits)
        e.Units = t.Properties.VariableUnits{k};
    end
    if ~isempty(t.Properties.VariableDescriptions)
        e.Description = t.Properties.VariableDescriptions{k};
    end
    if islogical(x)
        e.True = sum(x, 1);
        e.False = sum(~x, 1);
    elseif isnumeric(x)
        e.NumMissing = sum(isnan(x), 1);
        for m = {'min', 'median', 'max', 'mean', 'std'}
            label = [upper(m{1}(1)) m{1}(2:end)];
            e.(label) = lib_group_value(m{1}, x);
        end
    elseif isdatetime(x) || isduration(x)
        e.NumMissing = sum(ismissing(x), 1);
        for m = {'min', 'median', 'max'}
            label = [upper(m{1}(1)) m{1}(2:end)];
            e.(label) = lib_group_value(m{1}, x);
        end
    elseif iscell(x)
        e.NumMissing = sum(ismissing(x), 1);
        if iscellstr(x)
            e.NumUnique = numel(unique(x(~ismissing(x))));
        end
    end
    s.(n{1}) = e;
end
if nargout > 0
    varargout{1} = s;
    return
end
fprintf('%dx%d table\n\n', height(t), width(t));
for n = t.Properties.VariableNames
    e = s.(n{1});
    fprintf('  %s: %dx%d %s', n{1}, e.Size(1), e.Size(2), e.Type);
    if isfield(e, 'Units') && ~isempty(e.Units)
        fprintf(' (%s)', e.Units);
    end
    fprintf('\n');
    if isfield(e, 'Description') && ~isempty(e.Description)
        fprintf('      %s\n', e.Description);
    end
    for f = setdiff(fieldnames(e)', {'Size', 'Type', 'Units', 'Description'}, 'stable')
        x = e.(f{1});
        if isdatetime(x) || isduration(x)
            x = strjoin(cellstr(x), '  ');
        else
            x = num2str(x);
        end
        fprintf('      %-10s  %s\n', f{1}, x);
    end
end
fprintf('\n');
end
