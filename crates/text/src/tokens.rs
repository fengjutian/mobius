//! Where the tokens of a text are.
//!
//! A tokenizer is a vocabulary and a set of rules, and the vocabulary of a
//! model is not ours to keep: it is megabytes of pairs that belong to the
//! model, not to the editor. What the editor needs is the **boundary index**
//! ([ADR-0014] §4): where a token starts and ends, so that a budget can be
//! counted in tokens, and a byte offset can be turned into a token offset.
//!
//! The rules are the ones the tokenizers of code agree on:
//!
//! - a word of letters and digits is worth about one token for every four
//!   characters: `let` is one token, `value` is one, `configuration` is four;
//! - a wide character (Chinese, Japanese, Korean) is worth a token of its own;
//! - a run of white space is worth one token, however long it is;
//! - a punctuation mark is worth a token of its own.
//!
//! The number that comes out of this is not the number the model counts — the
//! model counts with its own vocabulary. It is a number that is **about right
//! and the same every time**, which is what a budget needs: a budget that
//! wobbles cuts text at random.
//!
//! [ADR-0014]: ../../../docs/adr/0014-context-builder.md

/// The tokens of a text, and where they start.
///
/// The index holds the byte offset where each token starts. The text between
/// two offsets is one token.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TokenIndex {
    /// The byte offset where each token starts.
    starts: Vec<usize>,
    /// How many bytes the text has.
    len: usize,
}

impl TokenIndex {
    /// The tokens of the text.
    pub fn of(text: &str) -> Self {
        let mut starts: Vec<usize> = Vec::new();
        let mut chars = text.char_indices().peekable();
        while let Some((start, ch)) = chars.next() {
            if is_wide(ch) {
                // A wide character is a token of its own.
                starts.push(start);
                continue;
            }
            if ch.is_whitespace() {
                // A run of white space is one token.
                starts.push(start);
                while chars.peek().is_some_and(|(_, next)| next.is_whitespace()) {
                    chars.next();
                }
                continue;
            }
            if is_word_char(ch) {
                // A word is one token for every four characters.
                let mut word: Vec<usize> = vec![start];
                while let Some(&(next_start, next_ch)) = chars.peek() {
                    if !is_word_char(next_ch) {
                        break;
                    }
                    chars.next();
                    word.push(next_start);
                }
                let mut index = 0;
                while index < word.len() {
                    starts.push(word[index]);
                    index += 4;
                }
                continue;
            }
            // A punctuation mark is a token of its own.
            starts.push(start);
        }
        TokenIndex {
            starts,
            len: text.len(),
        }
    }

    /// How many tokens the text has.
    pub fn count(&self) -> usize {
        self.starts.len()
    }

    /// Whether the text has no tokens at all.
    pub fn is_empty(&self) -> bool {
        self.starts.is_empty()
    }

    /// Where the token with this number starts.
    ///
    /// The token past the end starts at the end of the text: the text is cut
    /// there, and the cut is at a boundary.
    pub fn start_of(&self, token: usize) -> usize {
        match self.starts.get(token) {
            Some(start) => *start,
            None => self.len,
        }
    }

    /// Which token the byte at this offset is in.
    ///
    /// The byte past the end of the text is in the token past the end.
    pub fn token_of(&self, byte: usize) -> usize {
        match self.starts.binary_search(&byte) {
            Ok(index) => index,
            Err(index) => index.saturating_sub(1),
        }
    }

    /// The text of the first `tokens` tokens.
    ///
    /// The cut is at a boundary of a token, so the text that is left is whole
    /// tokens and not half of one.
    pub fn head_within(&self, text: &str, tokens: usize) -> String {
        let cut = floor_char_boundary(text, self.start_of(tokens));
        text[..cut].to_owned()
    }

    /// The text of the last `tokens` tokens.
    ///
    /// The cut is at a boundary of a token, so the text that is left is whole
    /// tokens and not half of one.
    pub fn tail_within(&self, text: &str, tokens: usize) -> String {
        let count = self.count();
        if count <= tokens {
            return text.to_owned();
        }
        let cut = floor_char_boundary(text, self.start_of(count - tokens));
        text[cut..].to_owned()
    }
}

