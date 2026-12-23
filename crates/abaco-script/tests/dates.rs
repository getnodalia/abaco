// SPDX-License-Identifier: MIT OR Apache-2.0
//! `datetime`, `duration` and calendar durations. The expected values come from Python's `datetime`
//! and `dateutil`, or are facts of the calendar.
#![allow(clippy::unwrap_used, clippy::panic)]

use abaco_script::interp::{Interp, Limits};
use abaco_script::svg::figure_svg;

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

/// The texts of `expr`, joined with bars.
fn texts(expr: &str) -> String {
    run(&format!(
        "r = {expr}; c = cellstr(r(:)); disp(strjoin(c', '|'))"
    ))
}

/// The numbers of `expr`, joined with bars.
fn numbers(expr: &str) -> String {
    run(&format!("r = {expr}; disp(strjoin(cellfun(@num2str, num2cell(double(r(:)')), 'UniformOutput', false), '|'))"))
}

#[test]
fn a_date_is_made_from_numbers_text_and_other_calendars() {
    for (from, want) in [
        ("datetime(2024, 2, 29)", "29-Feb-2024"),
        ("datetime([2024 2 30])", "01-Mar-2024"),
        ("datetime(2024, 14, 1)", "01-Feb-2025"),
        ("datetime(2024, 1, 1, 25, 0, 0.5)", "02-Jan-2024 01:00:00"),
        ("datetime('2024-05-06')", "06-May-2024"),
        ("datetime('2024-05-06T07:08:09')", "06-May-2024 07:08:09"),
        ("datetime('06-May-2024 07:08:09')", "06-May-2024 07:08:09"),
        ("datetime('6/5/24', 'InputFormat', 'd/M/yy')", "06-May-2024"),
        ("datetime(739282, 'ConvertFrom', 'datenum')", "31-Jan-2024"),
        (
            "datetime(951782400, 'ConvertFrom', 'posixtime')",
            "29-Feb-2000",
        ),
        (
            "datetime(2451545, 'ConvertFrom', 'juliandate')",
            "01-Jan-2000 12:00:00",
        ),
        ("datetime(45292, 'ConvertFrom', 'excel')", "01-Jan-2024"),
        (
            "datetime(20240229, 'ConvertFrom', 'yyyymmdd')",
            "29-Feb-2024",
        ),
        ("[datetime(2024,1,1) NaT]", "01-Jan-2024|NaT"),
    ] {
        assert_eq!(texts(from), want, "{from}");
    }
}

#[test]
fn a_month_is_a_step_on_the_calendar_and_a_day_a_length() {
    for (from, want) in [
        (
            "datetime(2024,1,31) + calmonths(1:3)",
            "29-Feb-2024|31-Mar-2024|30-Apr-2024",
        ),
        ("datetime(2024,2,29) + calyears(1)", "28-Feb-2025"),
        ("datetime(2024,3,31) - calmonths(1)", "29-Feb-2024"),
        (
            "datetime(2024,1,31) + (calmonths(1) + caldays(1))",
            "01-Mar-2024",
        ),
        ("datetime(2024,1,1) + hours(36)", "02-Jan-2024 12:00:00"),
        ("datetime(2024,1,1) + 2", "03-Jan-2024"),
        ("datetime(2024,3,1) - datetime(2024,2,1)", "696:00:00"),
        ("minutes(90) + seconds(5)", "90.083 min"),
        (
            "between(datetime(2024,1,31), datetime(2025,3,1))",
            "1y 1mo 1d",
        ),
        (
            "datetime(2024,1,31):calmonths(1):datetime(2024,4,30)",
            "31-Jan-2024|29-Feb-2024|31-Mar-2024|30-Apr-2024",
        ),
    ] {
        assert_eq!(texts(from), want, "{from}");
    }
    assert_eq!(
        numbers("hours(datetime(2024,3,1) - datetime(2024,2,1))"),
        "696"
    );
    assert_eq!(numbers("hours(6) / minutes(90)"), "4");
}

#[test]
fn the_parts_of_a_date_follow_the_calendar() {
    // 31 December 2024 is a Tuesday of ISO week 1 of 2025
    let t = "datetime(2024,12,31,23,59,58.25)";
    for (f, want) in [
        ("year(%)", "2024"),
        ("quarter(%)", "4"),
        ("weekday(%)", "3"),
        ("day(%, 'dayofyear')", "366"),
        ("week(%, 'iso-weekofyear')", "1"),
        ("week(%)", "53"),
        ("second(%)", "58.25"),
        ("juliandate(datetime(2000,1,1,12,0,0))", "2451545"),
        ("posixtime(datetime(2000,2,29))", "951782400"),
        ("isweekend(datetime(2024,6,1:3))", "1|1|0"),
    ] {
        assert_eq!(numbers(&f.replace('%', t)), want, "{f}");
    }
    assert_eq!(
        texts(&format!("dateshift({t}, 'start', 'quarter')")),
        "01-Oct-2024"
    );
    assert_eq!(
        texts(&format!("dateshift({t}, 'end', 'month', 'next')")),
        "31-Jan-2025"
    );
    assert_eq!(
        run(&format!("disp(char({t}, 'eeee d MMM uuuu, hh:mm a'))")),
        "Tuesday 31 Dec 2024, 11:59 PM"
    );
}

