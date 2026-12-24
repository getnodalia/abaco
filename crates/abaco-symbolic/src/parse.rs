// SPDX-License-Identifier: MIT OR Apache-2.0
//! A reader for the Wolfram Language: numbers, strings, symbols, patterns, `f[x]`, `{...}`,
//! `a[[i]]`, the arithmetic, comparison and logic operators, rules, `/.`, `/@`, `@@`, `@`,
//! `//`, `&` with `#` slots, `;`, `=`, `:=` and `(* comments *)`. A newline ends a statement
//! at the top level and is ignored inside brackets.
//!
//! Input is hostile: nesting, token count and literal size are capped.

use crate::bigint::BigInt;
use crate::expr::Expr;
use crate::rational::Q;
use thiserror::Error;

pub const MAX_DEPTH: usize = 400;
pub const MAX_TOKENS: usize = 2_000_000;
const MAX_NUMBER_DIGITS: usize = 20_000;

#[derive(Debug, Clone, PartialEq, Error)]
#[error("line {line}, column {col}: {message}")]
pub struct ParseError {
    pub message: String,
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Int(String),
    Real(String),
    Str(String),
    Id(String),
    Op(&'static str),
    Slot(usize),
    SlotSeq,
    Pat {
        name: Option<String>,
        kind: u8,
        head: Option<String>,
    },
    Newline,
    Eof,
}

#[derive(Debug, Clone)]
struct Token {
    tok: Tok,
    line: usize,
    col: usize,
    /// Whether whitespace (not a newline) precedes the token.
    space_before: bool,
}

const OPS: &[&str] = &[
    "<|", "|>", "//.", "===", "=!=", "///", ">>>", "/.", "//", "/@", "@@", "->", ":>", ":=", "::",
    "/;", "==", "!=", "<=", ">=", "&&", "||", "+=", "-=", "*=", "/=", "++", "--", ";;", "<>", "*^",
    "=", "<", ">", "+", "-", "*", "/", "^", "!", "&", "?", ".", ",", "(", ")", "[", "]", "{", "}",
    "@", "|", ";", "%", ":", "'", "∈",
];

/// The text a `\[Name]` stands for inside a string: operators become their ASCII source form
/// (so box strings read back as code), Greek letters their letter, and an unknown name stays
/// as written.
/// Replace every `\[Name]` in `s` as a string literal would.
pub(crate) fn expand_named(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("\\[") {
        out.push_str(&rest[..i]);
        let tail = &rest[i + 2..];
        match tail.find(']') {
            Some(j) if j <= 40 && tail[..j].chars().all(|c| c.is_alphanumeric()) => {
                out.push_str(&named_char_in_string(&tail[..j]));
                rest = &tail[j + 1..];
            }
            _ => {
                out.push_str("\\[");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

fn named_char_in_string(name: &str) -> String {
    if matches!(
        name,
        "NoBreak"
            | "InvisibleSpace"
            | "InvisibleComma"
            | "InvisibleTimes"
            | "ThinSpace"
            | "MediumSpace"
            | "ThickSpace"
            | "VeryThinSpace"
            | "NegativeThinSpace"
            | "NegativeMediumSpace"
            | "NegativeThickSpace"
            | "Continuation"
    ) {
        return String::new();
    }
    let op = match name {
        "Rule" => "->",
        "RuleDelayed" => ":>",
        "Times" => "*",
        "Divide" => "/",
        "Equal" => "==",
        "NotEqual" => "!=",
        "LessEqual" => "<=",
        "GreaterEqual" => ">=",
        "And" => "&&",
        "Or" => "||",
        "Not" => "!",
        "Infinity" => "Infinity",
        "Pi" => "Pi",
        "ExponentialE" => "E",
        "ImaginaryI" | "ImaginaryJ" => "I",
        "Degree" => "Degree",
        "IndentingNewLine" | "NewLine" => "\n",
        "Dash" => "–",
        "LongDash" => "—",
        "Bullet" => "•",
        "Ellipsis" => "…",
        "Element" => "∈",
        "Sum" => "∑",
        "Integral" => "∫",
        _ => "",
    };
    if !op.is_empty() {
        return op.to_string();
    }
    let g = named_char(name);
    if g == name {
        format!("\\[{name}]")
    } else {
        g
    }
}

/// `\[OAcute]`, `\[NTilde]`, `\[UDoubleDot]`...: a Latin letter with a mark, by its name.
fn accented_letter(name: &str) -> Option<char> {
    let (capital, name) = match name.strip_prefix("Capital") {
        Some(rest) => (true, rest),
        None => (false, name),
    };
    let mut chars = name.chars();
    let base = chars.next()?;
    let mark = chars.as_str();
    let (lower, upper) = match (base.to_ascii_lowercase(), mark) {
        ('a', "Acute") => ('á', 'Á'),
        ('e', "Acute") => ('é', 'É'),
        ('i', "Acute") => ('í', 'Í'),
        ('o', "Acute") => ('ó', 'Ó'),
        ('u', "Acute") => ('ú', 'Ú'),
        ('y', "Acute") => ('ý', 'Ý'),
        ('a', "Grave") => ('à', 'À'),
        ('e', "Grave") => ('è', 'È'),
        ('i', "Grave") => ('ì', 'Ì'),
        ('o', "Grave") => ('ò', 'Ò'),
        ('u', "Grave") => ('ù', 'Ù'),
        ('a', "Hat") => ('â', 'Â'),
        ('e', "Hat") => ('ê', 'Ê'),
        ('i', "Hat") => ('î', 'Î'),
        ('o', "Hat") => ('ô', 'Ô'),
        ('u', "Hat") => ('û', 'Û'),
        ('a', "DoubleDot") => ('ä', 'Ä'),
        ('e', "DoubleDot") => ('ë', 'Ë'),
        ('i', "DoubleDot") => ('ï', 'Ï'),
        ('o', "DoubleDot") => ('ö', 'Ö'),
        ('u', "DoubleDot") => ('ü', 'Ü'),
        ('n', "Tilde") => ('ñ', 'Ñ'),
        ('a', "Tilde") => ('ã', 'Ã'),
        ('o', "Tilde") => ('õ', 'Õ'),
        ('c', "Cedilla") => ('ç', 'Ç'),
        _ => return None,
    };
    Some(if capital { upper } else { lower })
}

fn named_char(name: &str) -> String {
    if let Some(c) = accented_letter(name) {
        return c.to_string();
    }
    match name {
        "Pi" => "Pi",
        "Infinity" => "Infinity",
        "ExponentialE" => "E",
        "ImaginaryI" | "ImaginaryJ" => "I",
        "Degree" => "Degree",
        "Alpha" => "α",
        "Beta" => "β",
        "Gamma" => "γ",
        "Delta" => "δ",
        "Epsilon" => "ε",
        "Theta" => "θ",
        "Lambda" => "λ",
        "Mu" => "μ",
        "Omega" => "ω",
        "Phi" => "φ",
        "Sigma" => "σ",
        "Tau" => "τ",
        "Rho" => "ρ",
        "Kappa" => "κ",
        "Nu" => "ν",
        "Xi" => "ξ",
        "Psi" => "ψ",
        "Chi" => "χ",
        "Eta" => "η",
        "Zeta" => "ζ",
        "Iota" => "ι",
        "Omicron" => "ο",
        other => other,
    }
    .to_string()
}

struct Lexer<'a> {
    chars: Vec<char>,
    pos: usize,
    line: usize,
    col: usize,
    depth: i64,
    src: &'a str,
}

impl<'a> Lexer<'a> {
    fn new(src: &'a str) -> Lexer<'a> {
        Lexer {
            chars: src.chars().collect(),
            pos: 0,
            line: 1,
            col: 1,
            depth: 0,
            src,
        }
    }

    fn peek(&self, k: usize) -> Option<char> {
        self.chars.get(self.pos + k).copied()
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        if c == '\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(c)
    }

    fn err<T>(&self, message: &str) -> Result<T, ParseError> {
        Err(ParseError {
            message: message.to_string(),
            line: self.line,
            col: self.col,
        })
    }

    fn skip_comment(&mut self) -> Result<(), ParseError> {
        // At "(*": nested comments are allowed.
        let mut level = 0usize;
        while self.pos < self.chars.len() {
            match (self.peek(0), self.peek(1)) {
                (Some('('), Some('*')) => {
                    level += 1;
                    self.bump();
                    self.bump();
                }
                (Some('*'), Some(')')) => {
                    level -= 1;
                    self.bump();
                    self.bump();
                    if level == 0 {
                        return Ok(());
                    }
                }
                _ => {
                    self.bump();
                }
            }
        }
        self.err("unterminated comment")
    }

    fn is_id_start(c: char) -> bool {
        c.is_alphabetic() || c == '$'
    }

    fn is_id_char(c: char) -> bool {
        c.is_alphanumeric() || c == '$' || c == '`'
    }

    /// At `\[`: whether it names an operator (`\[Cross]`, `\[Transpose]`, `\[Element]`),
    /// which ends an identifier instead of continuing it.
    fn at_operator_name(&self) -> bool {
        let mut name = String::new();
        let mut k = 2;
        while let Some(c) = self.peek(k) {
            if c == ']' {
                break;
            }
            name.push(c);
            k += 1;
            if name.len() > 12 {
                return false;
            }
        }
        matches!(name.as_str(), "Cross" | "Transpose" | "Element")
    }

    /// At `\[`: the name between the brackets, as written.
    fn named_name(&mut self) -> Result<String, ParseError> {
        self.bump();
        self.bump();
        let mut name = String::new();
        loop {
            match self.bump() {
                Some(']') => return Ok(name),
                Some(c) if c.is_alphanumeric() && name.len() < 40 => name.push(c),
                _ => return self.err("malformed \\[Name] character"),
            }
        }
    }

    fn named(&mut self) -> Result<String, ParseError> {
        // At "\[": read the name up to "]".
        self.bump();
        self.bump();
        let mut name = String::new();
        loop {
            match self.bump() {
                Some(']') => return Ok(named_char(&name)),
                Some(c) if c.is_alphanumeric() && name.len() < 40 => name.push(c),
                _ => return self.err("malformed \\[Name] character"),
            }
        }
    }

    /// A `\:xxxx` or `\|xxxxxx` escape at the cursor (the cursor moves past it), as a character.
    fn code_escape(&mut self) -> Option<char> {
        if self.peek(0) != Some('\\') {
            return None;
        }
        let n = match self.peek(1)? {
            ':' => 4,
            '|' => 6,
            _ => return None,
        };
        let hex: String = (2..2 + n)
            .map_while(|k| self.peek(k).filter(char::is_ascii_hexdigit))
            .collect();
        if hex.len() != n {
            return None;
        }
        let ch = char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?;
        if !(ch.is_alphabetic() || ch == '$') {
            return None;
        }
        for _ in 0..2 + n {
            self.bump();
        }
        Some(ch)
    }

    fn string(&mut self) -> Result<String, ParseError> {
        self.bump();
        let mut out = String::new();
        loop {
            match self.bump() {
                None => return self.err("unterminated string"),
                Some('"') => return Ok(out),
                Some('\\') => match self.peek(0) {
                    Some('[') => out.push_str(&self.named_in_string()?),
                    Some('n') => {
                        self.bump();
                        out.push('\n');
                    }
                    Some('t') => {
                        self.bump();
                        out.push('\t');
                    }
                    Some('"') => {
                        self.bump();
                        out.push('"');
                    }
                    Some('\\') => {
                        self.bump();
                        out.push('\\');
                    }
                    Some('\n' | '<' | '>') => {
                        self.bump();
                    }
                    Some('r') => {
                        self.bump();
                        out.push('\r');
                    }
                    Some(kind @ ('.' | ':' | '|')) => {
                        // `\.ba`, `\:00b0`, `\|01f600`: a character by its hexadecimal code.
                        let n = match kind {
                            '.' => 2,
                            ':' => 4,
                            _ => 6,
                        };
                        let hex: String = (1..=n)
                            .map_while(|k| self.peek(k).filter(char::is_ascii_hexdigit))
                            .collect();
                        match u32::from_str_radix(&hex, 16)
                            .ok()
                            .filter(|_| hex.len() == n)
                        {
                            Some(code) => {
                                for _ in 0..=n {
                                    self.bump();
                                }
                                out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                            }
                            None => {
                                self.bump();
                                out.push('\\');
                                out.push(kind);
                            }
                        }
                    }
                    Some(c) => {
                        self.bump();
                        out.push('\\');
                        out.push(c);
                    }
                    None => return self.err("unterminated string"),
                },
                Some(c) => out.push(c),
            }
        }
    }

    fn named_in_string(&mut self) -> Result<String, ParseError> {
        // The backslash is consumed; the cursor is on "[".
        self.bump();
        let mut name = String::new();
        loop {
            match self.bump() {
                Some(']') => return Ok(named_char_in_string(&name)),
                Some(c) if c.is_alphanumeric() && name.len() < 40 => name.push(c),
                _ => return self.err("malformed \\[Name] character"),
            }
        }
    }

    fn number(&mut self) -> Result<Tok, ParseError> {
        let mut s = String::new();
        let mut real = false;
        while let Some(c) = self.peek(0) {
            if c.is_ascii_digit() {
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if self.peek(0) == Some('.') {
            let next = self.peek(1);
            let digit = next.is_some_and(|c| c.is_ascii_digit());
            let trailing = !s.is_empty()
                && match next {
                    None => true,
                    Some(c) => {
                        c.is_whitespace()
                            || matches!(
                                c,
                                ';' | ','
                                    | ')'
                                    | ']'
                                    | '}'
                                    | '^'
                                    | '*'
                                    | '+'
                                    | '-'
                                    | '/'
                                    | '='
                                    | '<'
                                    | '>'
                            )
                    }
                };
            if digit || trailing {
                real = true;
                s.push('.');
                self.bump();
                while let Some(c) = self.peek(0) {
                    if c.is_ascii_digit() {
                        s.push(c);
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }
        // A precision or accuracy mark (`3.14`, `2.5`20`, `1.2``3`): the number is a real and the
        // mark is read and dropped, which is how a notebook from Mathematica writes its numbers.
        if self.peek(0) == Some('`') && !s.is_empty() {
            let after = if self.peek(1) == Some('`') { 2 } else { 1 };
            let mut k = after;
            if matches!(self.peek(k), Some('-') | Some('+')) {
                k += 1;
            }
            let mark = self.peek(k).is_some_and(|c| c.is_ascii_digit() || c == '.');
            let bare = after == 1
                && !self
                    .peek(1)
                    .is_some_and(|c| Self::is_id_start(c) || c == '"');
            if mark || bare {
                real = true;
                for _ in 0..k {
                    self.bump();
                }
                while self.peek(0).is_some_and(|c| c.is_ascii_digit() || c == '.') {
                    self.bump();
                }
            }
        }
        if self.peek(0) == Some('*') && self.peek(1) == Some('^') {
            let mut k = 2;
            if matches!(self.peek(k), Some('-') | Some('+')) {
                k += 1;
            }
            if self.peek(k).is_some_and(|c| c.is_ascii_digit()) {
                real = true;
                self.bump();
                self.bump();
                s.push('e');
                while let Some(c) = self.peek(0) {
                    if c.is_ascii_digit() || ((c == '-' || c == '+') && s.ends_with('e')) {
                        s.push(c);
                        self.bump();
                    } else {
                        break;
                    }
                }
            }
        }
        if s.len() > MAX_NUMBER_DIGITS {
            return self.err("number too long");
        }
        Ok(if real { Tok::Real(s) } else { Tok::Int(s) })
    }

    fn lex(&mut self) -> Result<Vec<Token>, ParseError> {
        let mut out: Vec<Token> = Vec::new();
        let mut space = false;
        loop {
            let (line, col) = (self.line, self.col);
            let Some(c) = self.peek(0) else {
                out.push(Token {
                    tok: Tok::Eof,
                    line,
                    col,
                    space_before: space,
                });
                return Ok(out);
            };
            if out.len() > MAX_TOKENS {
                return self.err("too many tokens");
            }
            // A backslash at the end of a line continues it, which is how a notebook wraps a
            // long line outside a string.
            if c == '\\' && matches!(self.peek(1), Some('\n')) {
                self.bump();
                self.bump();
                space = true;
                continue;
            }
            if c == '\\' && self.peek(1) == Some('\r') && self.peek(2) == Some('\n') {
                self.bump();
                self.bump();
                self.bump();
                space = true;
                continue;
            }
            if c == '\n' {
                self.bump();
                if self.depth <= 0 {
                    out.push(Token {
                        tok: Tok::Newline,
                        line,
                        col,
                        space_before: space,
                    });
                }
                space = true;
                continue;
            }
            if c.is_whitespace() {
                self.bump();
                space = true;
                continue;
            }
            if c == '(' && self.peek(1) == Some('*') {
                self.skip_comment()?;
                space = true;
                continue;
            }
            let tok = if c.is_ascii_digit()
                || (c == '.' && self.peek(1).is_some_and(|d| d.is_ascii_digit()))
            {
                if c == '.' {
                    // ".5": a real with an implicit zero.
                    let mut s = String::from("0");
                    s.push('.');
                    self.bump();
                    while let Some(d) = self.peek(0) {
                        if d.is_ascii_digit() {
                            s.push(d);
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    Tok::Real(s)
                } else {
                    self.number()?
                }
            } else if c == '"' {
                Tok::Str(self.string()?)
            } else if c == '\\' && self.peek(1) == Some('[') {
                let raw = self.named_name()?;
                match raw.as_str() {
                    "Cross" => Tok::Op("\\Cross"),
                    "Transpose" => Tok::Op("\\Transpose"),
                    "Element" => Tok::Op("\\Element"),
                    _ => {
                        let mut name = named_char(&raw);
                        // `\[CapitalOmega]vec` is one name.
                        if name.chars().all(Self::is_id_char) {
                            while let Some(d) = self.peek(0) {
                                if Self::is_id_char(d) {
                                    name.push(d);
                                    self.bump();
                                } else if d == '\\' && self.peek(1) == Some('[') {
                                    if self.at_operator_name() {
                                        break;
                                    }
                                    name.push_str(&self.named()?);
                                } else {
                                    break;
                                }
                            }
                        }
                        self.ident_rest(name)?
                    }
                }
            } else if let Some(ch) = self.code_escape() {
                // `\:03b8` outside a string: a character of a symbol, by its code.
                let mut name = ch.to_string();
                while let Some(d) = self.peek(0) {
                    if Self::is_id_char(d) {
                        name.push(d);
                        self.bump();
                    } else if let Some(e) = self.code_escape() {
                        name.push(e);
                    } else {
                        break;
                    }
                }
                self.ident_rest(name)?
            } else if Self::is_id_start(c) || c == '_' {
                match c {
                    'π' => {
                        self.bump();
                        Tok::Id("Pi".into())
                    }
                    '∞' => {
                        self.bump();
                        Tok::Id("Infinity".into())
                    }
                    _ => {
                        if c == '_' {
                            self.pattern(None)?
                        } else {
                            let mut name = String::new();
                            while let Some(d) = self.peek(0) {
                                if Self::is_id_char(d) {
                                    name.push(d);
                                    self.bump();
                                } else if d == '\\' && self.peek(1) == Some('[') {
                                    if self.at_operator_name() {
                                        break;
                                    }
                                    name.push_str(&self.named()?);
                                } else if let Some(e) = self.code_escape() {
                                    name.push(e);
                                } else {
                                    break;
                                }
                            }
                            self.ident_rest(name)?
                        }
                    }
                }
            } else if c == '#' {
                self.bump();
                if self.peek(0) == Some('#') {
                    self.bump();
                    Tok::SlotSeq
                } else {
                    let mut n = String::new();
                    while let Some(d) = self.peek(0) {
                        if d.is_ascii_digit() && n.len() < 6 {
                            n.push(d);
                            self.bump();
                        } else {
                            break;
                        }
                    }
                    Tok::Slot(n.parse().unwrap_or(1))
                }
            } else {
                let mut found: Option<&'static str> = None;
                for op in OPS {
                    let len = op.chars().count();
                    if (0..len).all(|k| self.peek(k) == op.chars().nth(k)) {
                        found = Some(op);
                        break;
                    }
                }
                let Some(op) = found else {
                    let _ = self.src;
                    return self.err(&format!("unexpected character '{c}'"));
                };
                for _ in 0..op.chars().count() {
                    self.bump();
                }
                match op {
                    "(" | "[" | "{" | "<|" => self.depth += 1,
                    ")" | "]" | "}" | "|>" => self.depth -= 1,
                    _ => {}
                }
                Tok::Op(op)
            };
            out.push(Token {
                tok,
                line,
                col,
                space_before: space,
            });
            space = false;
        }
    }

    /// After an identifier: `x_`, `x__`, `x_h` become a pattern token.
    fn ident_rest(&mut self, name: String) -> Result<Tok, ParseError> {
        if self.peek(0) == Some('_') {
            self.pattern(Some(name))
        } else {
            Ok(Tok::Id(name))
        }
    }

    fn pattern(&mut self, name: Option<String>) -> Result<Tok, ParseError> {
        let mut kind = 0u8;
        while self.peek(0) == Some('_') && kind < 3 {
            kind += 1;
            self.bump();
        }
        let mut head = String::new();
        while let Some(d) = self.peek(0) {
            if Self::is_id_char(d) {
                head.push(d);
                self.bump();
            } else {
                break;
            }
        }
        Ok(Tok::Pat {
            name,
            kind,
            head: if head.is_empty() { None } else { Some(head) },
        })
    }
}

struct Parser {
    toks: Vec<Token>,
    pos: usize,
    depth: usize,
}

type PResult = Result<Expr, ParseError>;

impl Parser {
    fn peek(&self) -> &Tok {
        self.toks.get(self.pos).map(|t| &t.tok).unwrap_or(&Tok::Eof)
    }

    fn peek_at(&self, k: usize) -> &Tok {
        self.toks
            .get(self.pos + k)
            .map(|t| &t.tok)
            .unwrap_or(&Tok::Eof)
    }

    fn next(&mut self) -> Tok {
        let t = self.peek().clone();
        if self.pos < self.toks.len() {
            self.pos += 1;
        }
        t
    }

    fn err<T>(&self, message: &str) -> Result<T, ParseError> {
        let (line, col) = self
            .toks
            .get(self.pos)
            .map(|t| (t.line, t.col))
            .unwrap_or((0, 0));
        Err(ParseError {
            message: message.to_string(),
            line,
            col,
        })
    }

    fn is_op(&self, op: &str) -> bool {
        matches!(self.peek(), Tok::Op(o) if *o == op)
    }

    fn expect(&mut self, op: &str) -> Result<(), ParseError> {
        if self.is_op(op) {
            self.pos += 1;
            Ok(())
        } else {
            self.err(&format!("expected '{op}'"))
        }
    }

    fn skip_newlines(&mut self) {
        while *self.peek() == Tok::Newline {
            self.pos += 1;
        }
    }

    fn at_terminator(&self) -> bool {
        match self.peek() {
            Tok::Eof | Tok::Newline => true,
            Tok::Op(o) => matches!(*o, ")" | "]" | "}" | ","),
            _ => false,
        }
    }

    fn parse_expr(&mut self, min: u32) -> PResult {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.err("expression nested too deeply");
        }
        let r = self.parse_expr_inner(min);
        self.depth -= 1;
        r
    }

    fn parse_expr_inner(&mut self, min: u32) -> PResult {
        let mut lhs = self.parse_prefix()?;
        loop {
            let tok = self.peek().clone();
            match tok {
                Tok::Op(op) => match op {
                    ";" if min <= 10 => {
                        self.pos += 1;
                        let mut items = vec![lhs];
                        loop {
                            if self.at_terminator() {
                                items.push(Expr::null());
                                break;
                            }
                            // A newline after ";" continues only if more follows on the line.
                            let rhs = self.parse_expr(11)?;
                            items.push(rhs);
                            if self.is_op(";") {
                                self.pos += 1;
                                continue;
                            }
                            break;
                        }
                        lhs = Expr::app("CompoundExpression", items);
                    }
                    "=" | ":=" | "+=" | "-=" | "*=" | "/=" if min <= 40 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(40)?;
                        let head = match op {
                            "=" => "Set",
                            ":=" => "SetDelayed",
                            "+=" => "AddTo",
                            "-=" => "SubtractFrom",
                            "*=" => "TimesBy",
                            _ => "DivideBy",
                        };
                        lhs = Expr::app(head, vec![lhs, rhs]);
                    }
                    "//" if min <= 70 => {
                        self.pos += 1;
                        let f = self.parse_expr(71)?;
                        lhs = Expr::App(Box::new(f), vec![lhs]);
                    }
                    "&" if min <= 90 => {
                        self.pos += 1;
                        lhs = Expr::app("Function", vec![lhs]);
                    }
                    "/." | "//." if min <= 110 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(111)?;
                        let head = if op == "/." {
                            "ReplaceAll"
                        } else {
                            "ReplaceRepeated"
                        };
                        lhs = Expr::app(head, vec![lhs, rhs]);
                    }
                    "->" | ":>" if min <= 120 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(120)?;
                        let head = if op == "->" { "Rule" } else { "RuleDelayed" };
                        lhs = Expr::app(head, vec![lhs, rhs]);
                    }
                    "/;" if min <= 130 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(131)?;
                        lhs = Expr::app("Condition", vec![lhs, rhs]);
                    }
                    "|" if min <= 160 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(161)?;
                        lhs = flatten_op("Alternatives", lhs, rhs);
                    }
                    "||" if min <= 215 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(216)?;
                        lhs = flatten_op("Or", lhs, rhs);
                    }
                    "&&" if min <= 220 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(221)?;
                        lhs = flatten_op("And", lhs, rhs);
                    }
                    "==" | "!=" | "<" | ">" | "<=" | ">=" | "===" | "=!=" if min <= 290 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(291)?;
                        let head = match op {
                            "==" => "Equal",
                            "!=" => "Unequal",
                            "<" => "Less",
                            ">" => "Greater",
                            "<=" => "LessEqual",
                            ">=" => "GreaterEqual",
                            "===" => "SameQ",
                            _ => "UnsameQ",
                        };
                        lhs = if lhs.is_head(head)
                            && matches!(
                                head,
                                "Equal" | "Less" | "Greater" | "LessEqual" | "GreaterEqual"
                            ) {
                            let mut a = lhs.args().to_vec();
                            a.push(rhs);
                            Expr::app(head, a)
                        } else {
                            Expr::app(head, vec![lhs, rhs])
                        };
                    }
                    "<>" if min <= 305 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(306)?;
                        lhs = flatten_op("StringJoin", lhs, rhs);
                    }
                    "+" if min <= 310 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(311)?;
                        lhs = flatten_op("Plus", lhs, rhs);
                    }
                    "-" if min <= 310 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(311)?;
                        lhs = flatten_op("Plus", lhs, negate(rhs));
                    }
                    "*" if min <= 400 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(401)?;
                        lhs = flatten_op("Times", lhs, rhs);
                    }
                    "/" if min <= 400 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(401)?;
                        lhs =
                            flatten_op("Times", lhs, Expr::app("Power", vec![rhs, Expr::int(-1)]));
                    }
                    "\\Cross" if min <= 800 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(801)?;
                        lhs = flatten_op("Cross", lhs, rhs);
                    }
                    "\\Transpose" if min <= 700 => {
                        self.pos += 1;
                        lhs = Expr::app("Transpose", vec![lhs]);
                    }
                    "∈" | "\\Element" if min <= 250 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(251)?;
                        lhs = Expr::app("Element", vec![lhs, rhs]);
                    }
                    "." if min <= 490 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(491)?;
                        lhs = flatten_op("Dot", lhs, rhs);
                    }
                    "^" if min <= 590 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(590)?;
                        lhs = Expr::app("Power", vec![lhs, rhs]);
                    }
                    "!" if min <= 610 && !self.next_is_equals() => {
                        self.pos += 1;
                        // `n!!` is the double factorial; `(n!)!` needs its parentheses.
                        let double = matches!(self.peek(), Tok::Op("!"));
                        if double {
                            self.pos += 1;
                        }
                        let head = if double { "Factorial2" } else { "Factorial" };
                        lhs = Expr::app(head, vec![lhs]);
                    }
                    "/@" if min <= 620 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(620)?;
                        lhs = Expr::app("Map", vec![lhs, rhs]);
                    }
                    "@@" if min <= 620 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(620)?;
                        lhs = Expr::app("Apply", vec![lhs, rhs]);
                    }
                    "@" if min <= 640 => {
                        self.pos += 1;
                        self.skip_newlines();
                        let rhs = self.parse_expr(640)?;
                        lhs = Expr::App(Box::new(lhs), vec![rhs]);
                    }
                    "?" if min <= 680 => {
                        self.pos += 1;
                        let rhs = self.parse_expr(681)?;
                        lhs = Expr::app("PatternTest", vec![lhs, rhs]);
                    }
                    "::" if min <= 750 => {
                        self.pos += 1;
                        let tag = match self.next() {
                            Tok::Id(s) | Tok::Str(s) => s,
                            _ => return self.err("expected a message tag after '::'"),
                        };
                        lhs = Expr::app("MessageName", vec![lhs, Expr::Str(tag)]);
                    }
                    "++" if min <= 660 => {
                        self.pos += 1;
                        lhs = Expr::app("Increment", vec![lhs]);
                    }
                    "--" if min <= 660 => {
                        self.pos += 1;
                        lhs = Expr::app("Decrement", vec![lhs]);
                    }
                    "(" | "{" if min <= 400 => {
                        let rhs = self.parse_expr(401)?;
                        lhs = flatten_op("Times", lhs, rhs);
                    }
                    _ => break,
                },
                // Juxtaposition is multiplication.
                Tok::Int(_)
                | Tok::Real(_)
                | Tok::Str(_)
                | Tok::Id(_)
                | Tok::Slot(_)
                | Tok::SlotSeq
                | Tok::Pat { .. }
                    if min <= 400 =>
                {
                    let rhs = self.parse_expr(401)?;
                    lhs = flatten_op("Times", lhs, rhs);
                }
                _ => break,
            }
        }
        Ok(lhs)
    }

    fn next_is_equals(&self) -> bool {
        // "a != b" is lexed as one token already; "!=" never reaches here. A "!" before "="
        // would be "!=" so nothing to do, but keep the hook for clarity.
        false
    }

    fn parse_prefix(&mut self) -> PResult {
        match self.peek().clone() {
            Tok::Op("-") => {
                self.pos += 1;
                self.skip_newlines();
                let rhs = self.parse_expr(400)?;
                Ok(negate(rhs))
            }
            Tok::Op("+") => {
                self.pos += 1;
                self.parse_expr(400)
            }
            Tok::Op("!") => {
                self.pos += 1;
                let rhs = self.parse_expr(230)?;
                Ok(Expr::app("Not", vec![rhs]))
            }
            Tok::Op("++") => {
                self.pos += 1;
                let rhs = self.parse_expr(660)?;
                Ok(Expr::app("PreIncrement", vec![rhs]))
            }
            Tok::Op("--") => {
                self.pos += 1;
                let rhs = self.parse_expr(660)?;
                Ok(Expr::app("PreDecrement", vec![rhs]))
            }
            _ => self.parse_postfix(),
        }
    }

    fn parse_postfix(&mut self) -> PResult {
        let mut e = self.parse_primary()?;
        loop {
            if self.is_op("[") {
                // "[[" (two adjacent brackets) is a part specification.
                let part = matches!(self.peek_at(1), Tok::Op("["))
                    && self.toks.get(self.pos + 1).is_some_and(|t| !t.space_before);
                if part {
                    self.pos += 2;
                    let idx = self.parse_args("]")?;
                    self.expect("]")?;
                    let mut a = vec![e];
                    a.extend(idx);
                    e = Expr::app("Part", a);
                } else {
                    self.pos += 1;
                    let args = self.parse_args("]")?;
                    e = Expr::App(Box::new(e), args);
                }
            } else if self.is_op("'") {
                let mut n = 0i64;
                while self.is_op("'") && n < 20 {
                    self.pos += 1;
                    n += 1;
                }
                let d = Expr::App(Box::new(Expr::sym("Derivative")), vec![Expr::int(n)]);
                e = Expr::App(Box::new(d), vec![e]);
            } else {
                break;
            }
        }
        Ok(e)
    }

    /// Arguments up to and including the closing bracket `close`.
    fn parse_args(&mut self, close: &str) -> Result<Vec<Expr>, ParseError> {
        let mut args = Vec::new();
        if self.is_op(close) {
            self.pos += 1;
            return Ok(args);
        }
        loop {
            args.push(self.parse_expr(0)?);
            if self.is_op(",") {
                self.pos += 1;
                continue;
            }
            if self.is_op(close) {
                self.pos += 1;
                return Ok(args);
            }
            return self.err(&format!("expected ',' or '{close}'"));
        }
    }

    fn parse_primary(&mut self) -> PResult {
        let t = self.next();
        match t {
            Tok::Int(s) => match BigInt::parse(&s) {
                Some(n) => Ok(Expr::Int(n)),
                None => self.err("integer too large"),
            },
            Tok::Real(s) => {
                let v: f64 = s.parse().unwrap_or(f64::NAN);
                if v.is_finite() {
                    Ok(Expr::Real(v))
                } else {
                    self.err("malformed number")
                }
            }
            Tok::Str(s) => Ok(Expr::Str(s)),
            Tok::Id(s) => Ok(Expr::Sym(s)),
            Tok::Slot(n) => Ok(Expr::app("Slot", vec![Expr::int(n as i64)])),
            Tok::SlotSeq => Ok(Expr::app("SlotSequence", vec![Expr::int(1)])),
            Tok::Pat { name, kind, head } => {
                let blank = match kind {
                    1 => "Blank",
                    2 => "BlankSequence",
                    _ => "BlankNullSequence",
                };
                let b = Expr::app(blank, head.map(|h| vec![Expr::Sym(h)]).unwrap_or_default());
                Ok(match name {
                    Some(n) => Expr::app("Pattern", vec![Expr::Sym(n), b]),
                    None => b,
                })
            }
            Tok::Op("(") => {
                self.skip_newlines();
                let e = self.parse_expr(0)?;
                self.skip_newlines();
                self.expect(")")?;
                Ok(e)
            }
            Tok::Op("{") => {
                let items = self.parse_args("}")?;
                Ok(Expr::list(items))
            }
            Tok::Op("<|") => {
                let items = self.parse_args("|>")?;
                Ok(Expr::app("Association", items))
            }
            Tok::Op("%") => Ok(Expr::app("Out", vec![])),
            Tok::Eof => {
                self.pos = self.pos.saturating_sub(1);
                self.err("unexpected end of input")
            }
            Tok::Newline => self.err("unexpected end of line"),
            Tok::Op(o) => {
                self.pos = self.pos.saturating_sub(1);
                self.err(&format!("unexpected '{o}'"))
            }
        }
    }
}

