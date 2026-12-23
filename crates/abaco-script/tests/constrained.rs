// SPDX-License-Identifier: MIT OR Apache-2.0
//! Optimisation under constraints, `deval` and `sscanf`. Reference values come from published
//! test problems, closed forms and SciPy.

use abaco_script::Interp;

fn holds(code: &str, claims: &[&str]) {
    let mut i = Interp::new();
    let ran = i.run(code).map(|_| ()).map_err(|e| e.message);
    assert_eq!(ran, Ok(()), "{code}");
    for c in claims {
        let check = format!("if ~all(all({c})), error('no'); end");
        assert!(i.run(&check).is_ok(), "{code}\nshould give {c}");
    }
}

fn fails(code: &str, with: &str) {
    let said = Interp::new().run(code).err().map(|e| e.message);
    assert!(
        said.as_deref().is_some_and(|m| m.contains(with)),
        "{code}: {said:?}"
    );
}

#[test]
fn quadprog_gives_the_point_the_flag_and_the_multipliers() {
    holds(
        "[x, f, flag, o, l] = quadprog([2 0; 0 2], [-2; -5], [-1 2; 1 2; 1 -2], [2; 6; 2], [], [], [0; 0]);",
        &[
            "abs(x - [1.4; 1.7]) < 1e-12",
            "abs(f + 6.45) < 1e-12",
            "flag == 1",
            "abs(l.ineqlin - [0.8; 0; 0]) < 1e-12",
            "l.lower == 0",
        ],
    );
    holds(
        "[x, f, flag] = quadprog(eye(2), [0 0], [1 1; -1 -1], [1; -3]);",
        &["isempty(x)", "flag == -2"],
    );
    holds("[x, f, flag] = quadprog([1 0; 0 -1], []);", &["flag == -6"]);
    holds("[x, f, flag] = quadprog(zeros(2), [1 1]);", &["flag == -3"]);
    fails("quadprog(eye(2), [1 1], [1 2 3], 1)", "2 columns");
    fails(
        "quadprog(eye(2), [1 1], [1 2], [1 2])",
        "same number of rows",
    );
}

#[test]
fn a_linear_program_without_bounds_has_free_variables() {
    // zero was taken as the lower bound of every variable that had none
    holds(
        "[x, f, flag] = linprog([1; 1], [-1 0; 0 -1], [5; 3]);",
        &[
            "abs(x - [-5; -3]) < 1e-12",
            "abs(f + 8) < 1e-12",
            "flag == 1",
        ],
    );
    holds("[x, f, flag] = linprog(1, [], [], [], [], 0);", &["x == 0"]);
}

#[test]
fn least_squares_inside_bounds() {
    // scipy.optimize.lsq_linear
    holds(
        "C = [0.9501 0.7620 0.6153 0.4057; 0.2311 0.4564 0.7919 0.9354; 0.6068 0.0185 0.9218 0.9169; 0.4859 0.8214 0.7382 0.4102; 0.8912 0.4447 0.1762 0.8936];
         d = [0.0578; 0.3528; 0.8131; 0.0098; 0.1388];
         [x, rn, r, flag] = lsqlin(C, d, [], [], [], [], -0.1*ones(4,1), 2*ones(4,1));
         y = lsqnonlin(@(x) C*x - d, zeros(4,1), -0.1*ones(4,1), 2*ones(4,1));",
        &[
            "abs(x - [-0.1; -0.1; 0.259529246277119; 0.349592752311731]) < 1e-12",
            "abs(rn - sum((C*x - d).^2)) < 1e-14",
            "flag == 1",
            "abs(y - x) < 1e-7",
        ],
    );
    // the free fit is 2 exp(-1.5 t); holding the rate under 1 moves the amplitude too
    holds(
        "t = (0:0.1:2)'; y = 2*exp(-1.5*t); m = @(p, t) p(1)*exp(-p(2)*t);
         free = lsqcurvefit(m, [1; 1], t, y);
         held = lsqcurvefit(m, [1; 0.5], t, y, [0; 0], [Inf; 1]);
         best = sum(y .* exp(-t)) / sum(exp(-2*t));",
        &[
            "abs(free - [2; 1.5]) < 1e-7",
            "held(2) == 1",
            "abs(held(1) - best) < 1e-7",
        ],
    );
    fails("lsqnonlin(@(x) x, 1, 3, 2)", "leave it no value");
}

