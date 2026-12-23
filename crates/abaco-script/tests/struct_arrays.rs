// SPDX-License-Identifier: MIT OR Apache-2.0
//! Struct arrays, `containers.Map`, JSON and assignment through nested places.
#![allow(clippy::unwrap_used, clippy::panic)]

use abaco_script::interp::Interp;

fn run(src: &str) -> String {
    let mut i = Interp::new();
    if let Err(e) = i.run(src) {
        panic!("{e}\n{src}");
    }
    i.take_output().trim_end().to_string()
}

fn fails(src: &str) -> (String, String) {
    match Interp::new().run(src) {
        Ok(_) => panic!("this should fail: {src}"),
        Err(e) => (e.id, e.message),
    }
}

#[test]
fn end_counts_the_place_that_is_being_assigned() {
    // these wrote over element 1 before 0.43.0
    assert_eq!(
        run("s.x = [1 2 3]; s.x(end+1) = 9; disp(mat2str(s.x))"),
        "[1 2 3 9]"
    );
    assert_eq!(
        run("c = {1, [5 6]}; c{2}(end+1) = 7; disp(mat2str(c{2}))"),
        "[5 6 7]"
    );
    assert_eq!(
        run("s.a.b = {1}; s.a.b{end+1} = 2; s.a.b{end}(end+1) = 3; disp(mat2str(s.a.b{2}))"),
        "[2 3]"
    );
    assert_eq!(
        run("s(2).x = [4 5]; s(2).x(end) = 0; disp(mat2str(s(2).x))"),
        "[4 0]"
    );
    assert_eq!(run("s.new(end+1) = 1; disp(s.new)"), "1");
}

#[test]
fn nested_places_delete_and_keep_the_field_order() {
    assert_eq!(
        run("s.x = [1 2 3]; s.x(2) = []; disp(mat2str(s.x))"),
        "[1 3]"
    );
    assert_eq!(
        run("s.a.p = 1; s.b = 2; s.a.q = 3; disp(strjoin(fieldnames(s)', ','))"),
        "a,b"
    );
}

#[test]
fn struct_arrays_grow_share_fields_and_shrink() {
    assert_eq!(
        run("s(3).x = 7; s(1).y = 2; fprintf('%d %d %d %d', size(s), isempty(s(2).x), numel(fieldnames(s)))"),
        "1 3 1 2"
    );
    assert_eq!(
        run("s = struct('a', {1, 2, 3}, 'b', 'k'); s(2) = []; disp(mat2str([s.a])); disp([s.b])"),
        "[1 3]\nkk"
    );
    // back to one element it is a plain struct again
    assert_eq!(
        run("s = struct('a', {1, 2}); s(1) = []; s.a = 5; disp(s.a)"),
        "5"
    );
    assert_eq!(
        run("s = struct('a', {}); fprintf('%d %d ', size(s)); s(end+1).a = 1; disp(numel(s))"),
        "0 0 1"
    );
    assert_eq!(run("s = struct([]); s(2).k = 1; disp(numel(s))"), "2");
}

#[test]
fn fields_of_an_array_are_lists() {
    assert_eq!(
        run("s = struct('a', {1, 2, 3}); [s.a] = deal(0); [s(2:3).a] = deal(7, 8); disp(mat2str([s.a]))"),
        "[0 7 8]"
    );
    assert_eq!(
        run("s = struct('n', {'b', 'a'}); [~, k] = sort({s.n}); s = s(k); disp([s.n])"),
        "ab"
    );
    assert_eq!(
        run("s = struct('a', {1, 5, 9}); t = s([s.a] > 2); disp(mat2str([t.a]))"),
        "[5 9]"
    );
    assert_eq!(
        run("s = struct('a', {1, 2}); for e = s, fprintf('%d;', e.a); end"),
        "1;2;"
    );
    assert_eq!(
        run("s = struct('a', {1, 2}); disp(mat2str(arrayfun(@(e) e.a * 2, s)))"),
        "[2 4]"
    );
    let (id, m) = fails("s = struct('a', {1, 2}); y = s.a + 1;");
    assert_eq!(id, "Abaco:value", "{m}");
    let (_, m) = fails("s = struct('a', {1, 2}); s.a = 1;");
    assert!(m.contains("deal"), "{m}");
}

