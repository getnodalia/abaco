// SPDX-License-Identifier: MIT OR Apache-2.0
//! Colouring for the cell editor: which part of a line is a number, a unit, a function, a
//! comment. It reads text and returns ranges; the window picks the colours.

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Token {
    Space,
    Comment,
    Number,
    /// A name that is a unit where a unit is expected (after a number, after `->`).
    Unit,
    /// A built-in function, or a name followed by `(`.
    Function,
    Keyword,
    Name,
    String,
    Punct,
}

/// The byte offset after the longest run of chars from `from` that satisfy `keep`.
fn run(text: &str, from: usize, keep: impl Fn(char) -> bool) -> usize {
    let rest = text.get(from..).unwrap_or("");
    rest.char_indices()
        .find(|&(_, c)| !keep(c))
        .map_or(text.len(), |(i, _)| from + i)
}

fn string_end(text: &str, start: usize) -> usize {
    // Up to the closing quote, or the end of the line when there is none.
    let body = start + 1;
    let rest = text.get(body..).unwrap_or("");
    for (i, c) in rest.char_indices() {
        if c == '"' {
            return body + i + 1;
        }
        if c == '\n' {
            return body + i;
        }
    }
    text.len()
}

fn number_end(text: &str, start: usize) -> usize {
    let mut end = run(text, start, |c| c.is_ascii_digit() || c == '.' || c == '_');
    // An exponent: `1.5e-3`, but `1e` followed by a name is `1*e`.
    let rest = text.get(end..).unwrap_or("");
    let mut it = rest.chars();
    if matches!(it.next(), Some('e' | 'E')) {
        let mut at = end + 1;
        if matches!(it.clone().next(), Some('+' | '-')) {
            it.next();
            at += 1;
        }
        if it.next().is_some_and(|d| d.is_ascii_digit()) {
            end = run(text, at, |c| c.is_ascii_digit() || c == '_');
        }
    }
    end
}

/// The tokens of `text`, covering it completely and in order, split at char boundaries.
pub fn tokens(text: &str) -> Vec<(Range<usize>, Token)> {
    let mut out: Vec<(Range<usize>, Token)> = Vec::new();
    let mut at = 0;
    // A unit may follow: after a number, a unit, `->`, `to`, or an operator inside a unit.
    let mut expect_unit = false;
    let mut after_unit = false;
    while let Some(c) = text.get(at..).and_then(|r| r.chars().next()) {
        let start = at;
        let next_char = text
            .get(start + c.len_utf8()..)
            .and_then(|r| r.chars().next());
        let (end, kind) = if c == '#' {
            (run(text, start, |n| n != '\n'), Token::Comment)
        } else if c.is_whitespace() {
            (run(text, start, char::is_whitespace), Token::Space)
        } else if c == '"' {
            (string_end(text, start), Token::String)
        } else if c.is_ascii_digit() || (c == '.' && next_char.is_some_and(|n| n.is_ascii_digit()))
        {
            (number_end(text, start), Token::Number)
        } else if c.is_alphabetic() || c == '_' || c == '°' {
            let end = run(text, start, |n| n.is_alphanumeric() || n == '_' || n == '°');
            let word = text.get(start..end).unwrap_or("");
            let call = text.get(end..).is_some_and(|r| r.starts_with('('));
            let kind = if abaco_expr::KEYWORDS.contains(&word) {
                Token::Keyword
            } else if expect_unit && nodalia_units::is_unit_name(word) {
                Token::Unit
            } else if abaco_expr::is_builtin(word) || abaco_expr::is_functional(word) || call {
                Token::Function
            } else {
                Token::Name
            };
            (end, kind)
        } else if c == '-' && next_char == Some('>') {
            (start + 2, Token::Punct)
        } else {
            (start + c.len_utf8(), Token::Punct)
        };
        at = end.max(start + c.len_utf8());
        let word = text.get(start..at).unwrap_or("");
        match kind {
            Token::Space | Token::Comment => {}
            Token::Number => {
                expect_unit = true;
                after_unit = false;
            }
            Token::Unit => {
                expect_unit = false;
                after_unit = true;
            }
            Token::Punct if word == "->" => {
                expect_unit = true;
                after_unit = false;
            }
            Token::Keyword if word == "to" => {
                expect_unit = true;
                after_unit = false;
            }
            Token::Punct if matches!(word, "*" | "/" | "^") && after_unit => {
                expect_unit = true;
            }
            _ => {
                expect_unit = false;
                after_unit = false;
            }
        }
        out.push((start..at, kind));
    }
    out
}