fn flatten_op(head: &str, lhs: Expr, rhs: Expr) -> Expr {
    let mut args = if lhs.is_head(head) && head != "Power" {
        lhs.args().to_vec()
    } else {
        vec![lhs]
    };
    args.push(rhs);
    Expr::app(head, args)
}

fn negate(e: Expr) -> Expr {
    match e {
        Expr::Int(n) => Expr::Int(n.neg()),
        Expr::Rat(q) => Expr::Rat(q.neg()),
        Expr::Real(x) => Expr::Real(-x),
        other => Expr::app("Times", vec![Expr::int(-1), other]),
    }
}

/// Parse every statement of `src`.
pub fn parse_program(src: &str) -> Result<Vec<Expr>, ParseError> {
    match crate::stack::run_big(|| parse_program_inner(src)) {
        Ok(r) => r,
        Err(m) => Err(ParseError {
            message: format!("internal error while reading: {m}"),
            line: 0,
            col: 0,
        }),
    }
}

fn parse_program_inner(src: &str) -> Result<Vec<Expr>, ParseError> {
    let toks = Lexer::new(src).lex()?;
    let mut p = Parser {
        toks,
        pos: 0,
        depth: 0,
    };
    let mut out = Vec::new();
    loop {
        p.skip_newlines();
        if *p.peek() == Tok::Eof {
            return Ok(out);
        }
        let e = p.parse_expr(0)?;
        match p.peek() {
            Tok::Newline | Tok::Eof => {}
            _ => return p.err("unexpected input after the expression"),
        }
        out.push(e);
    }
}

/// Parse a single expression (several statements are an error).
pub fn parse(src: &str) -> Result<Expr, ParseError> {
    let mut v = parse_program(src)?;
    match v.len() {
        1 => Ok(v.remove(0)),
        0 => Err(ParseError {
            message: "empty input".into(),
            line: 1,
            col: 1,
        }),
        _ => Err(ParseError {
            message: "expected one expression, found several".into(),
            line: 1,
            col: 1,
        }),
    }
}

/// A rational literal helper used by the evaluator and tests.
pub fn q_expr(n: i64, d: i64) -> Expr {
    Q::new(BigInt::from_i64(n), BigInt::from_i64(d))
        .map(Expr::from_q)
        .unwrap_or_else(|| Expr::sym("ComplexInfinity"))
}
