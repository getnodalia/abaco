(* A damped oscillator: integrate, solve the equation of motion, draw it *)
Integrate[Exp[-x/5] Sin[x], x]
DSolve[y''[x] + y'[x]/5 + y[x] == 0, y[x], x]
Plot[{Sin[x], Exp[-x/5] Sin[x]}, {x, 0, 4 Pi}]