#[test]
fn fmincon_solves_published_problems() {
    // Hock and Schittkowski 71, 43 and 7
    holds(
        "[x, f, flag, o, l] = fmincon(@(x) x(1)*x(4)*sum(x(1:3)) + x(3), [1 5 5 1], [], [], [], [], ones(1,4), 5*ones(1,4), @(x) deal(25 - prod(x), sum(x.^2) - 40));",
        &[
            "abs(x - [1 4.7429994 3.8211503 1.3794082]) < 1e-6",
            "abs(f - 17.0140173) < 1e-6",
            "flag == 1",
            "o.constrviolation < 1e-6",
            "abs(l.ineqnonlin - 0.5522937) < 1e-5",
        ],
    );
    holds(
        "function [c, ceq] = con(x)
           c = [x(1)^2+x(2)^2+x(3)^2+x(4)^2+x(1)-x(2)+x(3)-x(4)-8;
                x(1)^2+2*x(2)^2+x(3)^2+2*x(4)^2-x(1)-x(4)-10;
                2*x(1)^2+x(2)^2+x(3)^2+2*x(1)-x(2)-x(4)-5];
           ceq = [];
         end
         f = @(x) x(1)^2+x(2)^2+2*x(3)^2+x(4)^2-5*x(1)-5*x(2)-21*x(3)+7*x(4);
         o = optimoptions('fmincon', 'MaxIterations', 200, 'Display', 'off');
         [x, v, flag] = fmincon(f, zeros(4,1), [], [], [], [], [], [], @con, o);",
        &[
            "abs(x - [0; 1; 2; -1]) < 1e-6",
            "abs(v + 44) < 1e-7",
            "flag == 1",
        ],
    );
    holds(
        "[x, f, flag] = fmincon(@(x) x(1), 0, [], [], [], [], [], [], @(x) deal(x^2 + 1, []));",
        &["flag == -2"],
    );
    fails("fmincon(@(x) [x x], 1, [], [])", "scalar");
    fails("fmincon(@(x) x, 1, [], [], [], [], [], [], @(x) x)", "");
}

#[test]
fn whole_numbers() {
    // the relaxation gives (2.25, 3.75) and rounding it is infeasible
    holds(
        "[x, f, flag, o] = intlinprog([-5; -8], [1 2], [1 1; 5 9], [6; 45], [], [], [0; 0]);",
        &["x == [0; 5]", "f == -40", "flag == 1", "o.absolutegap == 0"],
    );
    holds(
        "[x, f, flag] = intlinprog([1 1], [1 2], [], [], [2 4], 7, [0 0], [9 9]);",
        &["isempty(x)", "flag == -2"],
    );
    fails("intlinprog([1 1], 3, [], [])", "not one of the 2 variables");
}

#[test]
fn deval_reads_the_solution_between_the_steps() {
    for solver in ["ode45", "ode15s"] {
        holds(
            &format!(
                "s = {solver}(@(t, y) [y(2); -y(1)], [0 6], [0; 1], odeset('RelTol', 1e-7, 'AbsTol', 1e-9));
                 t = linspace(0, 6, 101); [y, v] = deval(s, t); one = deval(s, 2, 2);
                 b = {solver}(@(t, y) -y, [2 0], exp(-2), odeset('RelTol', 1e-7, 'AbsTol', 1e-9));
                 few = {solver}(@(t, y) -y, [0 1 2], 1);"
            ),
            &[
                "abs(y - [sin(t); cos(t)]) < 3e-5",
                "abs(v - [cos(t); -sin(t)]) < 3e-4",
                "abs(one - cos(2)) < 3e-5",
                "size(y) == [2 101]",
                "abs(deval(b, [0 0.7 2]) - exp(-[0 0.7 2])) < 1.1*max(abs(b.y - exp(-b.x)))",
                "abs(b.y - exp(-b.x)) < 1e-4",
                "abs(deval(few, 0.5) - exp(-0.5)) < 1e-2",
            ],
        );
    }
    fails(
        "s = ode45(@(t, y) -y, [0 1], 1); deval(s, 1.5)",
        "outside the interval",
    );
    fails("deval(struct('x', 1), 1)", "not a solution");
}

#[test]
fn sscanf_reads_numbers_and_words() {
    holds("x = sscanf('3 4 5', '%d');", &["x == [3; 4; 5]"]);
    holds(
        "x = sscanf('1.5,2.5,-3e2', '%f,');",
        &["x == [1.5; 2.5; -300]"],
    );
    holds("x = sscanf('x=12', 'x=%d');", &["x == 12"]);
    holds("x = sscanf('12:34:56', '%d:%d:%d')';", &["x == [12 34 56]"]);
    holds(
        "x = sscanf('1 2 3 4 5', '%d', [2 Inf]);",
        &["x == [1 3 5; 2 4 0]"],
    );
    holds("x = sscanf('ff 1A', '%x');", &["x == [255; 26]"]);
    holds("x = sscanf('12345', '%2d');", &["x == [12; 34; 5]"]);
    holds("x = sscanf('7 kg 8 kg', '%d %*s');", &["x == [7; 8]"]);
    holds(
        "x = sscanf('hello world', '%s');",
        &["strcmp(x, 'helloworld')"],
    );
    holds("x = sscanf('abc123', '%[a-z]');", &["strcmp(x, 'abc')"]);
    holds("x = sscanf('a 1', '%c %d');", &["x == [97; 1]"]);
    holds(
        "[x, n, m, k] = sscanf('1 2 z', '%d');",
        &["n == 2", "~isempty(m)", "k == 5"],
    );
    holds("x = sscanf('', '%d');", &["isempty(x)"]);
    holds("x = sscanf('1 2', 'none');", &["isempty(x)"]);
    fails("sscanf('1', '%y')", "not a conversion");
    fails("sscanf('1', '%[a')", "closing");
}
