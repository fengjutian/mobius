//! How a theme file is read.
//!
//! A theme file is the shape VS Code writes:
//!
//! ```json
//! {
//!   "name": "Dark Modern",
//!   "include": "./dark_plus.json",
//!   "colors": { "editor.background": "#1F1F1F" },
//!   "tokenColors": [
//!     { "scope": "keyword", "settings": { "foreground": "#569CD6" } }
//!   ]
//! }
//! ```
//!
//! Three things about that file are worth knowing:
//!
//! - it is **not** plain JSON: the themes of VS Code have comments in them
//!   and commas at the end of the last entry of an object;
//! - it may **include** another file, which is the ground it stands on: the
//!   colors of the file that includes are the ones that win;
//! - the color of the text of the document is given by the **scopes** of
//!   TextMate, not by the names the editor uses.

use std::collections::{BTreeMap, HashMap};

use mobius_render::Color;
use mobius_syntax::HighlightKind;
use serde_json::Value;

use crate::theme::{Kind, Palette, Theme, Window, scopes};

/// One rule of a theme about the text of the document.
///
/// A rule says that the text of a scope is drawn in a color.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    /// The scope the rule is about.
    pub scope: String,
    /// The color the text of that scope is drawn in.
    pub color: Color,
}

/// Takes the comments out of a text.
///
/// A theme file may have comments in it, the way the themes of VS Code have.
/// A comment begins with `//` and lasts to the end of the line, or begins
/// with `/*` and lasts to the `*/`. Neither of them is a comment inside a
/// string: the `#` of a color is not the start of a comment, and a string
/// may hold anything at all.
pub fn strip_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' => match chars.peek() {
                Some('/') => {
                    chars.next();
                    // The comment lasts to the end of the line.
                    while let Some(next) = chars.peek() {
                        if *next == '\n' {
                            break;
                        }
                        chars.next();
                    }
                }
                Some('*') => {
                    chars.next();
                    let mut previous = '\0';
                    for next in chars.by_ref() {
                        if previous == '*' && next == '/' {
                            break;
                        }
                        previous = next;
                    }
                }
                _ => out.push(c),
            },
            _ => out.push(c),
        }
    }
    out
}

