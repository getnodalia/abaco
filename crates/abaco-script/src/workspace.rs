// SPDX-License-Identifier: MIT OR Apache-2.0
//! The variables a model's callbacks define, for block parameters to use.

use std::collections::BTreeMap;

use crate::interp::{Interp, Limits};
use crate::value::Value;

/// Real matrices by name, the form a block parameter reads.
pub type Variables = BTreeMap<String, Vec<Vec<f64>>>;

/// Runs model callbacks (`PreLoadFcn`, `InitFcn`, …) in a sandboxed interpreter that cannot touch
/// files, starting from `base`, and returns the real numeric and logical variables they leave
/// behind. A callback that fails is reported and the variables defined before the failure are
/// kept, so one unsupported line does not hide the rest of the parameters.
pub fn from_callbacks(
    base: &Variables,
    callbacks: &[(String, String)],
) -> (Variables, Vec<String>) {
    run_scripts(base, callbacks, false)
}

/// Runs scripts the person named (`abaco sim --init`): as [`from_callbacks`], but the scripts may
/// read files (`load`, `readmatrix`, other `.m` files) relative to the current folder.
pub fn from_scripts(base: &Variables, scripts: &[(String, String)]) -> (Variables, Vec<String>) {
    run_scripts(base, scripts, true)
}

fn run_scripts(
    base: &Variables,
    callbacks: &[(String, String)],
    files: bool,
) -> (Variables, Vec<String>) {
    let mut interp = Interp::with_limits(Limits {
        max_steps: 5_000_000,
        files,
        ..Limits::default()
    });
    for (name, rows) in base {
        let r = rows.len();
        let c = rows.first().map_or(0, Vec::len);
        let mut d = Vec::with_capacity(r.saturating_mul(c));
        for j in 0..c {
            for row in rows {
                d.push(row.get(j).copied().unwrap_or(0.0));
            }
        }
        if d.len() == r.saturating_mul(c) {
            interp.set(name, Value::Num(crate::value::Arr::new(r, c, d)));
        }
    }
    let mut warnings = Vec::new();
    for (name, src) in callbacks {
        if src.trim().is_empty() {
            continue;
        }
        if let Err(e) = interp.run(src) {
            warnings.push(if files {
                format!("the script {name} stopped: {e}")
            } else {
                format!("the model's {name} callback stopped: {e}")
            });
        }
    }
    let mut out = base.clone();
    for (name, v) in interp.variables() {
        let (r, c, data): (usize, usize, Vec<f64>) = match &crate::typed::plain(&v) {
            Value::Num(a) => (a.r, a.c, a.d.clone().into_vec()),
            Value::Bool(a) => (
                a.r,
                a.c,
                a.d.iter().map(|b| f64::from(u8::from(*b))).collect(),
            ),
            _ => continue,
        };
        if r.checked_mul(c) != Some(data.len()) || data.len() > 1_000_000 {
            continue;
        }
        let rows = (0..r)
            .map(|i| {
                (0..c)
                    .filter_map(|j| data.get(j * r + i).copied())
                    .collect()
            })
            .collect();
        out.insert(name, rows);
    }
    (out, warnings)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn callbacks_define_variables_and_failures_keep_what_came_before() {
        let calls = vec![
            (
                "PreLoadFcn".to_string(),
                "a = 2; b = [1 2; 3 4]; s = 'text';".to_string(),
            ),
            (
                "InitFcn".to_string(),
                "c = a * 3; nothere(1); d = 9;".to_string(),
            ),
        ];
        let (ws, warnings) = from_callbacks(&Variables::new(), &calls);
        assert_eq!(ws.get("a"), Some(&vec![vec![2.0]]));
        assert_eq!(ws.get("b"), Some(&vec![vec![1.0, 2.0], vec![3.0, 4.0]]));
        assert_eq!(ws.get("c"), Some(&vec![vec![6.0]]));
        assert!(!ws.contains_key("s") && !ws.contains_key("d"));
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("InitFcn"), "{warnings:?}");
    }

    #[test]
    fn named_scripts_may_read_files_but_callbacks_may_not() {
        let dir = std::env::temp_dir().join(format!("abaco-ws-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let data = dir.join("k.txt");
        std::fs::write(&data, "7 8\n").unwrap();
        let src = format!("v = readmatrix('{}');", data.display());
        let named = vec![("init.m".to_string(), src.clone())];
        let (ws, warnings) = from_scripts(&Variables::new(), &named);
        assert_eq!(ws.get("v"), Some(&vec![vec![7.0, 8.0]]), "{warnings:?}");
        let (ws, warnings) = from_callbacks(&Variables::new(), &named);
        assert!(!ws.contains_key("v") && warnings.len() == 1);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_callback_cannot_touch_files_or_run_forever() {
        let calls = vec![(
            "PreLoadFcn".to_string(),
            "x = fileread('/etc/passwd');".to_string(),
        )];
        let (ws, warnings) = from_callbacks(&Variables::new(), &calls);
        assert!(!ws.contains_key("x"));
        assert_eq!(warnings.len(), 1);
        let spin = vec![("InitFcn".to_string(), "while true\nend".to_string())];
        let (_, w) = from_callbacks(&Variables::new(), &spin);
        assert_eq!(w.len(), 1, "{w:?}");
    }

    #[test]
    fn the_base_variables_are_visible_to_the_callbacks() {
        let mut base = Variables::new();
        base.insert("k".into(), vec![vec![5.0]]);
        let (ws, _) = from_callbacks(&base, &[("InitFcn".into(), "m = k + 1;".into())]);
        assert_eq!(ws.get("m"), Some(&vec![vec![6.0]]));
        assert_eq!(ws.get("k"), Some(&vec![vec![5.0]]));
    }
}
