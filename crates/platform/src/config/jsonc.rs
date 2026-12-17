//! Reading a JSON file that may have comments in it.
//!
//! The files of VS Code are **JSONC**: JSON with comments, and with commas
//! that dangle at the end of a table. The editor reads them the same way, so
//! that a file written for that editor is read here as it is.
//!
//! What is taken out:
//!
//! - a comment from `//` to the end of the line,
//! - a comment from `/*` to the `*/` that ends it,
//! - a comma that is the last thing in a table.
//!
//! What is **not** taken out: the `//` and the `/*` that are inside a string.
//! A path that says `https://example.org` is a path and not a comment, and a
//! regular expression that says `/*` is a regular expression.

use serde_json::Value;

/// Reads a JSON file that may have comments in it.
///
/// The text that is read is the text of the file. What is wrong with it is
/// said: the line and the column where the mistake is.
pub fn read(text: &str) -> Result<Value, String> {
    let plain = without_the_comments(text);
    let plain = without_the_dangling_commas(&plain);
    // A file that has nothing in it is nothing, not a mistake.
    if plain.trim().is_empty() {
        return Ok(Value::Null);
    }
    serde_json::from_str(&plain).map_err(|error| error.to_string())
}

/// The text without the comments in it.
fn without_the_comments(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut characters = text.chars().peekable();
    let mut in_a_string = false;
    let mut escaped = false;
    while let Some(character) = characters.next() {
        if in_a_string {
            out.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_a_string = false;
            }
            continue;
        }
        match character {
            '"' => {
                in_a_string = true;
                out.push(character);
            }
            '/' if characters.peek() == Some(&'/') => {
                // The comment goes to the end of the line. The line break
                // itself stays: the line numbers of the file do not move.
                for next in characters.by_ref() {
                    if next == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            '/' if characters.peek() == Some(&'*') => {
                // The comment goes to the `*/` that ends it. Nothing is left
                // behind: a file that is only a comment is an empty file.
                characters.next();
                let mut before = '\0';
                for next in characters.by_ref() {
                    if before == '*' && next == '/' {
                        break;
                    }
                    before = next;
                }
            }
            _ => out.push(character),
        }
    }
    out
}

/// The text without the commas that dangle at the end of a table.
fn without_the_dangling_commas(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut in_a_string = false;
    let mut escaped = false;
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if in_a_string {
            out.push(character);
            if escaped {
                escaped = false;
            } else if character == '\\' {
                escaped = true;
            } else if character == '"' {
                in_a_string = false;
            }
            index += 1;
            continue;
        }
        if character == '"' {
            in_a_string = true;
            out.push(character);
            index += 1;
            continue;
        }
        if character == ',' {
            // A comma that is the last thing in a table is left out. What
            // stands after it is the end of the table.
            let mut next = index + 1;
            while next < characters.len() && characters[next].is_whitespace() {
                next += 1;
            }
            if next < characters.len() && (characters[next] == '}' || characters[next] == ']') {
                index += 1;
                continue;
            }
        }
        out.push(character);
        index += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_line_that_says_nothing_is_read() {
        let value = read(r#"{"a": 1}"#).expect("the text is read");
        assert_eq!(value, json!({"a": 1}));
    }

    #[test]
    fn a_comment_at_the_end_of_a_line_is_left_out() {
        let value = read(
            r#"{
                // what the file is about
                "a": 1 // the number
            }"#,
        )
        .expect("the text is read");
        assert_eq!(value, json!({"a": 1}));
    }

    #[test]
    fn a_comment_between_two_stars_is_left_out() {
        let value = read(
            r#"{
                /* what the file is about */
                "a": 1
            }"#,
        )
        .expect("the text is read");
        assert_eq!(value, json!({"a": 1}));
    }

    #[test]
    fn a_comma_at_the_end_of_a_table_is_left_out() {
        let value = read(
            r#"{
                "a": 1,
                "b": [1, 2,],
            }"#,
        )
        .expect("the text is read");
        assert_eq!(value, json!({"a": 1, "b": [1, 2]}));
    }

    #[test]
    fn the_two_slashes_of_a_path_are_not_a_comment() {
        let value = read(r#"{"url": "https://example.org/a"}"#).expect("the text is read");
        assert_eq!(value, json!({"url": "https://example.org/a"}));
    }

    #[test]
    fn the_stars_of_a_regular_expression_are_not_a_comment() {
        let value = read(r#"{"pattern": "a/*b*/c"}"#).expect("the text is read");
        assert_eq!(value, json!({"pattern": "a/*b*/c"}));
    }

    #[test]
    fn a_comma_inside_a_string_is_not_a_dangling_one() {
        let value = read(r#"{"a": "one, two,"}"#).expect("the text is read");
        assert_eq!(value, json!({"a": "one, two,"}));
    }

    #[test]
    fn an_escaped_quote_does_not_end_the_string() {
        let value = read(r#"{"a": "say \" then, stop"}"#).expect("the text is read");
        assert_eq!(value, json!({"a": "say \" then, stop"}));
    }

    #[test]
    fn a_file_that_is_only_a_comment_is_empty() {
        let value = read("// nothing here\n").expect("the text is read");
        assert_eq!(value, Value::Null);
    }

    #[test]
    fn a_file_that_is_not_json_is_refused() {
        let reason = read("{ not json").expect_err("the text is refused");
        assert!(!reason.is_empty());
    }
}
