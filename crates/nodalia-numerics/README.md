# nodalia-numerics

The numerical engine shared by Nodalia's engineering apps (Ábaco, Circuito and, later, Forja, Torno
and Vortia). Pure Rust, no `unsafe`, no C or Fortran underneath. Every failure is an error with the
numbers that explain it; nothing returns a plausible-looking wrong answer.

| Module | What it does | Verified against |
|---|---|---|
| `matrix` | Dense real and complex matrices, products, norms, bounded allocation | Hand-computed products, overflow and shape-limit tests |
| `lu` | LU with partial pivoting, solve, determinant, inverse, Hager–Higham condition estimate | Known systems, Hilbert matrix (cond ≈ 1e10), property tests on residuals, complex systems |
| `cholesky` | Cholesky for symmetric positive-definite matrices | Known factors, indefinite and asymmetric inputs refused |
| `qr` | Householder QR and least squares, rank deficiency reported | Exact lines, the normal equations on noisy data |
| `eigen` | Symmetric: Jacobi for small matrices, tridiagonal reduction with QL for large ones (values and vectors); general real matrices by Hessenberg + Francis QR | Closed-form tridiagonal spectrum, `A v = λ v`, orthonormality, trace and determinant on pseudo-random matrices |
| `svd` | One-sided Jacobi SVD (thin), rank, pseudo-inverse, null space | Known singular values, `U Σ Vᵀ = A`, `A⁺A = I`, `A·null(A) = 0` on pseudo-random and rank-deficient matrices |
| `matfun` | Matrix exponential (Padé 13 with scaling and squaring); eigenvectors of general real matrices by inverse iteration on the Hessenberg form | Rotation generators, nilpotent and diagonal matrices, `A v = λ v` |
| `roots` | Bisection, Brent, Newton, polynomial roots via the companion matrix | √2, `cos x = x`, `(x−1)…(x−5)`, a pole is rejected as "not a root" |
| `quad` | Adaptive Gauss–Kronrod G7/K15, infinite limits, every accepted interval checked at points outside the rule | Polynomial exactness, Gaussian and Lorentzian integrals, endpoint singularities at 0 and away from it, step functions whose jumps fool both rules, a divergent integral reports failure |
| `quadselect` | Gauss–Kronrod, double exponential and Romberg on the same integral: choice, reason, verdict, findings | Closed forms by kind of integrand; divergent ones must fail; spikes and steps |
| `extrap` | Extrapolated central differences (orders 1–4) and limits from samples closing in | Closed-form derivatives and limits, unbounded and oscillating cases |
| `sparse` | Compressed-column matrices, sums, products, Kronecker product, transposition, left-looking LU with partial pivoting (Gilbert–Peierls), refinement with a residual check, conjugate gradients | The Poisson problem in 1-D and 2-D against known solutions, random systems against the dense solver, pivoting, singular and non-positive-definite matrices named, `kron` against its definition, absurd sizes refused |
| `fft` | Radix-2 FFT and Bluestein for any length, convolution | The DFT definition for every length 1–40, round trip, Parseval, a pure tone in one bin |
| `interp` | Linear, PCHIP and not-a-knot cubic splines as piecewise cubics | A cubic reproduced exactly, monotone data never overshoots, sine error O(h⁴) |
| `special` | `ln Γ`, incomplete gamma and beta, `erf`, `erfc` and their inverses | Closed forms (`P(1,x)`, `I_x(2,2)`), `erf(erfinv(y)) = y`, domain errors are NaN |
| `optim` | Nelder–Mead, Brent minimisation, BFGS, Levenberg–Marquardt, two-phase simplex | Rosenbrock, parabolas, `cos` on an interval, exponential fits, square systems, textbook linear programs (optimal, infeasible, unbounded) |
| `control` | State space and transfer functions, `tf2ss`/`ss2tf`, ZOH and Tustin discretisation, controllability/observability, Ackermann pole placement, Lyapunov, Riccati (sign function, SDA), LQR, exact simulation, frequency response | Closed-form first-order and second-order responses, double-integrator LQR gain, Riccati and Lyapunov residuals, ZOH against the closed form |
| `ivp` | Dormand–Prince 5(4) and Rosenbrock (2,3), continuous extension, events, backward time, constant mass matrix | `e^−t` at off-grid times, oscillator period, stiff `y' = −1000(y − cos t)`, Robertson at t = 40, an index-1 DAE, a ball stopped at the ground |
| `ode` | Dormand–Prince 5(4), adaptive steps, exact landing on output times, cancellation | `e^−t`, harmonic oscillator over a period, `t²`, blow-up reported |

## Limits, stated plainly

* Dense, except for `sparse`: real matrices stored by columns, with a direct LU (partial pivoting, no fill-reducing ordering) and Jacobi-preconditioned conjugate gradients. Nothing else here (eigenvalues, SVD, QR) is sparse, and the circuit simulator does not use it yet.
* `eigen::general` returns eigenvalues only, not eigenvectors, and accuracy for defective matrices is
  limited to about `ε^(1/m)` for a Jordan block of size `m` (that is a property of the problem).
* `ode` is explicit; use `ivp` with `Method::Rosenbrock` for stiff problems. `ivp` has no variable-order
  BDF or Adams methods, and its mass matrix is constant.
* Algorithms are implemented from the published papers and textbooks named in each module; no code was
  copied from another numerical library.

## Licence

`MIT OR Apache-2.0`.
