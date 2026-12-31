# Ábaco Symbolic: the Wolfram Language engine

`abaco-symbolic` is Ábaco's computer algebra system, written from scratch in Rust: exact arithmetic
with arbitrary-size integers and rationals, simplification, calculus, equation solving, plots and
the notebook and package file formats of the Wolfram Language. It needs no Wolfram software and
calls no other program.

You meet it in three places:

* the **Notebook** workspace of the app (`Ctrl+Shift+K`): cells of code and text, `Shift+Enter`
  to run one and move on, `F7` to evaluate the whole notebook, `Shift+F7` to stop;
* the `abaco wl` command (`abaco help wl`): runs a `.nb` notebook or a `.wl` / `.m` package;
* the library, for other Nodalia applications.

## What it can do

| Area | Functions |
|---|---|
| Exact arithmetic | integers and rationals of any size, `Sqrt`, `Pi`, `E`, `I`, `Infinity`, `ComplexInfinity`, `Indeterminate`; `N` for machine-precision numbers and `N[x, n]` for up to 2000 confirmed digits |
| Algebra | `Expand`, `Factor` (over the rationals), `Simplify`, `FullSimplify`, `Together`, `Cancel`, `Apart`, `Collect`, `Coefficient`, `TrigExpand`, `TrigReduce`, `PolynomialQuotient` and friends |
| Calculus | `D`, `Integrate` (indefinite and definite, improper limits), `Limit`, `Series`, `Normal`, `Sum`, `Product`, `NIntegrate`, `NSum`, `NProduct`; `CompareNumeric` (Ábaco's own, below) |
| Equations | `Solve` (polynomial, rational, radical, exponential, logarithmic and simple trigonometric equations, and linear and polynomial systems), `NSolve`, `Roots`, `Reduce` (basic cases), `FindRoot`, `DSolve` (first-order separable, linear, homogeneous, and second-order linear with constant coefficients, with initial conditions) |
| Linear algebra | `Det`, `Inverse`, `LinearSolve`, `MatrixPower`, `Dot`, `Transpose`, `Tr`, `RowReduce`, `NullSpace`, `MatrixRank`, `CharacteristicPolynomial`, `Eigenvalues` (up to 8 × 8, each repeated by its multiplicity) |
| Number theory | `Prime`, `PrimeQ`, `FactorInteger`, `Divisors`, `GCD`, `LCM`, `Mod`, `Binomial`, `Factorial`, `Gamma`, `Zeta` at exact arguments, `PowerMod` (negative exponents too), `ChineseRemainder`, `JacobiSymbol`, `ContinuedFraction`, `FromContinuedFraction`, `BitAnd`, `BitOr`, `BitXor` |
| Combinatorics and data | `Factorial2` (`n!!`), `Subfactorial`, `CatalanNumber`, `StirlingS1`, `StirlingS2`, `PartitionsP`, `Clip`, `Quantile` |
| Orthogonal polynomials | `LegendreP`, `ChebyshevT`, `ChebyshevU`, `HermiteH`, `LaguerreL` up to degree 200, exact for exact arguments |
| Programming | `Module`, `Block`, `If`, `Which`, `Switch`, `Do`, `For`, `While`, `Table`, `Map`, `Apply`, `Fold`, `Nest`, `Select`, `Cases`, pure functions (`#`, `&`), patterns and rules (`/.`, `:=`), `Print` |
| Numerical differential equations | `NDSolve`, `NDSolveValue` (systems and higher-order equations, with `WhenEvent`: `"StopIntegration"`, state resets and side effects), `ParametricNDSolveValue`, `InterpolatingFunction` (called and differentiated), `Interpolation`, `FindMinimum`, `FindMaximum`, `FindArgMin`, `FindArgMax`, `FindMinValue`, `FindMaxValue` (BFGS, polished by Newton on the exact derivative for one variable) |
| Global numerical search | `NMinimize`, `NMaximize`, `NArgMin`, `NArgMax`, `NMinValue`, `NMaxValue`, with bounds and inequality or equality constraints, up to 8 variables; the answer is the best point found by sampling and Nelder-Mead, not a proof of a global optimum. `ArgMin`, `ArgMax` (from the exact `Minimize`, `Maximize`) |
| Notebook files and vector fields | `.nb` and `.cdf` files open as notebooks; `StreamPlot` (streamlines with arrows and `StreamScale`, `StreamColorFunction`), `TabView` and `ListAnimate` (tabs and an animation bar with play and a frame slider), `SetOptions`, `ParallelTable` and friends, vector-valued `NDSolve` and `ParametricPlot`, `Tooltip`, `Grad`, `Div`, `Curl`, `RevolutionPlot3D`, `DSolveValue` with boundary conditions; field and list plots (`DensityPlot`, `ContourPlot`, `VectorPlot`, `VectorDensityPlot`, `ReliefPlot`, `ListDensityPlot`, `ListContourPlot`, `ListPlot3D`, `VectorDisplacementPlot`); saved maps, pictures and surfaces shown before running |
| Transforms and equations | `LaplaceTransform`, `InverseLaplaceTransform`, `FourierTransform`, `Dt`, `Minimize`, `Maximize`, `RSolve`; `Plot3D` and `ParametricPlot3D` |
| Special functions | `Sinh`, `Cosh`, `Tanh`, `Coth`, `Sech`, `Csch` and the real roots `CubeRoot`, `Surd`; `EllipticK`, `EllipticE` for real parameters (arithmetic–geometric mean, about 1e-13) |
| Interactive | `Manipulate` with `{u, lo, hi}`, `{u, lo, hi, step}`, `{{u, init, "label"}, ...}`, lists of choices, `Slider`, `Animator`, `Trigger`, `AnimationRate`; the notebook draws sliders and re-evaluates the body as they move |
| Graphics | `Plot`, `ParametricPlot`, `ListPlot`, `ListLinePlot`, `Graphics` with `Line`, `Point`, `Circle`, `Disk`, `Rectangle`, `Polygon`, `Text` (with alignment), `Arrow` (with arrowheads), `Opacity`, `Thick`, `Dashed`; options `PlotRange` (including `{0, All}`), `PlotLabel`, `AxesLabel`, `AspectRatio`, `PlotStyle`, `PlotLegends`, `Filling`, `Epilog`, `Ticks` |
| Files | `.nb` notebooks and `.wl` / `.m` packages, read and written; `abaco convert` turns one into the other |

Results follow the Wolfram Language's output conventions: `2 x + Sin[x]`, `{{x -> 1}, {x -> 2}}`,
`C[1]` for the constants of a `DSolve` answer, `ConditionalExpression` where a result holds only
for some values, `-Graphics-` for a picture.

## Examples

```console
$ abaco wl --code 'Integrate[Sin[x]^2, x]'
Out[1]= x/2 - Sin[2 x]/4
$ abaco wl --code 'DSolve[y'"''"'[x] + y[x] == 0, y[x], x]'
Out[1]= {{y[x] -> C[1] Cos[x] + C[2] Sin[x]}}
$ abaco wl --code 'Eigenvalues[{{1, 2}, {3, 4}}]'
Out[1]= {(5 + Sqrt[33])/2, -(-5 + Sqrt[33])/2}
$ abaco wl examples/oscillator.wl --svg oscillator.svg
```

`examples/calculus.wl` and `examples/oscillator.wl` are packages you can open in the app, run from
the command line, or convert to a notebook with `abaco convert examples/oscillator.wl osc.nb`.

## Checking an answer: `CompareNumeric`

`CompareNumeric` is Ábaco's own, not part of the Wolfram Language. It works out an `Integrate`, `D`,
`Sum` or `Limit` exactly, computes the same thing numerically by a route that does not use the
exact answer, and says whether the two agree. It can also check an answer of yours:

```console
$ abaco wl --code '"Verdict" /. CompareNumeric[Integrate[1/(1+x^2), {x, 0, 1}]]'
Out[1]= "agree"
$ abaco wl --code '"Verdict" /. CompareNumeric[D[Sin[x]^2, x], 2 Sin[x], {x -> 0.7}]'
Out[1]= "disagree"
```

The result is a list of rules: `"Verdict"` (`agree`, `disagree`, `inconclusive`), `"Exact"`,
`"ExactValue"`, `"NumericValue"`, `"Difference"`, `"ErrorEstimate"`, `"Method"` and
`"Explanation"`. Symbols need a value (`{a -> 2}`), and so does the variable of a derivative or an
indefinite integral. Agreement at one point is evidence, not a proof. Real values only; orders up to 4
for `D`; a multiple integral has a single numerical method and an assumed error.

## Files

* **Notebooks (`.nb`)**: input, text, title, section and subsection cells; results are stored as
  box expressions the reader parses back. The reader accepts the common forms (`Cell[...]`,
  `Notebook[{...}]`, string and `BoxData` cells, `RowBox`, `SuperscriptBox`, `FractionBox`,
  `SqrtBox`). Grouping (`CellGroupData`) is read but flattened.
  Typeset integrals and partial derivatives are read as `Integrate` and `D`. A relief map, picture
  surface, contour map or density map saved as an output is shown before anything is run; a saved
  picture that cannot be drawn says so.
* **Packages (`.wl`, `.m`)**: statements separated by newlines or `;`, `(* comments *)`,
  `BeginPackage` / `Begin` blocks. A statement that ends in `;` prints nothing.

## Limits: read this before trusting a result

Nothing here has been compared with Wolfram Mathematica or the Wolfram Engine, which are not
available to this project. The behaviour comes from the public documentation of the language and
from mathematics: every integral, derivative, limit, series and solution in the tests is checked
by differentiating back, substituting back, or against a closed form, and the tests say so. Where
the two programs could differ in a way that is not mathematically wrong (the order of terms, the
numbering of constants `C[k]`, the exact range of a plot, how a notebook file is laid out), Ábaco
makes no claim to match.

* **Numbers.** `N` gives machine precision (about 16 digits). `N[x, n]` with `n` above 15 and up
  to 2000 computes `n` significant digits with fixed-point big integers, for `Pi`, `E`,
  `GoldenRatio`, `Degree`, exact numbers, `+ * ^`, `Sqrt`, `Exp`, `Log`, the trigonometric,
  inverse trigonometric and hyperbolic functions and `Factorial`. The expression is evaluated at two working
  precisions and printed only when both agree to `n` digits and the value kept enough digits;
  anything else (an unsupported function, an intermediate that underflows, a cancellation that
  eats the digits) is an error that says so, never machine digits passed off as more. The result
  is a final value (`BigReal`): arithmetic on it stays symbolic. `n` of 15 or less still gives
  machine precision. `NIntegrate` checks divergence on the outermost
  integral only and is accurate to about 1e-7 at endpoint singularities (`NProduct`: about 1e-8).
* **A subset of the language.** What is not listed above may be missing or return unevaluated,
  which is shown as the same expression, never as a wrong value. Known gaps: `Eliminate`, `Fit`,
  `Assuming` and `Refine` (assumptions are ignored by `Simplify`), density and contour
  graphics, 3-D `Manipulate` controls, string patterns, `Export` and `Import` from the kernel.
* **Factoring** is over the rationals and capped (multivariate polynomials up to degree 24);
  `Apart` works over the rationals with single-variable denominators.
* **`Integrate`** has no Risch implementation: it uses substitution, parts, partial fractions,
  tables, and trigonometric and radical rules, and returns the integral unevaluated when none
  applies. It can fail on integrals Mathematica solves. A definite integral is given a value only
  when quadrature converges to it, real and imaginary parts both; one that diverges inside the range,
  such as `1/x` over `{x, -1, 1}`, stays unevaluated.
* **`Limit`** uses Laurent series, L'Hôpital's rule for `0/0`, `∞/∞` and `0·∞`, and the option
  `Direction`; each answer is checked numerically, and some limits come back unevaluated. Without
  `Direction`, limits that differ on the two sides are `Indeterminate`, and a function that is real
  on one side only (`x Log[x]` at 0) takes the limit from that side.
* **`Series`** works in one variable and gives up on essential singularities and logarithmic terms.
* **`Sum`** has closed forms for polynomial, geometric, telescoping and common zeta-type sums,
  exponential series (`k^2/k!`), alternating series of `1/(k+s)^p` and `1/(2k+1)^p`, logarithmic
  series and the binomial theorem;
  a geometric sum whose ratio may leave the convergence disc is returned as a
  `ConditionalExpression`.
* **`Solve`** merges sums of logarithms, tries both signs of an absolute value and writes hyperbolic
  functions as exponentials, checking each candidate in the equation. It has no `ProductLog` (Lambert) solutions, no mixed trigonometric equations, no
  polynomials of degree above 400, nothing beyond a single level of radicals, and no `Integers`
  domain. Periodic families (`ArcSin` and friends) carry `C[1]` in a `ConditionalExpression`.
* **`DSolve`** takes one equation, not systems; separable and linear first-order equations,
  homogeneous ones and second-order linear equations with constant coefficients (and a right-hand
  side for those). No Bernoulli, exact, Euler or variable-coefficient equations of order two or
  more; no singular constant solutions for separable equations.
* **Undefined forms.** `0/0`, `0^0`, `Infinity - Infinity` and `0 Infinity` give `Indeterminate`, and
  `1/0` gives `ComplexInfinity`. Before 0.37.0 some of them came back as 0 or 1.
* **`Eigenvalues`** gives closed forms when the characteristic polynomial has them; with
  machine numbers it computes them numerically. `RowReduce`, `NullSpace` and `MatrixRank` take exact rational
  matrices only.
* **Graphics** are 2-D. The app draws them on the CPU with egui; a concave polygon is filled
  approximately.
* **Notebook files.** A notebook opened from a file and saved again hands back every cell as the
  file had it (boxes, graphics, cell options, hidden slide-show cells) and the notebook's own
  options; only a cell whose text you changed, or whose result you ran again, is written afresh,
  as a plain input string (outputs as boxes). Cell groups are rewritten as one group per input and
  its results, so a closed group opens. The file written is ASCII, as Mathematica writes it. This
  was checked by parsing the file before and after a save and comparing the expressions cell by
  cell on four notebooks and `.cdf` files Mathematica wrote; Ábaco has not been opened in
  Mathematica itself.
* **Bounds.** Input size, nesting depth, the number of evaluation steps, the size of integers,
  list length and matrix size are all capped; a run that goes past a cap fails with a message and
  `Stop` or `Shift+F7` ends one that is only slow.