/// How many tokens a text is worth.
///
/// This is the number a budget is counted in. It is not the number the model
/// counts — the model counts with its own vocabulary — but it is about right,
/// and it is the same every time.
pub fn token_count(text: &str) -> usize {
    TokenIndex::of(text).count()
}

/// Where the tokens of the text start.
///
/// The offsets are the byte offsets where a token starts; the text between
/// two of them is one token.
pub fn token_boundaries(text: &str) -> Vec<usize> {
    TokenIndex::of(text).starts
}

/// Whether a character is one that a tokenizer counts as a token of its own.
///
/// These are the characters that are written with a full width: the Chinese
/// and the Japanese, the Korean, and the punctuation that goes with them.
fn is_wide(ch: char) -> bool {
    matches!(ch as u32,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x20000..=0x2FA1F)
}

/// Whether a character is part of a word.
///
/// A word is a run of letters, digits and underscores: the things that are
/// written together and are read together.
fn is_word_char(ch: char) -> bool {
    !is_wide(ch) && (ch.is_alphanumeric() || ch == '_')
}

/// The offset before the character that starts at `offset`.
///
/// The offsets of the index are always at the start of a character, so this
/// is only a safety net for the callers that pass an offset of their own.
fn floor_char_boundary(text: &str, offset: usize) -> usize {
    let mut offset = offset.min(text.len());
    while offset > 0 && !text.is_char_boundary(offset) {
        offset -= 1;
    }
    offset
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_word_is_one_token() {
        assert_eq!(token_count("let"), 1);
        assert_eq!(token_count("val"), 1);
    }

    #[test]
    fn a_longer_word_is_a_token_for_every_four_characters() {
        assert_eq!(token_count("abcd"), 1);
        assert_eq!(token_count("abcde"), 2);
        assert_eq!(token_count("configuration"), 4);
    }

    #[test]
    fn a_wide_character_is_a_token_of_its_own() {
        assert_eq!(token_count("变量"), 2);
        assert_eq!(token_count("a变"), 2);
    }

    #[test]
    fn a_run_of_white_space_is_one_token() {
        assert_eq!(token_count("    "), 1);
        assert_eq!(token_count("\n\n"), 1);
    }

    #[test]
    fn a_punctuation_mark_is_a_token_of_its_own() {
        // "let" " " "valu" "e" " " "=" " " "1" ";"
        assert_eq!(token_count("let value = 1;"), 9);
    }

    #[test]
    fn the_boundaries_say_where_the_tokens_start() {
        let text = "let value = 1;";
        let boundaries = token_boundaries(text);
        assert_eq!(boundaries, vec![0, 3, 4, 8, 9, 10, 11, 12, 13]);
        for pair in boundaries.windows(2) {
            assert!(!text[pair[0]..pair[1]].is_empty(), "no token is empty");
        }
    }

    #[test]
    fn a_byte_is_told_which_token_it_is_in() {
        let index = TokenIndex::of("let value = 1;");
        assert_eq!(index.token_of(0), 0);
        assert_eq!(index.token_of(3), 1);
        assert_eq!(index.token_of(4), 2);
        assert_eq!(index.token_of(100), 8);
    }

    #[test]
    fn the_text_of_the_first_tokens_is_cut_at_a_boundary() {
        let index = TokenIndex::of("let value = 1;");
        assert_eq!(index.head_within("let value = 1;", 2), "let ");
        assert_eq!(index.tail_within("let value = 1;", 2), "1;");
        assert_eq!(index.head_within("let value = 1;", 99), "let value = 1;");
    }

    #[test]
    fn a_text_with_no_tokens_is_empty() {
        let index = TokenIndex::of("");
        assert!(index.is_empty());
        assert_eq!(index.count(), 0);
        assert_eq!(index.head_within("", 3), "");
        assert_eq!(index.tail_within("", 3), "");
    }

    #[test]
    fn the_count_is_the_same_every_time() {
        let text = "fn main() { let x = 1; }";
        assert_eq!(token_count(text), token_count(text));
    }
}
