# Ábaco Script

Ábaco Script is the matrix language of Ábaco, written in Rust with no external numerical engine. It
follows MATLAB's syntax and semantics closely, so most MATLAB code for the supported subset runs
unchanged. It lives in `crates/abaco-script`; the `abaco script`, `abaco repl` and `abaco functions`
commands expose it.

```text
abaco script --code 'A = [4 -2; 1 1]; disp(eig(A)'')'
abaco script analysis.m
abaco repl
abaco functions
```

The units-aware expression language of maths documents (`abaco-expr`) is a separate language; the two
coexist. Units inside scripts are planned.

## Language

* Matrices and column-major 2-D arrays of real or complex numbers, logicals, character rows, cell arrays
  and scalar structs; function handles (`@sin`, `@(x) x.^2` capturing the variables it uses).
* Operators: `+ - * / \ ^ .* ./ .\ .^ ' .'`, comparisons, `& | ~ && ||`, ranges `a:s:b`, implicit
  expansion (broadcasting) for element-wise operations.
* Indexing and assignment with MATLAB's rules: `A(i, j)`, `A(:)`, `A(end+1) = x`, logical masks,
  deletion `A(2, :) = []`, growth on assignment, `c{k}`, `s.field`, `s.(name)`, `[a, b] = f(x)`,
  `[~, k] = max(v)`.
* `if/elseif/else`, `for`, `while`, `switch` (including cell cases), `break`, `continue`, `return`,
  `try/catch err`, `global`; `%` and `#` comments, `%{ ... %}` blocks, `...` continuation, command
  syntax (`hold on`, `format long`, `close all`).
* Functions defined in a script (`function [a, b] = f(x, varargin)`), recursion, `nargin`, `nargout`,
  `varargin`, `varargout`.
* Errors carry an identifier and a message that says what to do, and `catch err` gives
  `err.message`, `err.identifier` and `err.stack`.

## Library (more than 750 functions; `abaco functions` lists them)

