// Copyright (c) 2015 - present Microsoft Corporation.
// Licensed under the MIT License. See ../LICENSE-VSCODE.txt.
// Ported from src/vs/editor/contrib/snippet/browser/snippetParser.ts (Scanner).

use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TokenKind {
    Dollar,
    Colon,
    Comma,
    CurlyOpen,
    CurlyClose,
    Backslash,
    ForwardSlash,
    Pipe,
    Plus,
    Dash,
    QuestionMark,
    Int,
    VariableName,
    Format,
    Eof,
}

fn static_kind(ch: u8) -> Option<TokenKind> {
    use TokenKind::*;
    Some(match ch {
        b'$' => Dollar,
        b':' => Colon,
        b',' => Comma,
        b'{' => CurlyOpen,
        b'}' => CurlyClose,
        b'\\' => Backslash,
        b'/' => ForwardSlash,
        b'|' => Pipe,
        b'+' => Plus,
        b'-' => Dash,
        b'?' => QuestionMark,
        _ => return None,
    })
}

fn is_variable_start(ch: u8) -> bool {
    ch == b'_' || ch.is_ascii_alphabetic()
}

pub struct Scanner<'a> {
    source: &'a str,
    position: usize,
}

impl<'a> Scanner<'a> {
    pub fn new(source: &'a str) -> Self {
        Self {
            source,
            position: 0,
        }
    }

    /// Returns the next token and its UTF-8 byte range. EOF repeats at the end.
    pub fn next_token(&mut self) -> (TokenKind, Range<usize>) {
        use TokenKind::*;
        let start = self.position;
        let bytes = &self.source.as_bytes()[start..];
        let Some(&first) = bytes.first() else {
            return (Eof, start..start);
        };

        let (kind, length) = if let Some(kind) = static_kind(first) {
            (kind, 1)
        } else if first.is_ascii_digit() {
            (
                Int,
                bytes.iter().take_while(|ch| ch.is_ascii_digit()).count(),
            )
        } else if is_variable_start(first) {
            let length = bytes
                .iter()
                .take_while(|&&ch| is_variable_start(ch) || ch.is_ascii_digit())
                .count();
            (VariableName, length)
        } else {
            // UTF-8 continuation bytes cannot match any ASCII token boundary.
            let length = bytes
                .iter()
                .take_while(|&&ch| {
                    static_kind(ch).is_none() && !ch.is_ascii_digit() && !is_variable_start(ch)
                })
                .count();
            (Format, length)
        };
        self.position += length;
        (kind, start..self.position)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Expansion {
    pub text: String,
    pub tabstops: std::collections::BTreeMap<u32, Vec<Range<usize>>>,
}

/// Expands numeric tabstops and plain-text placeholder defaults.
/// Returns None for syntax that requires a full TextMate snippet parser.
pub fn expand_basic(source: &str) -> Option<Expansion> {
    use TokenKind::*;
    let mut scanner = Scanner::new(source);
    let mut token = scanner.next_token();
    let mut parts = Vec::new();
    let mut defaults = std::collections::BTreeMap::new();
    let mut literal = String::new();
    while token.0 != Eof {
        match token.0 {
            Dollar => {
                let mut index = scanner.next_token();
                let braced = index.0 == CurlyOpen;
                if braced {
                    index = scanner.next_token();
                }
                if index.0 != Int {
                    return None;
                }
                let number = source[index.1].parse::<u32>().ok()?;
                token = scanner.next_token();
                if braced {
                    if token.0 == Colon {
                        let mut default = String::new();
                        token = scanner.next_token();
                        while token.0 != CurlyClose {
                            if matches!(token.0, Eof | Dollar) {
                                return None;
                            }
                            append_literal(source, &mut scanner, &mut token, &mut default);
                        }
                        defaults.entry(number).or_insert(default);
                    }
                    if token.0 != CurlyClose {
                        return None;
                    }
                    token = scanner.next_token();
                }
                parts.push((std::mem::take(&mut literal), number));
            }
            _ => append_literal(source, &mut scanner, &mut token, &mut literal),
        }
    }

    let mut expansion = Expansion {
        text: String::new(),
        tabstops: std::collections::BTreeMap::new(),
    };
    for (prefix, number) in parts {
        expansion.text.push_str(&prefix);
        let start = expansion.text.len();
        if let Some(default) = defaults.get(&number) {
            expansion.text.push_str(default);
        }
        expansion
            .tabstops
            .entry(number)
            .or_default()
            .push(start..expansion.text.len());
    }
    expansion.text.push_str(&literal);
    Some(expansion)
}

fn append_literal(
    source: &str,
    scanner: &mut Scanner<'_>,
    token: &mut (TokenKind, Range<usize>),
    output: &mut String,
) {
    use TokenKind::*;
    let (kind, range) = std::mem::replace(token, scanner.next_token());
    if kind != Backslash || !matches!(token.0, Dollar | CurlyClose | Backslash) {
        output.push_str(&source[range]);
        return;
    }
    output.push_str(&source[token.1.clone()]);
    *token = scanner.next_token();
}

#[cfg(test)]
mod tests {
    use super::{Scanner, TokenKind::*};

    #[test]
    fn expands_mirrors_escapes_and_final_tabstop() {
        let expanded = super::expand_basic(r"$1 \$ ${1:中\}} ${2}$0").unwrap();
        assert_eq!(expanded.text, "中} $ 中} ");
        assert_eq!(expanded.tabstops[&1], [0..4, 7..11]);
        assert_eq!(expanded.tabstops[&2][0], 12..12);
        assert_eq!(expanded.tabstops[&0][0], 12..12);
        for unsupported in ["$TM_FILENAME", "${1|a,b|}", "${1:${2:x}}", "${1:x"] {
            assert!(super::expand_basic(unsupported).is_none());
        }
    }

    #[test]
    fn scans_upstream_token_classes_and_utf8_ranges() {
        let source = "${12:_name2,中😀 \\/|+-?}";
        let mut scanner = Scanner::new(source);
        for (expected, lexeme) in [
            (Dollar, "$"),
            (CurlyOpen, "{"),
            (Int, "12"),
            (Colon, ":"),
            (VariableName, "_name2"),
            (Comma, ","),
            (Format, "中😀 "),
            (Backslash, "\\"),
            (ForwardSlash, "/"),
            (Pipe, "|"),
            (Plus, "+"),
            (Dash, "-"),
            (QuestionMark, "?"),
            (CurlyClose, "}"),
            (Eof, ""),
        ] {
            let (kind, range) = scanner.next_token();
            assert_eq!(kind, expected);
            assert_eq!(&source[range], lexeme);
        }
        assert_eq!(scanner.next_token(), (Eof, source.len()..source.len()));
    }
}