#[test]
fn joining_needs_the_same_fields_in_any_order() {
    assert_eq!(
        run("a = struct('x', 1, 'y', 2); b = struct('y', 4, 'x', 3); s = [a b]; disp(mat2str([s.x])); disp(size([a; b], 1))"),
        "[1 3]\n2"
    );
    assert_eq!(fails("[struct('x', 1) struct('z', 1)];").0, "Abaco:struct");
    assert_eq!(
        fails("s = struct('x', 1); s(2) = struct('z', 1);").0,
        "Abaco:struct"
    );
    assert_eq!(fails("s = struct('x', 1); s(2) = 5;").0, "Abaco:type");
    assert_eq!(fails("x = [1 2]; x(2).a = 5;").0, "Abaco:type");
    // the variable is untouched after a refused assignment
    assert_eq!(
        run(
            "s = struct('x', {1, 2}); try, s(3) = struct('z', 1); catch, end; disp(mat2str([s.x]))"
        ),
        "[1 2]"
    );
}

#[test]
fn cells_and_structs_convert_both_ways() {
    assert_eq!(
        run("s = cell2struct({1 2; 'a' 'b'}, {'n', 't'}, 1); disp([s.t]); c = struct2cell(s); disp(size(c))"),
        "ab\n   2   2"
    );
    assert_eq!(
        run("s = cell2struct({1 'a'; 2 'b'; 3 'c'}, {'n', 't'}, 2); disp(mat2str(size(s))); disp(s(3).t)"),
        "[3 1]\nc"
    );
    assert_eq!(
        run("s = orderfields(struct('b', {1, 2}, 'a', 3)); disp(strjoin(fieldnames(s)', ','))"),
        "a,b"
    );
    assert_eq!(
        run("s = rmfield(struct('a', {1, 2}, 'b', 0, 'c', 0), {'b', 'c'}); disp(isfield(s, {'a', 'b'}))"),
        "   1   0"
    );
    assert_eq!(
        run("a = struct('x', {1, 2}); b = a; disp(isequal(a, b)); b(2).x = 0; disp(isequal(a, b))"),
        "1\n0"
    );
}

#[test]
fn a_map_is_a_handle_with_sorted_keys() {
    assert_eq!(
        run("m = containers.Map; m('b') = 2; m('a') = [1 2]; n = m; n('c') = 3; disp(m.Count); disp(strjoin(keys(m), ','))"),
        "3\na,b,c"
    );
    assert_eq!(
        run("function add(m), m('k') = 1; end\nm = containers.Map(); add(m); disp(m.isKey('k'))"),
        "1"
    );
    assert_eq!(
        run("m = containers.Map({'x', 'y'}, [10 20]); m('x') = m('x') + 1; v = values(m, {'y', 'x'}); disp([v{:}]); disp(m.ValueType)"),
        "   20   11\ndouble"
    );
    assert_eq!(
        run("m = containers.Map('KeyType', 'double', 'ValueType', 'any'); m(3) = 'c'; m(-1) = 'a'; k = m.keys; disp([k{:}]); remove(m, 3); disp(length(m))"),
        "   -1   3\n1"
    );
    assert_eq!(
        run("a = containers.Map({'x'}, {1}); b = containers.Map({'x', 'y'}, {5, 6}); c = [a; b]; disp(c('x')); disp(a('x')); disp(c.Count)"),
        "5\n1\n2"
    );
    assert_eq!(
        run("m = containers.Map; m('r') = struct('v', 1); m('r').v(end+1) = 2; disp(mat2str(m('r').v))"),
        "[1 2]"
    );
}