| Area | Functions |
|---|---|
| Creation | `zeros ones eye rand randn randi randperm rng linspace logspace colon meshgrid ndgrid magic toeplitz hankel vander hilb pascal wilkinson compan blkdiag perms diag triu tril kron repmat reshape cat horzcat vertcat circshift flip* rot90` |
| Elementwise maths | trigonometric and hyperbolic (reciprocals `sec csc cot sech csch coth` and their inverses, degree variants `sind … acotd atan2d`, `sinpi cospi`), `exp log log2 log10 sqrt abs sign floor ceil round fix mod rem hypot atan2 nthroot gamma lgamma erf erfc factorial nchoosek gcd lcm isprime primes factor`, complex parts |
| Structure and rounding | `isdiag istril istriu isbanded bandwidth ishermitian issortedrows ismissing isstring isstrprop repelem erase pow2 idivide permute (2-D) cellstr polyvalm` |
| Reductions | `accumarray gradient sum prod mean median mode var std range min max cumsum cumprod cummax cummin diff dot cross trapz cumtrapz any all find nnz sort sortrows topkrows maxk mink unique uniquetol histc cov corrcoef prctile vecnorm nanmax nanmin nansum nanmean nanmedian nanstd nanvar` |
| Linear algebra | `det inv \ linsolve trace rank pinv null orth cond condest rcond norm svd eig chol lu qr expm sqrtm logm issymmetric rref lscov lsqnonneg lsqminnorm hadamard rosser invhilb pagemtimes pagetranspose`; `A^p` takes any real `p` (a matrix without a full set of eigenvectors is refused) |
| Sparse matrices | `sparse full issparse nnz nonzeros spones speye spdiags sprand sprandn spfun nzmax pcg gmres bicgstab eigs svds`; `kron` with a sparse factor stays sparse |
| Polynomials | `roots poly polyval polyfit polyder polyint conv deconv conv2 residue legendre`; `conv` takes `'same'` and `'valid'` |
| Fourier and filtering | `fft ifft fft2 ifft2 fftshift ifftshift nextpow2 filter filtfilt freqz xcorr findpeaks detrend unwrap sinc` |
| Filter design and windows | `butter cheby1 fir1 hamming hann bartlett blackman kaiser rectwin` |
| Interpolation | `interp1 interp2 spline pchip makima ppval mkpp`; `spline(x, [s0 y s1], xq)` clamps the end slopes |
| Statistics | `skewness kurtosis quantile iqr mad rms zscore rescale bounds corr histcounts movmean movsum movmedian movmax movmin movstd movprod movvar movmad geomean harmmean trimmean moment xcov regress nlinfit` |
| Cleaning data | `fillmissing rmmissing standardizeMissing isoutlier rmoutliers normalize discretize islocalmax islocalmin` |
| Distributions and special functions | `normpdf normcdf norminv normrnd exppdf expcdf expinv unifpdf unifcdf chi2pdf chi2cdf tpdf tcdf fcdf binopdf binocdf poisspdf poisscdf erfinv erfcinv gammainc betainc beta betaln tinv besselj bessely besseli besselk airy ellipke ellipj expint psi erfcx` |
| Calculus | `integral quad quadl quadv quadgk integral2 integral3 quad2d dblquad triplequad fzero del2 curl divergence`; the limits of `integral2` and `integral3` may be functions, and `integral` takes `'ArrayValued'`, `'Waypoints'`, `'AbsTol'` and `'RelTol'`; `r = integralcmp(f, a, b [, abstol [, reltol]])` integrates with three unrelated methods (adaptive Gauss–Kronrod, double exponential, Romberg) and returns a struct: `value`, `error`, the `method` chosen and the `reason`, a `verdict` (`agree`, `unconfirmed` when only one method got there, `disagree`, `failed`), `methods`/`values`/`errors`/`evaluations` of each, and `findings` in words (peaks, singularities, oscillation, a likely divergence). A method that gives nothing is `NaN`, never a guess; the run is recorded in the calculation trace |
| Optimisation | `fminsearch fminunc fminbnd fsolve lsqnonlin lsqcurvefit lsqlin linprog quadprog intlinprog fmincon optimset optimoptions optimget` |
| Differential equations | `ode45 ode23 ode113 ode23s ode15s ode23t deval odeset odeget` |
| Control systems | `tf zpk ss tfdata zpkdata ssdata tf2ss ss2tf pole zero pzmap damp dcgain isstable evalfr freqresp series parallel feedback pid c2d ctrb obsv step impulse initial lsim stepinfo bode nyquist margin rlocus place lqr dlqr care dare lyap dlyap` |
| Aeronautics and space | `stdatm geopotential pressalt airspeed stallspeed ldmax breguet phugoid shortperiod kepler coe2rv rv2coe orbitprop lambert lambertn lambertrevs hohmann bielliptic planechange ssoinc visviva orbperiod j2rates bodyconst rocketdv rocketmass staging juliandate gmst gast nutation precession eci2ecef ecef2eci lla2ecef ecef2lla lookangles coverage walker tleread sgp4 plotearth planetpos moonpos sunpos taiminusutc utc2tt tt2tdb porkchop eul2quat quat2eul quat2dcm dcm2quat quatmultiply quatconj quatrotate axang2quat quaterr rigidbody sixdof sixdofderiv trimflight jacobianfd flightmodes` (reference in [`aerospace.md`](aerospace.md)) |
| Uncertainty | `[y, uy, J, share] = uncert(f, x, u [, R])`: first-order propagation of the standard uncertainties `u` of the values `x` through `f` (one column-vector argument, any number of outputs; `R` is the correlation matrix); `share` is each input's part of each output variance. `[m, s, ci] = mcprop(f, x, u, N [, seed [, dist [, coverage]]])`: Monte Carlo with `N` seeded draws (`dist` is `'normal'`, `'uniform'` or `'triangular'`, or a cell with one per input); `ci` is the probabilistically symmetric coverage interval (95 % unless given). `r = uncertcmp(f, x, u [, N [, seed]])` runs both and returns a struct whose `reliable` field says whether first order can be trusted, with `findings` in words. Every call is recorded in the calculation trace |
| Formula library | `formula(id, inputs...)`: a formula of the versioned library (`abaco formula list`, `show`) with its inputs in SI, domain-checked; every call is recorded in a calculation trace that `abaco script --trace calc.md` (or `.json`) writes (formula and revision, inputs, output, hypotheses) |
| Text | `sscanf sprintf printf fprintf disp display num2str int2str mat2str str2double str2num upper lower strtrim strrep strsplit strjoin strcat strtok strcmp strcmpi strncmp contains startsWith endsWith replace replaceBetween extractBetween extractBefore extractAfter eraseBetween insertAfter insertBefore strip pad strjust reverse split join splitlines string strlength validatestring strfind regexp regexpi regexprep dec2bin bin2dec dec2hex hex2dec dec2base base2dec rat rats` |
| Cells and structs | `cell struct fieldnames isfield rmfield getfield setfield struct2cell cell2struct orderfields num2cell mat2cell cell2mat deal cellfun arrayfun structfun isequal isequaln ismember union intersect setdiff setxor` |
| Tables | `table array2table cell2table struct2table table2array table2cell table2struct istable height width head tail addvars removevars renamevars movevars sortrows unique ismissing rmmissing findgroups splitapply groupsummary groupcounts varfun rowfun innerjoin outerjoin join stack unstack summary readtable writetable` |
| Files | `readmatrix writematrix csvread csvwrite dlmread dlmwrite fileread isfile save load addpath rmpath path pwd run` |
| Indices | `sub2ind ind2sub` |
| Dates | `datetime duration calendarDuration NaT years days hours minutes seconds milliseconds calyears calquarters calmonths calweeks caldays year quarter month week day hour minute second ymd hms timeofday weekday isweekend dateshift between caldiff convertTo posixtime juliandate exceltime yyyymmdd isbetween isdatetime isduration datetick`; the serial-number functions `datenum datestr datevec date eomday addtodate etime` |
| Plane geometry and coordinates | `cart2pol pol2cart cart2sph sph2cart polyarea convhull inpolygon rectint` |
| Operators as functions | `mpower mrdivide mldivide uplus uminus eq ne lt le gt ge and or not bsxfun compose` |
| Checks on arguments | `validateattributes mustBeFinite mustBeInteger mustBeMember mustBeNonempty mustBeNonnegative mustBeNumeric mustBePositive` |
| System | `error warning assert rethrow MException lasterr tic toc clock now cputime eval evalc exist isvarname who format bitand bitor bitxor bitshift intmax intmin` |
| Plots (recorded) | `plot plot3 scatter stem stairs bar hist semilogx semilogy loglog surf mesh contour imagesc fplot title xlabel ylabel zlabel legend grid axis view xlim ylim hold figure close clf cla subplot` |