#[test]
fn milliseconds_survive_in_far_centuries() {
    // the microseconds since 1970 of these years do not fit in a double
    assert_eq!(
        texts("datetime(5112,7,11,8,6,16.921,'Format','uuuu-MM-dd HH:mm:ss.SSS')"),
        "5112-07-11 08:06:16.921"
    );
    // a serial number holds a hundredth of a millisecond at most
    let back = "datetime(datenum(datetime(135,5,1,0,20,21)), 'ConvertFrom', 'datenum', 'Format', 'uuuu-MM-dd HH:mm:ss.SSS')";
    assert_eq!(texts(back), "0135-05-01 00:20:21.000");
    assert_eq!(
        texts("datetime(2024,1,1) + hours(24) - milliseconds(1e-5)"),
        "02-Jan-2024"
    );
}

#[test]
fn arrays_of_dates_are_indexed_changed_and_put_in_order() {
    let t = "t = datetime(2024, [3 1 2], 1); ";
    let is = |src: &str, want: &str| {
        let out = run(&format!(
            "{t}{src} c = cellstr(r(:)); disp(strjoin(c', '|'))"
        ));
        assert_eq!(out, want, "{src}");
    };
    is("r = sort(t);", "01-Jan-2024|01-Feb-2024|01-Mar-2024");
    is("r = t(t > '2024-01-15');", "01-Mar-2024|01-Feb-2024");
    is(
        "t(5) = '2025-06-07'; r = t;",
        "01-Mar-2024|01-Jan-2024|01-Feb-2024|NaT|07-Jun-2025",
    );
    is("t(1) = []; r = t;", "01-Jan-2024|01-Feb-2024");
    is(
        "t.Year = 2020; r = t;",
        "01-Mar-2020|01-Jan-2020|01-Feb-2020",
    );
    is(
        "r = [max(t) min(t) mean(t(2:3))];",
        "01-Mar-2024 00:00:00|01-Jan-2024 00:00:00|16-Jan-2024 12:00:00",
    );
    is("r = diff(sort(t));", "744:00:00|696:00:00");
    is("r = unique([t t]);", "01-Jan-2024|01-Feb-2024|01-Mar-2024");
    is(
        "r = []; for x = t, r = [r x + caldays(1)]; end",
        "02-Mar-2024|02-Jan-2024|02-Feb-2024",
    );
    is(
        "r = fillmissing([t(2) NaT t(1)], 'linear');",
        "01-Jan-2024|31-Jan-2024|01-Mar-2024",
    );
}

fn with_files() -> Interp {
    Interp::with_limits(Limits {
        files: true,
        ..Limits::default()
    })
}

fn inside(dir: &std::path::Path, name: &str) -> String {
    dir.join(name).to_string_lossy().replace('\\', "/")
}

