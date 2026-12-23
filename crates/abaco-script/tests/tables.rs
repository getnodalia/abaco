// SPDX-License-Identifier: MIT OR Apache-2.0
//! `table`: making, reading, changing, sorting, grouping, joining and files. The expected values
//! come from the same operations in pandas, or are worked out by hand.
#![allow(clippy::unwrap_used, clippy::panic)]

use abaco_script::interp::{Interp, Limits};

fn run(src: &str) -> String {
    let mut i = Interp::new();
    if let Err(e) = i.run(src) {
        panic!("{e}\n{src}");
    }
    i.take_output().trim_end().to_string()
}

fn fails(src: &str) -> String {
    match Interp::new().run(src) {
        Ok(_) => panic!("this should fail: {src}"),
        Err(e) => e.message,
    }
}

const T: &str = "t = table({'Ana';'Luis';'Eva';'Leo'}, [31;50;NaN;40], [true;false;true;false], \
                 'VariableNames', {'name','age','smokes'});\n";

/// Runs `src` after making `t`, and gives `r` as JSON.
fn json(src: &str) -> String {
    run(&format!("{T}{src}\ndisp(jsonencode(r))"))
}

fn is(src: &str, want: &str) {
    assert_eq!(json(src), want, "{src}");
}

#[test]
fn a_table_is_read_by_variable_by_row_and_by_name() {
    is("r = t.age(2);", "50");
    is("r = t{2, 'age'};", "50");
    is("r = t.(1){3};", "\"Eva\"");
    is(
        "r = t(t.age > 35, {'name','age'});",
        r#"[{"name":"Luis","age":50},{"name":"Leo","age":40}]"#,
    );
    is("r = [height(t) width(t) size(t) numel(t)];", "[4,3,4,3,12]");
    is("r = t(end, 1);", r#"[{"name":"Leo"}]"#);
    is(
        "t.Properties.RowNames = {'a','b','c','d'}; r = t{{'d','b'}, 'age'};",
        "[40,50]",
    );
    is(
        "r = strjoin(t.Properties.VariableNames, ',');",
        "\"name,age,smokes\"",
    );
}

#[test]
fn a_table_is_shown_with_its_names() {
    let out = run(&format!("{T}t(1:2, 1:2)"));
    assert!(out.contains("2x2 table"), "{out}");
    assert!(out.contains("{'Luis'}     50"), "{out}");
}

#[test]
fn assignment_changes_adds_and_deletes() {
    is("t.age(3) = 7; r = t.age';", "[31,50,7,40]");
    is("t{:, 'age'} = 1; r = t.age';", "[1,1,1,1]");
    is("t(2,:) = []; r = t.name';", r#"["Ana","Eva","Leo"]"#);
    is("t.age = []; r = width(t);", "2");
    is("t.next = t.age + 1; r = t.next(1);", "32");
    is(
        "t = t(1:2, {'name','age'}); t(3,:) = {'Zoe', 9}; r = t;",
        r#"[{"name":"Ana","age":31},{"name":"Luis","age":50},{"name":"Zoe","age":9}]"#,
    );
    // past the last row, the other variables are filled
    is(
        "t.age(6) = 4; r = [height(t) t.age(5) t.smokes(6)];",
        "[6,0,0]",
    );
    is("t = [t(1,:); t(4,:)]; r = t.age';", "[31,40]");
    is(
        "s.d = t; s.d.age(1) = 0; r = [s.d.age(1) t.age(1)];",
        "[0,31]",
    );
}

#[test]
fn a_wrong_change_leaves_the_table_as_it_was() {
    let out = run(&format!(
        "{T}u = t; try; t.age(2) = []; catch; end; try; t.age = [1;2]; catch; end; \
         try; t(1,:) = {{1,2}}; catch; end; disp(isequaln(t, u))"
    ));
    assert_eq!(out, "1");
    assert!(fails(&format!("{T}t.agee")).contains("age"));
    assert!(fails(&format!("{T}t{{9, 1}}")).contains("row 9"));
    assert!(fails(&format!("{T}t.x = [1;2];")).contains("one row per row"));
}

#[test]
fn sorting_puts_missing_values_last_going_up() {
    is(
        "r = sortrows(t, 'age').name';",
        r#"["Ana","Leo","Luis","Eva"]"#,
    );
    is(
        "[~, r] = sortrows(t, {'smokes','age'}, {'descend','ascend'}); r = r';",
        "[1,3,4,2]",
    );
}

#[test]
fn groups_are_summarised_without_the_missing_values() {
    is(
        "r = groupsummary(t, 'smokes', {'mean','nummissing'}, 'age');",
        r#"[{"smokes":false,"GroupCount":2,"mean_age":45,"nummissing_age":0},{"smokes":true,"GroupCount":2,"mean_age":31,"nummissing_age":1}]"#,
    );
    is(
        "r = varfun(@max, t, 'InputVariables', 'age', 'GroupingVariables', 'smokes').max_age';",
        "[50,31]",
    );
    is(
        "[g, id] = findgroups(t.smokes); r = splitapply(@(x) sum(x), [1;2;3;4], g)';",
        "[6,4]",
    );
    is("r = rowfun(@(a, s) a*s, t, 'InputVariables', {'age','smokes'}, 'OutputFormat', 'uniform')';", "[31,0,null,0]");
}

#[test]
fn joins_match_every_pair_and_never_a_missing_key() {
    let ab = "a = table([1;2;2;NaN], [10;20;21;99], 'VariableNames', {'k','x'}); \
              b = table([2;3;NaN], {'p';'q';'z'}, 'VariableNames', {'k','y'}); ";
    is(
        &format!("{ab} r = innerjoin(a, b);"),
        r#"[{"k":2,"x":20,"y":"p"},{"k":2,"x":21,"y":"p"}]"#,
    );
    is(
        &format!("{ab} r = outerjoin(a, b, 'MergeKeys', true);"),
        r#"[{"k":1,"x":10,"y":""},{"k":2,"x":20,"y":"p"},{"k":2,"x":21,"y":"p"},{"k":3,"x":null,"y":"q"},{"k":null,"x":99,"y":""},{"k":null,"x":null,"y":"z"}]"#,
    );
    is(
        &format!("{ab} r = strjoin(outerjoin(a, b).Properties.VariableNames, ',');"),
        "\"k_a,x,k_b,y\"",
    );
}

#[test]
fn stack_and_unstack_undo_each_other() {
    is(
        "w = table([1;2], [3;4], [5;6], 'VariableNames', {'id','p','q'}); \
         s = stack(w, {'p','q'}, 'NewDataVariableName', 'v', 'IndexVariableName', 'which'); \
         r = isequal(unstack(s, 'v', 'which'), w) && height(s) == 4;",
        "true",
    );
}

fn with_files(src: &str) -> String {
    let mut i = Interp::with_limits(Limits {
        files: true,
        ..Limits::default()
    });
    if let Err(e) = i.run(src) {
        panic!("{e}\n{src}");
    }
    i.take_output().trim_end().to_string()
}

#[test]
fn csv_files_keep_quotes_line_ends_and_missing_values() {
    let dir = std::env::temp_dir().join(format!("abaco-tables-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a.csv");
    let g = dir.join("b.csv");
    // a quoted empty field is missing, and does not turn the numbers into text
    std::fs::write(
        &f,
        "\"my name\",t,id\n\"\",\"he said \"\"hi\"\"\",\"007\"\n2.5,\"two\nlines\",\"010\"\n",
    )
    .unwrap();
    let (f, g) = (f.display(), g.display());
    let out = with_files(&format!(
        "r = readtable('{f}'); disp(jsonencode(r)); writetable(r, '{g}'); \
         disp(isequaln(readtable('{g}'), r)); \
         writetable(r, '{g}', 'Delimiter', ';'); disp(isequaln(readtable('{g}'), r)); \
         save('{g}.abd', 'r'); q = load('{g}.abd'); disp(isequaln(q.r, r))"
    ));
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(
        out,
        "[{\"myName\":null,\"t\":\"he said \\\"hi\\\"\",\"id\":\"007\"},\
         {\"myName\":2.5,\"t\":\"two\\nlines\",\"id\":\"010\"}]\n1\n1\n1"
    );
}

#[test]
fn a_heading_may_have_a_blank_name() {
    let f = std::env::temp_dir().join(format!("abaco-index-{}.csv", std::process::id()));
    std::fs::write(&f, ",x\n0,5\n1,6\n").unwrap();
    let out = with_files(&format!(
        "r = readtable('{}'); disp(mat2str(r.x')); disp(height(r))",
        f.display()
    ));
    std::fs::remove_file(&f).unwrap();
    assert_eq!(out, "[5 6]\n2");
}

#[test]
fn set_functions_keep_the_order_asked_for_and_give_positions() {
    is(
        "[c, i] = setdiff([5 3 1 5], 3, 'stable'); r = [c i'];",
        "[5,1,1,3]",
    );
    is(
        "[~, i, j] = unique({'z','b','a','b'}); r = [i' j'];",
        "[3,2,1,3,2,1,2]",
    );
    is(
        "[~, i, j] = intersect({'a','b'}, {'b','c','b'}); r = [i j];",
        "[2,1]",
    );
    is("[~, i, j] = union([1;5], [7;1]); r = [i' j'];", "[1,2,1]");
    is(
        "r = ismember([1 2; 3 4], [3 4; 9 9], 'rows')';",
        "[false,true]",
    );
    is("r = union({'b'}, {'c','a'}, 'stable');", r#"["b","c","a"]"#);
    is(
        "r = [numel(unique([NaN NaN])) ismember(NaN, NaN)];",
        "[2,0]",
    );
    is("r = class(setdiff(int8([1 2]), 2));", "\"int8\"");
    assert!(fails("setdiff([1 2], 1, 'bogus')").contains("bogus"));
}

#[test]
fn an_empty_array_cannot_grow_past_the_limit() {
    // both asked for gigabytes and aborted the program before 0.45.0
    assert!(fails("x = []; x(1e9) = 3;").contains("limit"));
    assert!(fails("x = {}; x{1e9} = 3;").contains("limit"));
    assert_eq!(run("x = []; x(3) = 1; disp(mat2str(x))"), "[0 0 1]");
}