Plot commands do not draw: they record series and surfaces in `Interp::figures` and emit an
`Event::Figure`. The app draws them; the CLI ignores them.

About 150 of these functions are written in the language itself
(`crates/abaco-script/src/library/*.m`) and compiled into the program. A function of your own or a
built-in with the same name comes first in that order, then `.m` files of the project, then the
library. Their helpers are named `lib_…` and an error inside one is reported without that prefix.

## Safety

Scripts are untrusted input. Every run is bounded and stops with an error, never a crash:

* source size, expression height (300), bracket nesting, native stack use, call depth (256), steps
  (200 million), output (4 MB) and array size (20 million elements) are limits (`Limits`);
* a run can be cancelled from another thread (`Interp::cancel`);
* hosts that run scripts on a thread with a big stack raise `Limits::max_stack` (the CLI does);
* reading and writing files is off unless the host allows it (`Limits::files`; the app and the
  CLI do, with the person's own scripts). A file read is capped at 512 MB, a file written is replaced
  atomically, and relative paths are relative to the folder the program was started in;
* the test suite fuzzes the parser with arbitrary text, calls every built-in with junk arguments and
  checks that deep expressions end in a limit error on a 2 MB stack.

## Verification

Numerical functions are checked against closed forms and published values (see
`crates/abaco-script/tests/library.rs`): known linear systems, `Q R = A`, `P A = L U`, `U S Vᵀ = A`,
`A V = V D`, `expm` of a rotation generator, FFT against the definition for every length up to 40,
Butterworth coefficients against `scipy.signal.butter`, spline exactness on cubics, distributions against
table values (`crates/abaco-script/tests/science.rs`), the Rosenbrock function, Robertson's stiff
chemistry (`tests/optode.rs`), a textbook linear program, a falling ball stopped by an event, magic squares of every order class, `integral` of
`e^(−x²)` over the real line, `fzero` of `cos x = x`, special-function values, and printf formatting.

## N-d arrays

An array with three or more dimensions behaves as in MATLAB where it is defined: column-major storage,
`size(A)` returning one entry per dimension (`[r, c, p] = size(A)` folds the rest into the last
output), trailing singleton dimensions dropped, and `A(i,j,k)` with `end` inside any subscript. With
fewer subscripts than dimensions the last one runs over everything that is left, so `A(:,end)` is the
last column of the unfolded array and `A(:)` a column. Writes may grow the array (new elements are 0)
and `A(:,:,k) = []` removes a plane. Operators are element-wise with implicit expansion (`A + M` adds a
matrix to every plane); `*`, `/` and `^` between arrays refuse and name the element-wise form.
Reductions take a dimension (`sum(A, 3)`, `max(A, [], 2)` with the index as a second output); `permute`,
`ipermute`, `squeeze`, `reshape`, `cat`, `repmat`, `meshgrid(x,y,z)`, `ndgrid`, `sub2ind` and
`ind2sub` work in any number of dimensions, and `disp` shows one `(:,:,k) =` block per plane.
`sort`, `flip`, `circshift`, `diff`, `median`, `mode`, `range`, `cummax`, `cummin`, `trapz`,
`cumtrapz` and real `fft`/`ifft` work along any dimension. A function that has no N-d form (`det`,
`inv`, `dot`, `rot90`, …) says so and names the plane to use instead; complex results (an `fft`
along a dimension of an N-d array) are refused.

## Integer types and `single`

`int8 … int64`, `uint8 … uint64` and `single` are classes of their own, with MATLAB's rules:

* Integer results round to the nearest (halves away from zero) and saturate: `int32(7)/2` is 4 and
  `uint8(200) + 100` is 255. NaN becomes 0.
* An integer combines with its own class or with a scalar `double`, `single` or logical, and the
  result is of the integer class. Two integer classes, or an integer and an array of another class,
  are refused. `single` with `double` gives `single`.
* `*`, `/`, `\` and `^` between two integer matrices are refused; the element-wise forms work.
* `x(i) = y` converts `y` to the class of `x`; `[a, b]` takes the first integer class, else `single`;
  `int8(1):int8(3)` and a `for` over it are `int8`.
* `sum` and `prod` of integers are `double` unless `'native'` is given; `mean` is `double`; `max`,
  `min`, `sort`, `unique`, `cumsum`, `reshape` and the like keep the class. `sin`, `sqrt`, `inv` and other functions of real numbers
  need `double(x)` or `single(x)` first.
* `cast`, `typecast`, `swapbytes`, `isinteger`, `isfloat`, `isa(x, 'integer')`, `intmax`, `intmin`,
  `idivide`, `bitand`, `bitor`, `bitxor`, `bitshift`, `zeros(…, 'int8')`, `ones(…, 'like', x)`,
  `eps('single')`, `realmax('single')` and `mat2str(x, 'class')` are available, and MAT-files keep the class.

Storage is a double per element, whatever the class: the types give MATLAB's results, not its memory
savings. A 64-bit result that a double cannot hold exactly stops with an error, and so does a sum or
product whose partial results could pass 2⁵³. `single` results are computed in double and rounded once.

## Argument forms shared by many functions

`sum`, `prod`, `mean`, `median`, `mode`, `var`, `std`, `max`, `min`, `any`, `all` and `range` take
`'all'` or a vector of dimensions (`sum(A, [1 2])`); the sums, means and order statistics take
`'omitnan'` and `'includenan'`; `cumsum` and `cumprod` take `'reverse'`. `round(x, n)` and
`round(x, n, 'significant')` keep digits, and `unique(A, 'rows')` works on the rows of a matrix.
Size is capped like every array (20 million elements) and checked before anything is allocated.

## Struct arrays, maps and JSON

`s(3).x = 1` makes a 1×3 struct array whose elements share their fields; the new ones are `[]`.
`[s.x]`, `{s.name}` and `f(s.x)` use the field of every element, `[s.x] = deal(0)` and
`[s(1:2).x] = deal(3, 4)` assign it, and `s([s.x] > 2)`, `s(2) = []`, `[a b]`, `for e = s` and
`arrayfun` work on the elements. `struct('x', {1, 2, 3})` builds one, and `fieldnames`, `isfield`,
`rmfield`, `orderfields`, `struct2cell` and `cell2struct` accept it. Elements must have the same fields:
joining or storing a struct with others is an error that names both lists. Where one value is needed,
`s.x` of several elements is an error, not the first value. `struct2cell` of a row of structs would be
a three-dimensional cell, which does not exist here; use `struct2cell(s(:))`.

`end` and deletion with `[]` follow the whole path: `s.x(end+1) = 9`, `c{2}(end) = []`, `s(k).list(end+1).v = 1`.

`containers.Map` keeps values by a text or numeric key, sorted by key. It is a handle: a function that
changes the map it receives changes the caller's. `m(key)`, `m(key) = v`, `keys`, `values(m, {…})`,
`isKey`, `remove`, `Count`, `length`, `KeyType`, `ValueType`, `'UniformValues'` and `[a; b]` work, as calls or
as methods (`m.keys()`). A map cannot be stored inside itself, nor saved to a file.

`jsondecode` gives a column for a list of numbers (`null` is NaN), a matrix for equal rows, a struct for an
object, a struct array for a list of objects with the same fields, and a cell column for the rest; names
that are not field names are adapted (`3k` becomes `x3k`). `jsonencode` takes `'PrettyPrint'` and
`'ConvertInfAndNaN'`.

## Dates and durations

`datetime` is a moment, `duration` a length of time (`hours`, `minutes`, `seconds`) and a calendar duration a step on the
calendar (`calmonths`, `caldays`): `datetime(2024,1,31) + calmonths(1)` is 29 February. `datetime(text)` reads the
usual forms, and `'InputFormat'` says the others; `'Format'` says how to write them. The letters are those of MATLAB
(`uuuu-MM-dd HH:mm:ss.SSS`), and `MM` is the month while `mm` is the minutes. `'ConvertFrom'` takes `datenum`,
`posixtime`, `excel`, `excel1904`, `juliandate`, `modifiedjuliandate` and `yyyymmdd`. Arrays of dates index, sort,
compare, subtract and go into tables; `readtable` reads them from CSV (a text that could be day-month or month-day stays
text), and `writetable` writes them back without loss. `plot`, `xlim` and the other figure commands take them on an axis,
and `datetick` turns serial numbers into dates.

Times here have no time zone (`''`, `UTC` and `Z` are accepted); `datetime('now')` is UTC. Moments hold about a quarter of
a microsecond near today, and dates go about 271 000 years either side of 1970. A MAT-file does not keep them (`save`
warns); a `.abd` file does.

## Tables

`t = table(names, ages, 'VariableNames', {'name', 'age'})` keeps columns of different classes under one
name each. Text columns are cells of texts. `t.age`, `t{rows, 'age'}` and `t.(k)` give values; `t(rows, {'name','age'})`
gives a table; rows can be numbers, a logical mask or row names. Assignment works through the same forms, adds
variables (`t.next = …`) and rows (`t(end+1, :) = {'Zoe', 9}`, `t.age(end+1) = 9`, with the other variables
filled with 0, `false` or `[]`), and `[]` deletes. A change that is refused leaves the table as it was. `[a b]` and `[a; b]` join tables,
matching variables by name. `t.Properties` has `VariableNames`, `VariableUnits`, `VariableDescriptions`, `RowNames` and `Description`.

`groupsummary(t, 'g', {'mean','std'}, 'x')` names its columns `mean_x` and `std_x`, leaves missing values
out and keeps a group for missing keys, placed last; with several variables, the methods of one come before the next variable. `varfun` and `rowfun` take
`'GroupingVariables'` and `'OutputFormat'`. `innerjoin` and `outerjoin` use the variables both tables have, or `'Keys'`; a
missing key matches nothing, and rows come out sorted by key. `outerjoin` gives both keys unless `'MergeKeys'` is true.

`readtable` takes `'Delimiter'`, `'DecimalSeparator'`, `'NumHeaderLines'`, `'ReadVariableNames'`, `'ReadRowNames'` and
`'VariableNamingRule'`. A column is numeric when every field is a number or empty; a number between quotes stays
text (`"007"`), and blanks around a field without quotes are dropped. `writetable` puts quotes where the text needs them to read back
the same, text that looks like a number included. A `.abd` file keeps a table; a MAT-file does not, and `save` says so.

The set functions accept `'stable'`, `'sorted'` and `'rows'` and give positions: `[c, ia, ib] = intersect(a, b)`.

## Limits, stated plainly

* Real and logical arrays may have any number of dimensions (`zeros(2,3,4)`, `cat(3, A, B)`,
  `A(:,:,k)`; see *N-d arrays* below); text, cell, struct and complex arrays are two-dimensional.
* 64-bit integers are exact up to 2⁵³ and wherever a double can hold them; beyond that an operation
  is refused instead of losing digits. There are no complex integers and no sparse `single`. See
  *Integer types and `single`* above.
* `eig` of a complex matrix and complex least squares are not supported; `svd` always returns the
  economy-size `U` and `V`.
* `fft` accepts any length (Bluestein for non-powers of two) up to 2²⁴ points. `butter`/`cheby1` return transfer-function coefficients only.
* Optimisation: `fminsearch` is Nelder–Mead, `fminunc` BFGS with finite-difference gradients, `fsolve`
  and the `lsq*` functions Levenberg–Marquardt, `linprog` a two-phase simplex. `quadprog` and `lsqlin` are a
  primal-dual interior-point method finished on the active constraints; they need a convex problem (flag −6
  otherwise) and `lsqlin` works on the normal equations, so with the square of the conditioning of `C`. `fmincon` is
  sequential quadratic programming with finite differences that stay inside the bounds: it finds a local minimum,
  does not read gradients the function returns, and reports in `output` the constraint violation and the optimality.
  `intlinprog` is branch and bound without cuts or presolve, for small problems (`MaxNodes`, one million by default;
  flag 2 when a point was found but not proved the best). `lsqnonlin` and `lsqcurvefit` take `lb` and `ub`. Problems are
  dense, up to 2000 variables plus equalities. Exit flags are 1, 0, −2 (no feasible point), −3 (unbounded). There is no
  `ga`, `patternsearch`, `particleswarm`, `fminimax` or problem-based `optimvar`.
* ODEs: `ode45`, `ode23` and `ode113` all run the Dormand–Prince 5(4) pair, and `ode23s`, `ode15s` and
  `ode23t` all run a Rosenbrock (2,3) solver; the names are accepted so MATLAB code runs, but they are not
  the same algorithms. Output comes from the continuous extension at the times in `tspan` (or at every
  step for a two-element `tspan`, without MATLAB's `Refine`). `Events` (terminal and direction),
  backward integration and a constant `Mass` matrix (index-1 DAEs, singular allowed) work; a vector
  `AbsTol`, a time-dependent `Mass`, `ode15i` and `dde23` do not.
* Control systems: a model is a struct (`tf`, `zpk` or `ss`, continuous or with a sample time). There is no
  operator overloading (`G1*G2`, `G/(1+G)`) and no `tf('s')`: use `series`, `parallel` and `feedback`, which
  need single-input single-output models and return a transfer function. `step`, `impulse`, `lsim`, `initial`,
  `stepinfo`, `bode`, `nyquist` and `margin` accept SISO models; `lsim` needs uniformly spaced times. `place` is
  single-input (Ackermann), `lyap` is limited to 24 states, and models stop at 400 states. `margin` reports the
  gain margin as a ratio, not in dB. There are no delays, no `ss` descriptor forms, no `minreal`, `balreal`
  or `lqg`/`kalman`.
* Sparse matrices (`sparse`, `speye`, `spdiags`, `kron`, MAT-files) are real and stored by columns. `+ - .* *`, `.^` and
  `^` with an integer exponent from 0 to 64, transposition, `A(i, j)` reads, `A(i, j) = x` writes, `[A B]` and
  `[A; B]` keep the result sparse. `A\b` is a direct sparse LU with partial pivoting and no fill-reducing
  ordering (so a matrix whose factors fill in, such as a random pattern, can be slow or refused), refined
  once and checked: a relative residual above 1e-8 is an error, not a result. `pcg(A, b, tol, maxit)` is
  Jacobi-preconditioned conjugate gradients for symmetric positive definite matrices and reports non-convergence
  as an error. Everything else (`det`, `eig`, `svd`, `inv`, a least-squares `\`, functions such as `sin`)
  works on the full matrix and refuses, saying so, when that would be too large to hold. `eigs` and
  `svds` go through the full matrix, up to 2000 rows, and refuse a larger one; `gmres` and `bicgstab` warn
  when they stop short of the tolerance. There are no `spalloc`, `ilu` or `ichol`, and a 1x1 result is a plain number.
* Special functions: `besselj`, `bessely`, `besseli`, `besselk` and `airy` take real orders and real arguments
  (the results may be complex); a complex argument is an error. `legendre` stops at degree 1000.
* `integral2` and `integral3` use one method (nested Gauss–Kronrod) whatever `'Method'` says, and an unknown
  option of any integration function is an error.
* Dates: no time zones, no `timetable`, and MAT-files do not keep `datetime` or `duration`.
* Tables: no timetables, no categorical variables, no tables in MAT-files and no Excel files.
* Missing and refused by name: `textscan`, `schur`, `qz`, `gsvd`, `ldl`, `bvp4c`,
  `pdepe`, `delaunay`, `griddata` and `interpn`.
* There are no character matrices: `char` and `num2str` of a matrix join rows with a newline.
* Files: `readmatrix`, `writematrix`, `csvread`, `csvwrite`, `dlmread`, `dlmwrite` (delimited text; headers
  are skipped, empty or non-numeric fields read as NaN; numbers are written so they read back exactly),
  `fileread`, and `save`/`load`. `save(file, 'a', 'b')` writes the named variables (all when none are
  named) to a MAT-file, level 7 by default (`.mat` is added when the name has no extension), and MATLAB
  reads it. `-v4`, `-v6`, `-v7`, `-v7.3` (HDF5), `-append` and `-nocompression` are accepted; a file whose
  name ends in `.abd` keeps Ábaco's older text format. `load` detects a MAT-file by its signature or its
  extension (`-mat` forces it, `-ascii` reads a text file of numbers); `S = load(file)` returns a struct,
  and `load(file, 'a')` picks variables. Real and complex doubles, logicals, text, cells, structs
  and struct arrays round-trip. What the language cannot hold is said, never dropped silently: complex integers
  are widened to double, character matrices become a cell column of strings,
  and complex N-d arrays, objects, maps and function handles are left out with a warning. Real and logical N-d arrays round-trip. A real
  sparse matrix stays sparse (complex and logical sparse matrices load as full ones). 64-bit integers past 2⁵³ are rounded to
  53 significant bits, with a warning, and `-v7.3` data is written uncompressed
  and with variables in name order. Both are function calls only: `save file x` is not command syntax.
  There is no `fopen`/`fgetl`/`fwrite`, no Excel or image files and no network functions;
  `input` and `keyboard` are refused. `pause` never blocks.
* Function files: a call to a name that is not defined looks for `name.m` in the current folder and then on
  the search path (`addpath`, `rmpath`, `path`, `pwd`; `exist` answers 2 for such a file). The first
  function in the file is the one named by the file, the others are local helpers. A script file runs
  in the caller's workspace (`name`, or `run('dir/name.m')`) and cannot take arguments or return values.
  Errors name the file, line and column. Only with files enabled (the app and the CLI do; a host
  embedding the interpreter turns them off), files over 8 MB are refused, and clearing the workspace
  or changing the path makes the next call read the file again.
* No units, classes or packages.
* Random streams are xoshiro256++; they are reproducible with `rng(seed)` but do not match MATLAB's.

## In the app

`abaco-app` runs Ábaco Script in its second workspace (View ▸ *Script and command window*, `Ctrl+J`;
`Ctrl+Shift+J` goes back to the maths document; `abaco-app file.m` opens a script there).

* **Editor**: `F5` runs the whole script, `Ctrl+Enter` the selection or, with none, the line the cursor
  is on, `Ctrl+.` stops a run. A failure names the line in the editor's header and prints the message
  with its function trace in the command window.
* **Command window**: type a command and press Enter; the up and down arrows walk the history.
  Output, warnings and errors keep their own colours. `clc` clears it; the window keeps its last 5,000
  lines.
* **Workspace**: every variable with its class, size and a one-line summary; selecting one shows what
  `disp` would print for it, and the bin button forgets it.
* **Figures**: one tab per figure. 2-D axes draw lines, markers, stems, stairs, bars and histograms
  with ticks, grid, legend, log axes and `axis equal`; 3-D axes draw `surf`/`mesh` and `plot3`
  (`surf(X, Y, Z)` takes full matrices for parametric surfaces such as a sphere or a torus), and
  dragging turns the view. `view(az, el)` (or `view(2)`, `view(3)`) sets the angle of the SVG export.
* The interpreter lives on its own thread for the whole session, so variables survive between runs. A
  run is stopped by a flag the interpreter checks at every step.

## Conditioning

`A\b`, `linsolve` and `inv` estimate the reciprocal condition number of the matrix (a 1-norm
estimate from the LU factors). When it falls below machine epsilon the answer is still returned, but
the statement is followed by the warning *Matrix is close to singular or badly scaled. Results may be
inaccurate. RCOND = …*, as MATLAB does; `rcond(A)` returns the estimate. An exactly singular matrix is
an error. Verified: `rcond(eye(n)) = 1`, `rcond` of an exactly singular matrix is `0`, and
`rcond(hilb(6))` is within 20 % of the published 1/2.9070e7 (a 1-norm estimate need not match the exact
value).
