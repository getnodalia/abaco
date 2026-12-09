// SPDX-License-Identifier: MIT OR Apache-2.0
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
//! MAT-files written by other programs. Point `ABACO_MAT_CORPUS` at a folder of `.mat` files
//! (the files MATLAB, Octave and SciPy ship as test data are a good one): every file must either
//! be read, or refused with an error; a file that reads must survive being written at each
//! level and read back as the same variables. Skipped when the variable is not set.

use abaco_formats::mat::{self, MatFile, MatVersion};

#[test]
fn files_from_other_programs_read_and_survive_a_round_trip() {
    let Some(dir) = std::env::var_os("ABACO_MAT_CORPUS") else {
        eprintln!("skipped: ABACO_MAT_CORPUS is not set");
        return;
    };
    let (mut read, mut refused) = (0, Vec::new());
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "mat") {
            continue;
        }
        let bytes = std::fs::read(&path).unwrap();
        let file = match mat::read(&bytes) {
            Ok(f) => f,
            Err(e) => {
                refused.push(format!(
                    "{}: {e}",
                    path.file_name().unwrap().to_string_lossy()
                ));
                continue;
            }
        };
        read += 1;
        for version in [MatVersion::V6, MatVersion::V7, MatVersion::V73] {
            let out = MatFile {
                version,
                description: file.description.clone(),
                vars: file.vars.clone(),
            };
            let Ok(bytes) = mat::write(&out) else {
                // Opaque values (function handles, objects) cannot be written back.
                continue;
            };
            let back = mat::read(&bytes).unwrap_or_else(|e| {
                panic!("{path:?}: what we wrote as {version:?} does not read: {e}")
            });
            assert_eq!(back.vars.len(), file.vars.len(), "{path:?} {version:?}");
            // Variables are compared by name: HDF5 lists a file's variables in name order.
            for (name, v1) in &file.vars {
                let v2 = back.vars.iter().find(|(n, _)| n == name).map(|(_, v)| v);
                assert!(
                    v2.is_some_and(|v2| same(v1, v2)),
                    "{path:?} {version:?}: variable {name} changed"
                );
            }
        }
    }
    eprintln!("read {read} files; refused {}:", refused.len());
    for r in &refused {
        eprintln!("  {r}");
    }
    assert!(read > 0, "no MAT-file could be read");
}

/// Equal, except that NaN equals NaN and a sparse or struct may come back with its fields in
/// the same order (which `==` already checks).
fn same(a: &mat::MatValue, b: &mat::MatValue) -> bool {
    use mat::MatValue::*;
    match (a, b) {
        (
            Numeric {
                class: c1,
                dims: d1,
                re: r1,
                im: i1,
            },
            Numeric {
                class: c2,
                dims: d2,
                re: r2,
                im: i2,
            },
        ) => {
            c1 == c2
                && d1 == d2
                && eq_f(r1, r2)
                && match (i1, i2) {
                    (Some(x), Some(y)) => eq_f(x, y),
                    (None, None) => true,
                    _ => false,
                }
        }
        (
            Cell {
                dims: d1,
                items: i1,
            },
            Cell {
                dims: d2,
                items: i2,
            },
        ) => d1 == d2 && i1.len() == i2.len() && i1.iter().zip(i2).all(|(x, y)| same(x, y)),
        (
            Struct {
                class_name: c1,
                dims: d1,
                fields: f1,
                values: v1,
            },
            Struct {
                class_name: c2,
                dims: d2,
                fields: f2,
                values: v2,
            },
        ) => {
            c1 == c2
                && d1 == d2
                && f1 == f2
                && v1.len() == v2.len()
                && v1.iter().zip(v2).all(|(x, y)| same(x, y))
        }
        _ => a == b,
    }
}

fn eq_f(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x == y || (x.is_nan() && y.is_nan()))
}

// ---- small files written by hand, for what other programs have been seen to write ----------

fn pad8(mut v: Vec<u8>) -> Vec<u8> {
    while !v.len().is_multiple_of(8) {
        v.push(0);
    }
    v
}

fn element(ty: u32, data: &[u8]) -> Vec<u8> {
    let mut v = ty.to_le_bytes().to_vec();
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(&pad8(data.to_vec()));
    v
}

fn ints(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A level 5 file with one variable whose body is `parts`.
fn level5(name: &str, flags: u32, dims: &[u32], parts: &[Vec<u8>]) -> Vec<u8> {
    // Sizes above what an int32 holds are stored as unsigned.
    let dims_ty = if dims.iter().any(|&d| d > i32::MAX as u32) {
        7
    } else {
        5
    };
    let mut body = element(6, &ints(&[flags, 0]));
    body.extend(element(dims_ty, &ints(dims)));
    body.extend(element(1, name.as_bytes()));
    for p in parts {
        body.extend_from_slice(p);
    }
    let mut file = vec![b' '; 116];
    file.extend_from_slice(&[0; 8]);
    file.extend_from_slice(&[0, 1, b'I', b'M']);
    file.extend(element(14, &body));
    file
}

#[test]
fn a_sparse_logical_matrix_with_one_byte_per_value_under_a_double_tag_reads() {
    // MATLAB-era writers stored the values of a sparse logical matrix as bytes but tagged them
    // miDOUBLE; five values, five bytes.
    let file = level5(
        "s",
        0x0205,
        &[5, 4],
        &[
            element(5, &ints(&[0, 0, 0, 1, 2])),
            element(5, &ints(&[0, 1, 2, 5, 5])),
            element(9, &[1, 1, 1, 1, 1]),
        ],
    );
    let f = mat::read(&file).unwrap();
    match &f.vars[0].1 {
        mat::MatValue::Sparse {
            rows,
            cols,
            re,
            logical,
            ..
        } => {
            assert_eq!(
                (*rows, *cols, re.as_slice(), *logical),
                (5, 4, &[1.0; 5][..], true)
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_one_by_one_char_array_with_no_characters_reads_as_a_blank() {
    // SciPy reads the real file `nasty_duplicate_fieldnames.mat` (which has such arrays) as a
    // space; an earlier version of this reader gave a NUL.
    let file = level5("c", 4, &[1, 1], &[element(4, &[])]);
    let f = mat::read(&file).unwrap();
    assert_eq!(
        f.vars[0].1,
        mat::MatValue::Char {
            dims: vec![1, 1],
            data: vec![32]
        }
    );
}

#[test]
fn a_matlab_object_has_no_dimensions_and_is_kept_by_class_name() {
    // A MATLAB `string` is stored as an opaque object: flags, name, "MCOS", its class, and a
    // reference array. There is no dimensions element, so nothing may be measured.
    let mut body = element(6, &ints(&[17, 0]));
    body.extend(element(1, b"s"));
    body.extend(element(1, b"MCOS"));
    body.extend(element(1, b"string"));
    body.extend(element(6, &ints(&[0xdd00_0000, 2, 1, 1, 1, 1])));
    let mut file = vec![b' '; 116];
    file.extend_from_slice(&[0; 8]);
    file.extend_from_slice(&[0, 1, b'I', b'M']);
    file.extend(element(14, &body));
    let f = mat::read(&file).unwrap();
    assert!(
        matches!(f.vars[0].1, mat::MatValue::Opaque { .. }),
        "{:?}",
        f.vars[0].1
    );
}
