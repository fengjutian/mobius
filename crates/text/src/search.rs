//! Looking for text in a buffer under the rules of a search.
//!
//! A search has rules: the case of the letters may or may not count, the text
//! may have to be a whole word, and the text that is looked for may be a
//! regular expression. The rules are the same everywhere they are used — the
//! find bar of the editor and the search panel of the sidebar say the same
//! thing about what a match is, so the two ways of finding text in a project
//! do not disagree.
//!
//! The search runs over the lines of the rope, so the text of the document is
//! never copied whole: a hundred megabyte document is searched the same way a
//! small one is. A match is therefore always inside one line — a pattern that
//! reaches over a line break does not match, and a rule that needs the text
//! around a match looks at the ends of the line.

use std::ops::Range;

use crate::{Buffer, TextOffset};

/// The rules that are in force while text is looked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FindOptions {
    /// Whether the case of the letters counts.
    ///
    /// It does not count by default: the person who looks for `needle` is
    /// looking for `Needle` too.
    pub case_sensitive: bool,
    /// Whether the text has to be a whole word.
    ///
    /// It does not have to be by default: `cat` is found in `catalog` too.
    pub whole_word: bool,
    /// Whether the text that is looked for is a regular expression.
    pub regex: bool,
}

/// Why a search could not be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FindError {
    /// The regular expression does not compile.
    ///
    /// The message says why, so that a person who typed a pattern that is
    /// broken is told what is wrong with it instead of being shown nothing
    /// found.
    InvalidRegex(String),
}

impl std::fmt::Display for FindError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FindError::InvalidRegex(message) => write!(formatter, "正则表达式无效：{message}"),
        }
    }
}

impl std::error::Error for FindError {}

impl Buffer {
    /// The byte ranges of every place in the text that the query matches.
    ///
    /// The rules say what a match is: the case of the letters, the whole word
    /// and the regular expression.
    ///
    /// An empty query matches nothing: a search for nothing is not a search
    /// that finds everything.
    pub fn find_all_with(
        &self,
        query: &str,
        options: FindOptions,
    ) -> Result<Vec<Range<TextOffset>>, FindError> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let matcher = Matcher::new(query, options)?;
        let mut matches = Vec::new();
        for line in 0..self.line_count() {
            let range = self.line_range(line);
            let text = self.slice(range.clone());
            for (start, end) in matcher.matches(&text) {
                if options.whole_word && !is_whole_word(&text, start, end) {
                    continue;
                }
                matches.push(TextOffset(range.start.0 + start)..TextOffset(range.start.0 + end));
            }
        }
        Ok(matches)
    }
}

/// The thing that looks for the places of a query in a text.
enum Matcher {
    /// The query is a text that is looked for as it is.
    Text {
        /// The query, folded to lower case when the case does not count.
        needle: Vec<u8>,
        /// Whether the case of the letters counts.
        case_sensitive: bool,
    },
    /// The query is a regular expression.
    Regex(regex::Regex),
}

impl Matcher {
    /// The matcher for the query under the rules.
    fn new(query: &str, options: FindOptions) -> Result<Self, FindError> {
        if options.regex {
            let regex = regex::RegexBuilder::new(query)
                .case_insensitive(!options.case_sensitive)
                .build()
                .map_err(|error| FindError::InvalidRegex(error.to_string()))?;
            return Ok(Matcher::Regex(regex));
        }
        let needle = if options.case_sensitive {
            query.as_bytes().to_vec()
        } else {
            query
                .as_bytes()
                .iter()
                .map(|byte| byte.to_ascii_lowercase())
                .collect()
        };
        Ok(Matcher::Text {
            needle,
            case_sensitive: options.case_sensitive,
        })
    }

    /// The places of the query in the text, as byte ranges.
    fn matches(&self, text: &str) -> Vec<(usize, usize)> {
        match self {
            Matcher::Text {
                needle,
                case_sensitive,
            } => plain_matches(text, needle, *case_sensitive),
            Matcher::Regex(regex) => regex
                .find_iter(text)
                // A pattern that matches nothing takes no place: a place of
                // no length cannot be pointed at, and replacing it would
                // write the same text over and over.
                .filter(|found| found.end() > found.start())
                .map(|found| (found.start(), found.end()))
                .collect(),
        }
    }
}

