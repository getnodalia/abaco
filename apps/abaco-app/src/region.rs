// SPDX-License-Identifier: MIT OR Apache-2.0
//! The decimal mark of the system's region, for the numbers the window shows and reads in its own
//! fields. Notebooks, scripts and files keep the point: there a comma separates things.

use std::sync::atomic::{AtomicU32, Ordering};

static DECIMAL: AtomicU32 = AtomicU32::new('.' as u32);

/// Takes the decimal mark from the system. Called once, when the window starts.
pub fn follow_system() -> char {
    let decimal = nodalia_region::system().decimal;
    DECIMAL.store(u32::from(decimal), Ordering::Relaxed);
    decimal
}

fn decimal() -> char {
    char::from_u32(DECIMAL.load(Ordering::Relaxed)).unwrap_or('.')
}

/// A formatted number, or a text holding some, as the region writes it.
#[must_use]
pub fn shown(text: &str) -> String {
    with_mark(text, decimal())
}

fn with_mark(text: &str, mark: char) -> String {
    if mark == '.' {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut digit = false;
    while let Some(c) = chars.next() {
        if c == '.' && digit && chars.peek().is_some_and(char::is_ascii_digit) {
            out.push(mark);
        } else {
            out.push(c);
        }
        digit = c.is_ascii_digit();
    }
    out
}

/// What a person typed in a number field, with the point the parsers read. A comma is taken as the
/// decimal mark only when the whole text is then one number.
#[must_use]
pub fn typed(text: &str) -> String {
    let t = text.trim();
    if t.matches(',').count() == 1 && !t.contains('.') {
        let pointed = t.replace(',', ".");
        if pointed.parse::<f64>().is_ok() {
            return pointed;
        }
    }
    t.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_take_the_region_mark() {
        assert_eq!(with_mark("12.5 ms", ','), "12,5 ms");
        assert_eq!(with_mark("-1.5e-3", ','), "-1,5e-3");
        assert_eq!(with_mark("v. 2 of x.y", ','), "v. 2 of x.y");
        assert_eq!(with_mark("12.5", '.'), "12.5");
    }

    #[test]
    fn a_typed_comma_is_a_decimal_mark() {
        assert_eq!(typed(" 0,01 "), "0.01");
        assert_eq!(typed("2,5e3"), "2.5e3");
        assert_eq!(typed("1,2,3"), "1,2,3");
        assert_eq!(typed("a,b"), "a,b");
        assert_eq!(typed("10"), "10");
    }
}
