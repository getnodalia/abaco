(* Calculus with the symbolic kernel: derivatives, integrals, limits, equations *)
D[Sin[x]^2 Exp[x], x]
Integrate[Sin[x]^2, x]
Integrate[1/(x^2 + 1), {x, -Infinity, Infinity}]
Limit[Sin[x]/x, x -> 0]
Series[Exp[x], {x, 0, 5}]
Solve[x^2 - 3 x + 2 == 0, x]
DSolve[y''[x] + y[x] == 0, y[x], x]
Plot[{Sin[x], Sin[x] Exp[-x/5]}, {x, 0, 4 Pi}]