#[test]
fn a_map_says_what_is_wrong() {
    assert_eq!(fails("m = containers.Map; m('no')").0, "Abaco:key");
    assert_eq!(fails("m = containers.Map; m(1) = 2;").0, "Abaco:map");
    assert_eq!(
        fails("m = containers.Map('a', 1); m('b') = 'text';").0,
        "Abaco:map"
    );
    assert_eq!(
        fails("m = containers.Map({'a', 'b'}, {1});").0,
        "Abaco:size"
    );
    assert_eq!(
        fails("m = containers.Map({'a', 1}, {1, 2});").0,
        "Abaco:map"
    );
    assert_eq!(
        fails("m = containers.Map({'a'}, {1}); remove(m, {'a', 'z'});").0,
        "Abaco:key"
    );
    assert_eq!(fails("m = containers.Map; m('self') = {m};").0, "Abaco:map");
    assert_eq!(
        fails("a = containers.Map; b = containers.Map; a('b') = b; b('a') = a;").0,
        "Abaco:map"
    );
}

#[test]
fn a_long_chain_of_maps_is_dropped_without_running_out_of_stack() {
    let src = "m = containers.Map; first = m; for k = 1:20000, n = containers.Map; m('n') = n; m = n; end; clear first; disp(m.Count)";
    assert_eq!(run(src), "0");
}

#[test]
fn json_takes_the_shapes_of_the_language() {
    assert_eq!(
        run("j = jsondecode('{\"a\":[1,null,3],\"b\":[{\"x\":1},{\"x\":2}],\"m\":[[1,2],[3,4]],\"3k\":true}'); disp(mat2str(j.a')); disp(mat2str([j.b.x])); disp(mat2str(j.m)); disp(j.x3k)"),
        "[1 NaN 3]\n[1 2]\n[1 2;3 4]\n1"
    );
    assert_eq!(
        run("disp(jsonencode(struct('p', {1, 'a\"b'}))); disp(jsonencode({[], true, NaN, [1 2; 3 4]})); disp(jsonencode(int64(9007199254740993)))"),
        "[{\"p\":1},{\"p\":\"a\\\"b\"}]\n[[],true,null,[[1,2],[3,4]]]\n9007199254740992"
    );
    assert_eq!(
        run("m = containers.Map({'b c', 'a'}, {1, 'z'}); disp(jsonencode(m))"),
        "{\"a\":\"z\",\"b c\":1}"
    );
    for bad in [
        "",
        "{",
        "[1,]",
        "01",
        "1.",
        "tru",
        "\"a",
        "{\"a\" 1}",
        "[1] 2",
        "\"\\ud800\"",
        "\"\\x\"",
    ] {
        let mut i = Interp::new();
        i.set("t", abaco_script::value::Value::text(bad));
        assert_eq!(
            i.run("jsondecode(t);").unwrap_err().id,
            "Abaco:json",
            "{bad}"
        );
    }
    let mut i = Interp::new();
    i.set("t", abaco_script::value::Value::text("[".repeat(100_000)));
    assert_eq!(i.run("jsondecode(t);").unwrap_err().id, "Abaco:json");
}

#[test]
fn hostile_uses_are_errors() {
    for src in [
        "s(1e9).x = 1;",
        "s = struct('a', {1, 2}); s(0).a = 1;",
        "s = struct('a', {1, 2}); s(1.5)",
        "s = struct('a', {1, 2}); s(5)",
        "s = struct('a', {1, 2}); s(1, 2, 3)",
        "s = struct('a', {1, 2}); s{1}",
        "s = struct('a', {1, 2}); s + 1",
        "s = struct('a', {1, 2}); s(1)(2) = 1;",
        "s = struct('a', {1, 2}); s(1:2).a = 1;",
        "s = struct('a', {1, 2}, 'b', {1, 2, 3});",
        "s = struct('a');",
        "cell2struct({1, 2, 3}, {'a', 'b'}, 1);",
        "cell2struct({1, 2}, {'a', 'a'}, 2);",
        "m = containers.Map; m{1}",
        "m = containers.Map; m + 1",
        "m = containers.Map; m.x = 1;",
        "m = containers.Map; m();",
        "m = containers.Map(1, 2, 3);",
        "m = containers.Map('KeyType', 'cell', 'ValueType', 'any');",
        "m = containers.Map; [m m];",
        "keys(3);",
    ] {
        fails(src);
    }
}