/// The places of the needle in the text, as byte ranges.
///
/// Only the ASCII letters are folded, and folding an ASCII letter keeps its
/// length, so a place in the folded text is a place in the text itself.
fn plain_matches(text: &str, needle: &[u8], case_sensitive: bool) -> Vec<(usize, usize)> {
    if needle.is_empty() || needle.len() > text.len() {
        return Vec::new();
    }
    let bytes = text.as_bytes();
    let mut places = Vec::new();
    let mut from = 0usize;
    while from + needle.len() <= bytes.len() {
        let at = bytes[from..].windows(needle.len()).position(|window| {
            window == needle
                || (!case_sensitive
                    && window
                        .iter()
                        .zip(needle)
                        .all(|(left, right)| left.to_ascii_lowercase() == *right))
        });
        match at {
            Some(at) => {
                let start = from + at;
                let end = start + needle.len();
                places.push((start, end));
                // The next match starts where this one ended: matches do not
                // overlap.
                from = end;
            }
            None => break,
        }
    }
    places
}

/// Whether the character is part of a word.
///
/// A word is a run of letters, digits and underscores. Everything else — a
/// space, a dot, a bracket — stands between two words.
fn is_word_char(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// Whether the text between `start` and `end` is a whole word.
///
/// It is a whole word when the characters around it are not part of a word:
/// `cat` is a word in `the cat sat` and in `cat`, but not in `catalog`.
fn is_whole_word(text: &str, start: usize, end: usize) -> bool {
    let before = text[..start].chars().next_back();
    let after = text[end..].chars().next();
    !before.is_some_and(is_word_char) && !after.is_some_and(is_word_char)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buffer(text: &str) -> Buffer {
        Buffer::new(text)
    }

    fn places(text: &str, query: &str, options: FindOptions) -> Vec<(usize, usize)> {
        buffer(text)
            .find_all_with(query, options)
            .expect("the query is a pattern that compiles")
            .into_iter()
            .map(|range| (range.start.0, range.end.0))
            .collect()
    }

    #[test]
    fn the_text_is_found_in_the_text() {
        assert_eq!(
            places("one two one", "one", FindOptions::default()),
            vec![(0, 3), (8, 11)]
        );
    }

    #[test]
    fn an_empty_query_finds_nothing() {
        assert!(places("one two one", "", FindOptions::default()).is_empty());
    }

    #[test]
    fn the_case_does_not_count_until_it_is_asked_to() {
        let options = FindOptions::default();
        assert_eq!(places("One ONE one", "one", options).len(), 3);
        assert_eq!(
            places(
                "One ONE one",
                "one",
                FindOptions {
                    case_sensitive: true,
                    ..options
                }
            ),
            vec![(8, 11)]
        );
    }

    #[test]
    fn the_text_has_to_be_a_whole_word_when_it_is_asked_for() {
        let options = FindOptions {
            whole_word: true,
            ..FindOptions::default()
        };
        assert_eq!(
            places("cat catalog cat", "cat", options),
            vec![(0, 3), (12, 15)]
        );
    }

    #[test]
    fn a_regular_expression_finds_what_it_says() {
        let options = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        assert_eq!(
            places("a1 b2 c3", "[a-c]\\d", options),
            vec![(0, 2), (3, 5), (6, 8)]
        );
    }

    #[test]
    fn a_regular_expression_that_does_not_compile_says_why() {
        let options = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        let error = buffer("one")
            .find_all_with("[unclosed", options)
            .unwrap_err();
        assert!(
            matches!(&error, FindError::InvalidRegex(message) if !message.is_empty()),
            "the error says what is wrong: {error}"
        );
    }

    #[test]
    fn a_regular_expression_and_a_whole_word_can_be_asked_for_at_once() {
        let options = FindOptions {
            regex: true,
            whole_word: true,
            ..FindOptions::default()
        };
        assert_eq!(
            places("cat catalog cat", "c.t", options),
            vec![(0, 3), (12, 15)]
        );
    }

    #[test]
    fn the_case_of_a_regular_expression_does_not_count_until_it_is_asked_to() {
        let options = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        assert_eq!(places("One ONE one", "one", options).len(), 3);
        let strict = FindOptions {
            regex: true,
            case_sensitive: true,
            ..FindOptions::default()
        };
        assert_eq!(places("One ONE one", "one", strict), vec![(8, 11)]);
    }

    #[test]
    fn a_match_is_found_on_every_line_of_the_document() {
        assert_eq!(
            places("one\ntwo\none", "one", FindOptions::default()),
            vec![(0, 3), (8, 11)]
        );
    }

    #[test]
    fn a_pattern_that_matches_nothing_takes_no_place() {
        let options = FindOptions {
            regex: true,
            ..FindOptions::default()
        };
        assert!(places("one two", "x*", options).is_empty());
    }
}