/// The tokens of an Ábaco Script (MATLAB's syntax), covering `text` completely and in order.
pub fn script_tokens(text: &str) -> Vec<(Range<usize>, Token)> {
    let mut out: Vec<(Range<usize>, Token)> = Vec::new();
    let mut at = 0;
    // A quote right after a value is a transpose; anywhere else it opens a string.
    let mut after_value = false;
    while let Some(c) = text.get(at..).and_then(|r| r.chars().next()) {
        let start = at;
        let rest = text.get(start..).unwrap_or("");
        let next = rest.chars().nth(1);
        let line_start = text
            .get(..start)
            .unwrap_or("")
            .rfind('\n')
            .map_or(0, |i| i + 1);
        let alone = |mark: &str| {
            let line = text.get(line_start..).unwrap_or("").lines().next();
            line.is_some_and(|l| l.trim() == mark)
        };
        let (end, kind) = if (c == '%' && alone("%{")) || (c == '#' && alone("#{")) {
            (block_comment_end(text, start), Token::Comment)
        } else if c == '%' || c == '#' {
            (run(text, start, |n| n != '\n'), Token::Comment)
        } else if rest.starts_with("...") {
            // A continuation: what follows on the line is a remark.
            (run(text, start, |n| n != '\n'), Token::Comment)
        } else if c.is_whitespace() {
            (run(text, start, char::is_whitespace), Token::Space)
        } else if c == '"' || (c == '\'' && !after_value) {
            (quoted_end(text, start, c), Token::String)
        } else if c.is_ascii_digit() || (c == '.' && next.is_some_and(|n| n.is_ascii_digit())) {
            (number_end(text, start), Token::Number)
        } else if c.is_alphabetic() || c == '_' {
            let end = run(text, start, |n| n.is_alphanumeric() || n == '_');
            let word = text.get(start..end).unwrap_or("");
            let field = text.get(..start).is_some_and(|b| b.ends_with('.'));
            let kind = if field {
                Token::Name
            } else if abaco_script::lexer::keyword(word).is_some() {
                Token::Keyword
            } else if abaco_script::interp::is_builtin(word) {
                Token::Function
            } else {
                Token::Name
            };
            (end, kind)
        } else {
            (start + c.len_utf8(), Token::Punct)
        };
        after_value = match kind {
            Token::Name | Token::Number | Token::Function | Token::String => true,
            Token::Punct => matches!(c, ')' | ']' | '}' | '\''),
            // `end'` closes an index; other keywords are never transposed.
            Token::Keyword => text.get(start..end) == Some("end"),
            _ => false,
        };
        out.push((start..end, kind));
        at = end;
    }
    out
}

/// The end of a string opened at `start`: a doubled quote is part of it, a new line is not.
fn quoted_end(text: &str, start: usize, quote: char) -> usize {
    let body = start + quote.len_utf8();
    let rest = text.get(body..).unwrap_or("");
    let mut it = rest.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '\n' {
            return body + i;
        }
        if c == quote {
            if it.peek().is_some_and(|(_, n)| *n == quote) {
                it.next();
            } else {
                return body + i + c.len_utf8();
            }
        }
    }
    text.len()
}