#[test]
fn a_table_holds_dates_and_a_csv_brings_them_back() {
    let dir = std::env::temp_dir().join(format!("abaco-dates-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut i = with_files();
    let src = "t = table(datetime(2024,1,[5;20;40]) + hours(1), [1;2;3], minutes([5;NaN;7.5]), 'VariableNames', {'when','n','took'});
         t.took.Format = 'hh:mm:ss'; writetable(t, 'x.csv'); r = readtable('x.csv');
         disp(class(r.when)); disp(class(r.took)); disp(isequal(r.when, t.when)); disp(seconds(r.took)');
         g = groupsummary(table(month(t.when), t.when, 'VariableNames', {'m','w'}), 'm', 'max', 'w'); disp(char(g.max_w(1)))
         save('v.abd', 't'); u = t; clear t; load('v.abd'); disp(isequaln(t, u))"
        .replace("x.csv", &inside(&dir, "x.csv"))
        .replace("v.abd", &inside(&dir, "v.abd"));
    i.run(&src).unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let out = i.take_output();
    let lines: Vec<&str> = out
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        lines,
        [
            "datetime",
            "duration",
            "1",
            "300   NaN   450",
            "20-Jan-2024 01:00:00",
            "1"
        ]
    );
}

#[test]
fn an_ambiguous_date_in_a_file_stays_text() {
    let dir = std::env::temp_dir().join(format!("abaco-dates-amb-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("a.csv"),
        "d,e\n03/04/2024,13/04/2024\n05/06/2024,05/06/2024\n",
    )
    .unwrap();
    let mut i = with_files();
    let src = "r = readtable('a.csv'); disp(class(r.d)); disp(class(r.e)); disp(char(r.e(2)))";
    i.run(&src.replace("a.csv", &inside(&dir, "a.csv")))
        .unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(i.take_output(), "cell\ndatetime\n05-Jun-2024\n");
}

#[test]
fn what_has_no_meaning_is_refused_with_its_name() {
    for (src, want) in [
        (
            "datetime(2024,1,1) + datetime(2024,1,1)",
            "`+` does not work between",
        ),
        (
            "sum(datetime(2024,1,1:3))",
            "`sum` has no meaning for a datetime",
        ),
        ("sin(datetime(2024,1,1))", "got a 1x1 datetime"),
        ("hours(1) * hours(1)", "`*` does not work between"),
        ("datetime('hello')", "'InputFormat'"),
        ("datetime(2024,1,1,'TimeZone','Europe/Madrid')", "time zone"),
        ("[datetime(2024,1,1) hours(1)]", "cannot join"),
        ("t = datetime(2024,1,1); t.Foo", "no property `Foo`"),
        ("datetime(1e300,1,1)", "out of reach"),
        (
            "datetime(2024,1,1):seconds(1e-9):datetime(2025,1,1)",
            "limit",
        ),
        ("semilogx(datetime(2024,1,1:3), 1:3)", "logarithmic"),
        (
            "plot(datetime(2024,1,1:3), 1:3); hold on; plot(1:3, 1:3)",
            "holds dates, so numbers cannot",
        ),
        (
            "plot(datetime(2024,1,1:3), 1:3); xlim([0 1])",
            "holds dates",
        ),
        ("plot(datetime(2024,1,1:3), 1:3); axis([0 1 0 1])", "`xlim`"),
        ("bar(datetime(2024,1,1:3))", "must be numbers"),
        ("plot(1:3); datetick('x', 'qq')", "does not know the format"),
        ("plot(1:3); datetick('x', 99)", "no format with that number"),
        ("datestr(1, NaT)", "format as text or a number"),
        ("datestr(NaT, NaT)", "format as text or a number"),
        ("datevec(1e308)", "100 million days"),
        ("semilogx(1:3); datetick", "straight axes"),
    ] {
        let got = fails(src);
        assert!(got.contains(want), "{src}: {got}");
    }
}

fn drawn(src: &str) -> String {
    let mut i = Interp::new();
    i.run(src).unwrap();
    let (_, f) = i.figures.list.first().unwrap();
    figure_svg(f, 900, 500)
}

#[test]
fn an_axis_of_times_is_labelled_with_them() {
    let year = drawn("plot(datetime(2024,1,1) + caldays(0:365), 0:365)");
    for m in ["Jan 2024", "Mar 2024", "Jul 2024", "Nov 2024", "Jan 2025"] {
        assert!(year.contains(&format!(">{m}<")), "{m}");
    }
    let day = drawn("plot(datetime(2024,1,1) + hours(0:12), 0:12)");
    assert!(day.contains(">02:00<") && day.contains(">12:00<"));
    let long = drawn("plot(minutes(0:100), 0:100)");
    assert!(long.contains(">20 min<") && long.contains(">100 min<"));
    let vertical = drawn("plot(1:3, datetime(2020:2022, 1, 1))");
    assert!(vertical.contains(">Jan 2021<"));
}

#[test]
fn datetick_turns_serial_numbers_into_dates_and_goes_on_taking_them() {
    let src = "plot(datenum(2024,3,1:15), 1:15); datetick('x', 'dd/mm'); hold on; \
               plot(datenum(2024,3,1:15), 15:-1:1); xlim(datenum(2024,3,[1 15]));";
    let out = drawn(src);
    assert!(out.contains("/03<"), "{out}");
    assert_eq!(
        run(&format!("{src} x = xlim; disp(x - datenum(2024,3,1))")),
        "   0   14"
    );
}

#[test]
fn junk_never_panics() {
    let odd = [
        "NaT",
        "datetime(271000,12,31)",
        "[NaT datetime(2024,1,1)]",
        "seconds(Inf)",
        "-hours(NaN)",
        "calmonths(1e8)",
        "repmat(NaT,0,3)",
        "datetime(-5,1,1)",
        "1e308",
        "'x'",
        "{}",
        "'uuuu'",
    ];
    let names = [
        "datetime",
        "duration",
        "calendarDuration",
        "between",
        "dateshift",
        "caldiff",
        "split",
        "isbetween",
        "datestr",
        "datevec",
        "char",
        "sort",
        "unique",
        "linspace",
        "colon",
        "plus",
        "minus",
        "mod",
        "round",
        "mean",
        "std",
        "plot",
        "bar",
        "xlim",
        "datetick",
        "table",
        "interp1",
        "convertTo",
        "week",
        "day",
        "timeofday",
        "num2str",
        "histc",
        "groupsummary",
    ];
    let mut i = Interp::new();
    for f in names {
        for a in odd {
            for b in odd {
                let _ = i.run(&format!("try, {f}({a}, {b}); catch, end"));
                let _ = i.run(&format!("try, {f}({a}); catch, end"));
            }
        }
    }
}