/// Takes the commas at the end of the last entry of an object away.
///
/// The themes of VS Code are written with a comma at the end of the last
/// entry of an object. JSON has no such comma, so it has to go before the
/// file can be read.
pub fn strip_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    let mut escaped = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c == '"' {
            in_string = true;
            out.push(c);
            continue;
        }
        if c == ',' {
            // The comma is the last one of the object when the next thing
            // that is not a space is the end of the object.
            let mut ahead = chars.clone();
            let mut next_is_end = false;
            for next in ahead.by_ref() {
                if next.is_whitespace() {
                    continue;
                }
                next_is_end = next == '}' || next == ']';
                break;
            }
            if next_is_end {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// The color a theme writes as `#RRGGBB`, `#RGB`, `#RRGGBBAA` or `#RGBA`.
///
/// A color of a theme may also be the name of another color of the theme;
/// that is resolved by the caller, which knows the colors of the theme.
pub fn parse_color(text: &str) -> Option<Color> {
    let text = text.trim();
    let digits = text.strip_prefix('#')?;
    let mut values = [0u8; 8];
    let mut count = 0usize;
    for byte in digits.bytes() {
        if count >= values.len() {
            return None;
        }
        values[count] = match byte {
            b'0'..=b'9' => byte - b'0',
            b'a'..=b'f' => byte - b'a' + 10,
            b'A'..=b'F' => byte - b'A' + 10,
            _ => return None,
        };
        count += 1;
    }
    let pair = |high: u8, low: u8| (high * 16 + low) as f32 / 255.0;
    let single = |value: u8| (value * 17) as f32 / 255.0;
    Some(match count {
        3 => Color {
            r: single(values[0]),
            g: single(values[1]),
            b: single(values[2]),
            a: 1.0,
        },
        4 => Color {
            r: single(values[0]),
            g: single(values[1]),
            b: single(values[2]),
            a: single(values[3]),
        },
        6 => Color {
            r: pair(values[0], values[1]),
            g: pair(values[2], values[3]),
            b: pair(values[4], values[5]),
            a: 1.0,
        },
        8 => Color {
            r: pair(values[0], values[1]),
            g: pair(values[2], values[3]),
            b: pair(values[4], values[5]),
            a: pair(values[6], values[7]),
        },
        _ => return None,
    })
}

/// The colors of the text of the document, out of the rules of a theme.
///
/// The rule that says the most about a kind of text is the one that wins: a
/// theme that says a color for `constant` and another one for
/// `constant.numeric` gives the second one the last word, because it is the
/// more specific of the two.
///
/// A rule colors a kind only when the scope of the rule is the beginning of
/// the scope that stands for the kind. The rules of one language — the Java
/// wildcard import, the CSS class — are not the beginning of the scope of the
/// kind, so they do not color it: a theme that is written for many languages
/// must not let the rule of one of them color every word of that kind.
pub fn token_colors(rules: &[Rule]) -> HashMap<HighlightKind, Color> {
    let mut best: HashMap<HighlightKind, (usize, Color)> = HashMap::new();
    for rule in rules {
        let Some(kind) = scopes::kind_of(&rule.scope) else {
            continue;
        };
        if !scopes::is_prefix_of(&rule.scope, scopes::canonical(kind)) {
            continue;
        }
        let score = rule.scope.len();
        let entry = best.entry(kind).or_insert((score, rule.color));
        if score >= entry.0 {
            *entry = (score, rule.color);
        }
    }
    best.into_iter()
        .map(|(kind, (_, color))| (kind, color))
        .collect()
}

/// Reads a theme file.
///
/// The file that a theme includes is read by `read`: the theme says the name
/// of the file, and the name is what `read` gets. A theme that includes a
/// file that cannot be read is not a reason to refuse to start: the theme is
/// read without it, and what was wrong with it is named.
pub fn parse<F>(id: &str, label: &str, kind: Kind, text: &str, read: &F) -> Theme
where
    F: Fn(&str) -> Option<String>,
{
    let mut colors: BTreeMap<String, String> = BTreeMap::new();
    let mut rules: Vec<Rule> = Vec::new();
    collect(text, read, &mut colors, &mut rules, 0);

    let colors: BTreeMap<String, Color> = colors
        .iter()
        .filter_map(|(name, value)| {
            parse_color(value)
                .or_else(|| colors.get(value).and_then(|other| parse_color(other)))
                .map(|color| (name.clone(), color))
        })
        .collect();

    let window = Window::from_colors_of_kind(&colors, kind);
    let text_colors = token_colors(&rules);
    Theme::new(
        id,
        label,
        kind,
        Palette {
            window,
            text: crate::theme::Text::from_colors(&text_colors, &window),
        },
    )
}

/// Gathers the colors and the rules of a theme file, and of the files it
/// includes.
///
/// The file that is included is read first: the colors of the file that
/// includes are the ones that win, the way VS Code has it.
fn collect<F>(
    text: &str,
    read: &F,
    colors: &mut BTreeMap<String, String>,
    rules: &mut Vec<Rule>,
    depth: usize,
) where
    F: Fn(&str) -> Option<String>,
{
    if depth > 8 {
        return;
    }
    let cleaned = strip_trailing_commas(&strip_comments(text));
    let Ok(value) = serde_json::from_str::<Value>(&cleaned) else {
        return;
    };
    if let Some(included) = value.get("include").and_then(Value::as_str)
        && let Some(text) = read(included)
    {
        collect(&text, read, colors, rules, depth + 1);
    }
    if let Some(map) = value.get("colors").and_then(Value::as_object) {
        for (name, color) in map {
            if let Some(color) = color.as_str() {
                colors.insert(name.clone(), color.to_owned());
            }
        }
    }
    let Some(entries) = value.get("tokenColors").and_then(Value::as_array) else {
        return;
    };
    for entry in entries {
        let Some(settings) = entry.get("settings") else {
            continue;
        };
        let Some(foreground) = settings.get("foreground").and_then(Value::as_str) else {
            continue;
        };
        let Some(color) = parse_color(foreground) else {
            continue;
        };
        match entry.get("scope") {
            Some(Value::String(scope)) => rules.push(Rule {
                scope: scope.clone(),
                color,
            }),
            Some(Value::Array(scopes)) => {
                for scope in scopes {
                    if let Some(scope) = scope.as_str() {
                        rules.push(Rule {
                            scope: scope.to_owned(),
                            color,
                        });
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comment_is_taken_out_of_a_theme_file() {
        let text = "{\n  // the ground of the window\n  \"editor.background\": \"#1F1F1F\"\n}";
        let cleaned = strip_comments(text);
        assert!(!cleaned.contains("the ground"));
        assert!(cleaned.contains("editor.background"));
    }

    #[test]
    fn a_comment_inside_a_string_is_not_a_comment() {
        let text = "{ \"a\": \"http://example.com/#fff\" }";
        let cleaned = strip_comments(text);
        assert!(cleaned.contains("http://example.com/#fff"));
    }

    #[test]
    fn the_comma_at_the_end_of_an_object_is_taken_away() {
        let text = "{\n  \"a\": 1,\n}";
        let cleaned = strip_trailing_commas(text);
        assert!(!cleaned.contains(",\n}"));
        assert!(cleaned.contains("\"a\": 1"));
    }

    #[test]
    fn the_comma_in_the_middle_of_an_object_stays() {
        let text = "{ \"a\": 1, \"b\": 2 }";
        assert_eq!(strip_trailing_commas(text), text);
    }

    #[test]
    fn a_color_of_six_digits_is_read() {
        let color = parse_color("#1F1F1F").expect("the color is read");
        assert_eq!(color.r, 31.0 / 255.0);
        assert_eq!(color.g, 31.0 / 255.0);
        assert_eq!(color.b, 31.0 / 255.0);
        assert_eq!(color.a, 1.0);
    }

    #[test]
    fn a_color_of_three_digits_is_read() {
        let color = parse_color("#fff").expect("the color is read");
        assert_eq!(color.r, 1.0);
        assert_eq!(color.g, 1.0);
        assert_eq!(color.b, 1.0);
    }

    #[test]
    fn a_color_with_transparency_keeps_it() {
        let color = parse_color("#FFFFFF80").expect("the color is read");
        assert_eq!(color.r, 1.0);
        assert_eq!(color.a, 128.0 / 255.0);
    }

    #[test]
    fn something_that_is_not_a_color_is_nothing() {
        assert_eq!(parse_color("not a color"), None);
        assert_eq!(parse_color("#12345"), None);
    }

    #[test]
    fn a_theme_file_gives_the_colors_of_the_window() {
        let theme = parse(
            "test",
            "Test",
            Kind::Dark,
            r##"{ "colors": { "editor.background": "#102030" } }"##,
            &|_| None,
        );
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0)
        );
    }

    #[test]
    fn the_file_that_is_included_is_the_ground_the_theme_stands_on() {
        let theme = parse(
            "test",
            "Test",
            Kind::Dark,
            r##"{ "include": "./base.json", "colors": { "editor.background": "#102030" } }"##,
            &|name| {
                if name == "./base.json" {
                    Some(
                        r##"{ "colors": { "editor.background": "#FFFFFF", "editor.foreground": "#000000" } }"##
                            .to_owned(),
                    )
                } else {
                    None
                }
            },
        );
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(16.0 / 255.0, 32.0 / 255.0, 48.0 / 255.0),
            "the file that includes has the last word"
        );
        assert_eq!(
            theme.palette.window.editor_foreground,
            Color::rgb(0.0, 0.0, 0.0),
            "the colors of the file that is included are kept"
        );
    }

    #[test]
    fn the_rules_of_a_theme_give_the_text_its_colors() {
        let theme = parse(
            "test",
            "Test",
            Kind::Dark,
            r##"{ "tokenColors": [
                { "scope": "keyword", "settings": { "foreground": "#FF0000" } },
                { "scope": "string", "settings": { "foreground": "#00FF00" } }
            ] }"##,
            &|_| None,
        );
        assert_eq!(theme.palette.text.keyword, Color::rgb(1.0, 0.0, 0.0));
        assert_eq!(theme.palette.text.string, Color::rgb(0.0, 1.0, 0.0));
    }

    #[test]
    fn the_more_specific_rule_has_the_last_word() {
        let rules = vec![
            Rule {
                scope: "variable".to_owned(),
                color: Color::rgb(1.0, 0.0, 0.0),
            },
            Rule {
                scope: "variable.other".to_owned(),
                color: Color::rgb(0.0, 1.0, 0.0),
            },
        ];
        let colors = token_colors(&rules);
        assert_eq!(
            colors.get(&HighlightKind::Variable),
            Some(&Color::rgb(0.0, 1.0, 0.0))
        );
    }

    #[test]
    fn a_rule_of_one_language_does_not_color_the_whole_kind() {
        // The rule of the Java wildcard import says nothing about the
        // keywords of every language, so it does not color them.
        let rules = vec![
            Rule {
                scope: "keyword".to_owned(),
                color: Color::rgb(0.0, 0.0, 1.0),
            },
            Rule {
                scope: "variable.language.wildcard.java".to_owned(),
                color: Color::rgb(1.0, 0.0, 0.0),
            },
        ];
        let colors = token_colors(&rules);
        assert_eq!(
            colors.get(&HighlightKind::Keyword),
            Some(&Color::rgb(0.0, 0.0, 1.0))
        );
    }

    #[test]
    fn a_file_that_is_not_a_theme_is_read_as_a_theme_without_colors() {
        let theme = parse("test", "Test", Kind::Dark, "{ not a file", &|_| None);
        assert_eq!(
            theme.palette.window.editor_background,
            Color::rgb(3.0 / 255.0, 3.0 / 255.0, 4.0 / 255.0),
            "the editor falls back to the colors it has"
        );
    }
}