/// The end of a `%{ … %}` block; blocks nest.
fn block_comment_end(text: &str, start: usize) -> usize {
    let mut depth = 0usize;
    let mut at = start;
    for line in text.get(start..).unwrap_or("").split_inclusive('\n') {
        match line.trim() {
            "%{" | "#{" => depth += 1,
            "%}" | "#}" => depth = depth.saturating_sub(1),
            _ => {}
        }
        at += line.len();
        if depth == 0 {
            return at;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, Token)> {
        tokens(text)
            .into_iter()
            .filter(|(_, k)| *k != Token::Space)
            .map(|(r, k)| (&text[r], k))
            .collect()
    }

    #[test]
    fn numbers_followed_by_units_and_conversions() {
        assert_eq!(
            kinds("10 kg * 9.81 m/s^2 -> N"),
            [
                ("10", Token::Number),
                ("kg", Token::Unit),
                ("*", Token::Punct),
                ("9.81", Token::Number),
                ("m", Token::Unit),
                ("/", Token::Punct),
                ("s", Token::Unit),
                ("^", Token::Punct),
                ("2", Token::Number),
                ("->", Token::Punct),
                ("N", Token::Unit),
            ]
        );
    }

    #[test]
    fn a_variable_called_like_a_unit_is_not_coloured_as_one() {
        let k = kinds("h = 80 mm");
        assert_eq!(k[0], ("h", Token::Name));
        assert_eq!(k[3], ("mm", Token::Unit));
    }

    #[test]
    fn functions_keywords_and_comments() {
        let k = kinds("T(len) = sin(x) # a note\nx to m");
        assert_eq!(k[0], ("T", Token::Function));
        assert!(k.contains(&("sin", Token::Function)));
        assert!(k.contains(&("# a note", Token::Comment)));
        assert!(k.contains(&("to", Token::Keyword)));
        assert!(k.contains(&("m", Token::Unit)));
    }

    #[test]
    fn exponents_and_strings() {
        assert_eq!(kinds("1.5e-3")[0], ("1.5e-3", Token::Number));
        assert_eq!(kinds("1e")[0], ("1", Token::Number));
        assert_eq!(kinds("\"hi there\"")[0], ("\"hi there\"", Token::String));
        assert_eq!(kinds("\"open")[0].1, Token::String);
    }

    #[test]
    fn tokens_cover_the_text_exactly_whatever_it_holds() {
        for text in [
            "",
            "a",
            "α = 3 µm  # ünï",
            "1 +\n2 *\n(",
            "\"\n#\n->->- >",
            "😀 = 1",
            "1e+",
            ".5.5.5",
            "°C",
        ] {
            let toks = tokens(text);
            let mut at = 0;
            for (range, _) in &toks {
                assert_eq!(range.start, at, "gap in {text:?}");
                assert!(text.is_char_boundary(range.start) && text.is_char_boundary(range.end));
                assert!(range.end > range.start);
                at = range.end;
            }
            assert_eq!(at, text.len(), "{text:?}");
        }
    }

    fn script(text: &str) -> Vec<(&str, Token)> {
        script_tokens(text)
            .into_iter()
            .map(|(r, t)| (&text[r], t))
            .filter(|(_, t)| !matches!(t, Token::Space | Token::Punct))
            .collect()
    }

    #[test]
    fn a_script_quote_is_a_transpose_after_a_value_and_a_string_elsewhere() {
        assert_eq!(script("y = x';"), [("y", Token::Name), ("x", Token::Name)]);
        assert_eq!(
            script("s = 'it''s'; t = [1 2]';"),
            [
                ("s", Token::Name),
                ("'it''s'", Token::String),
                ("t", Token::Name),
                ("1", Token::Number),
                ("2", Token::Number),
            ]
        );
        assert_eq!(script("[a 'b']")[1], ("'b'", Token::String));
    }

    #[test]
    fn script_keywords_functions_comments_and_fields_are_told_apart() {
        assert_eq!(
            script("for k = 1:3 % go\n  plot(s.end, sin(k)) ... more\nend"),
            [
                ("for", Token::Keyword),
                ("k", Token::Name),
                ("1", Token::Number),
                ("3", Token::Number),
                ("% go", Token::Comment),
                ("plot", Token::Function),
                ("s", Token::Name),
                ("end", Token::Name),
                ("sin", Token::Function),
                ("k", Token::Name),
                ("... more", Token::Comment),
                ("end", Token::Keyword),
            ]
        );
        assert_eq!(
            script("%{\nx = 1\n%}\ny"),
            [("%{\nx = 1\n%}\n", Token::Comment), ("y", Token::Name)]
        );
    }

    #[test]
    fn script_tokens_cover_any_text() {
        for text in [
            "",
            "'open",
            "é = 'ñ\n' + 3.e",
            "%{\nnever closed",
            "a.'",
            "\"x",
            "…",
        ] {
            let mut at = 0;
            for (r, _) in script_tokens(text) {
                assert_eq!(r.start, at, "{text}");
                assert!(r.end > r.start, "{text}");
                at = r.end;
            }
            assert_eq!(at, text.len(), "{text}");
        }
    }
}
