//! Finding the thing that the letters the person typed stand for.
//!
//! A person who writes `fb` in the command panel means the command that is
//! called `formatBar`, not the command whose name has the letters `f` and `b`
//! next to each other. The scorer here says how well a text matches a word:
//! the letters of the word must be in the text, in the same order, and the
//! better they stand — right after each other, at the beginning of a word —
//! the better the match is.
//!
//! The scoring is the one of VS Code (`vendor/vscode-fuzzy/scoreFuzzy.ts`,
//! MIT) and it has two layers, both of them here:
//!
//! 1. The score of a text: every way the word can lie in the text is scored,
//!    and the best of them wins. The points are given letter by letter: a
//!    letter that stands right after the one before it is worth more, a letter
//!    at the beginning of a word is worth more than one in the middle of it,
//!    and the case of the letters counts a little.
//! 2. The score of a thing that has a name and a description: the name is
//!    looked at first, and a name that *begins* with the word is worth much
//!    more than one that holds the word somewhere in the middle. Only when
//!    the name does not hold the word at all is the description looked at.
//!
//! The same scorer serves every place where a person writes a few letters to
//! find something: the completions of the language server, the command panel,
//! the quick open and the symbols of the file. They all answer the same
//! question, so they all give the same answer.

use std::ops::Range;

/// The base score of a thing whose name begins with the word.
///
/// The points of the letters themselves are far below this number, so a name
/// that begins with the word always wins: writing the beginning of a name
/// finds that name first.
const LABEL_PREFIX_SCORE_THRESHOLD: i32 = 1 << 17;

/// The base score of a thing whose name holds the word somewhere.
const LABEL_SCORE_THRESHOLD: i32 = 1 << 16;

/// How well a text that begins with the word is worth.
///
/// This is the share of the name that the word takes, in hundredths: of the
/// names `window.ts` and `windowActions.ts`, the word `window` is the bigger
/// share of the first one, and so the first one is the better match.
fn the_share_of_the_word(needle: &str, label: &str) -> i32 {
    let name = label.chars().count();
    if name == 0 {
        return 0;
    }
    let word = needle.chars().count();
    ((word * 100 + name / 2) / name) as i32
}

/// How well the text of a thing matches the word that has been typed.
///
/// The word is in the text when its letters are in it, in the same order:
/// `fb` is in `FooBar`. The score says how well it is in there: the letters
/// that stand at the front of the text are a better match than ones that are
/// spread over it, and the letters that stand at the beginning of a word of
/// the text are a better match than the ones in the middle of it.
///
/// `None` means that the word is not in the text at all: the item is of
/// no use then.
pub fn the_score_of(text: &str, needle: &str) -> Option<i32> {
    the_match_of(text, needle).map(|found| found.score)
}

/// How well the text of a thing matches the word, and where the letters of the
/// word matched.
///
/// The places are given in bytes, the way the text of a file is counted.
pub fn the_match_of(text: &str, needle: &str) -> Option<FuzzyMatch> {
    if needle.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            ranges: Vec::new(),
        });
    }
    let letters: Vec<char> = text.chars().collect();
    let wanted: Vec<char> = needle.chars().collect();
    if letters.is_empty() || letters.len() < wanted.len() {
        return None;
    }
    // The letters of the word have to be in the text, in the same order.
    if !the_letters_are_there(&letters, &wanted) {
        return None;
    }
    let (score, places) = the_score_of_the_matrix(&letters, &wanted);
    Some(FuzzyMatch {
        score,
        ranges: the_ranges_of(&letters, &places),
    })
}

/// How well the text of a thing matches the word, and where the letters of the
/// word matched.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FuzzyMatch {
    /// How well the word is in the text: the bigger, the better.
    pub score: i32,
    /// Where in the text the letters of the word matched, in bytes.
    ///
    /// The letters that stand next to each other are one place.
    pub ranges: Vec<Range<usize>>,
}

/// The best score of a thing, over the texts that are looked at.
///
/// A command is found by its name, by its id and by the group it is in: the
/// best of the three is the score of the command.
pub fn the_best_score_of<'a>(
    texts: impl IntoIterator<Item = &'a str>,
    needle: &str,
) -> Option<i32> {
    texts
        .into_iter()
        .filter_map(|text| the_score_of(text, needle))
        .max()
}

/// How well a thing matches the word, and where the letters of the word
/// matched in its name and in its description.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThingScore {
    /// How well the thing matches the word: the bigger, the better.
    pub score: i32,
    /// Where in the name the letters of the word matched, in bytes.
    pub label_match: Vec<Range<usize>>,
    /// Where in the description the letters of the word matched, in bytes.
    pub description_match: Vec<Range<usize>>,
}

/// How well a thing with a name and a description matches the word.
///
/// The name is looked at first. A name that begins with the word is worth
/// much more than one that holds the word somewhere in the middle, so that
/// writing the beginning of a name finds that name first. Only when the name
/// does not hold the word at all is the description looked at, and then the
/// description and the name are looked at together, the way VS Code does it.
pub fn the_score_of_a_thing(
    label: &str,
    description: Option<&str>,
    needle: &str,
) -> Option<ThingScore> {
    if needle.is_empty() {
        return Some(ThingScore {
            score: 0,
            label_match: Vec::new(),
            description_match: Vec::new(),
        });
    }
    // The name of the thing.
    if let Some(found) = the_match_of(label, needle)
        && found.score > 0
    {
        let (base, label_match) = match the_prefix_of(label, needle) {
            Some(place) => (
                LABEL_PREFIX_SCORE_THRESHOLD + the_share_of_the_word(needle, label),
                vec![place],
            ),
            None => (LABEL_SCORE_THRESHOLD, found.ranges),
        };
        return Some(ThingScore {
            score: base + found.score,
            label_match,
            description_match: Vec::new(),
        });
    }
    // The description of the thing.
    let description = description?;
    let together = format!("{description}{label}");
    let found = the_match_of(&together, needle)?;
    if found.score == 0 {
        return None;
    }
    let (label_match, description_match) = the_split_of(&found.ranges, description.len());
    Some(ThingScore {
        score: found.score,
        label_match,
        description_match,
    })
}

/// The place of the word at the front of the name, when the name begins with
/// it.
///
/// The case of the letters does not count: `Set` begins with `set`.
fn the_prefix_of(label: &str, needle: &str) -> Option<Range<usize>> {
    let name: Vec<char> = label.chars().collect();
    let word: Vec<char> = needle.chars().collect();
    if name.len() < word.len() {
        return None;
    }
    let begins = name
        .iter()
        .zip(word.iter())
        .all(|(letter, wanted)| the_same_letter(*letter, *wanted));
    if !begins {
        return None;
    }
    Some(0..needle.len())
}

/// The places of a match, split into the ones of the description and the ones
/// of the name.
///
/// The name stands behind the description in the text that was scored, so the
/// places of the name are moved back by the length of the description.
fn the_split_of(
    ranges: &[Range<usize>],
    description_length: usize,
) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let mut label: Vec<Range<usize>> = Vec::new();
    let mut description: Vec<Range<usize>> = Vec::new();
    for place in ranges {
        if place.start < description_length && place.end > description_length {
            // The place lies on both sides of the two texts.
            label.push(0..place.end - description_length);
            description.push(place.start..description_length);
        } else if place.start >= description_length {
            label.push(place.start - description_length..place.end - description_length);
        } else {
            description.push(place.clone());
        }
    }
    (label, description)
}

/// Whether two letters are the same letter.
///
/// The case does not count: `for` finds「格式化」as well as `FOR`.
pub fn the_same_letter(left: char, right: char) -> bool {
    if left == right {
        return true;
    }
    if is_a_separator(left) {
        // A path separator is a path separator, whichever way it is written.
        return is_a_separator(right);
    }
    // The first letter of the small form is what counts: `İ` is a small `i`
    // with a dot above it, and the dot is not a letter of its own here.
    the_small_letter(left) == the_small_letter(right)
}

/// The small form of a letter, its first letter.
fn the_small_letter(letter: char) -> char {
    letter.to_lowercase().next().unwrap_or(letter)
}

/// Whether the character is a path separator.
fn is_a_separator(character: char) -> bool {
    character == '/' || character == '\\'
}

/// What the sign before a letter is worth, when it begins a word.
///
/// A path separator is worth more than the other signs: a person who writes
/// `mr` means the file in the folder `src`, not the file whose name holds the
/// letters apart.
fn the_separator_before(letters: &[char], index: usize) -> Option<i32> {
    if index == 0 {
        return None;
    }
    let before = letters[index - 1];
    if is_a_separator(before) {
        return Some(5);
    }
    if matches!(before, '_' | '-' | '.' | ' ' | '\'' | '"' | ':') {
        return Some(4);
    }
    None
}

/// Whether the letters of the word are in the text, in the same order.
fn the_letters_are_there(letters: &[char], wanted: &[char]) -> bool {
    let mut taken = 0;
    for letter in letters {
        if taken >= wanted.len() {
            break;
        }
        if the_same_letter(wanted[taken], *letter) {
            taken += 1;
        }
    }
    taken == wanted.len()
}

/// The score of every way the word can lie in the text, and the best of them.
///
/// This is the matrix of VS Code: the score of the word that ends at every
/// letter of the text, and the length of the run of letters that stand
/// together. The best way is the one that is found by walking back from the
/// end.
fn the_score_of_the_matrix(letters: &[char], wanted: &[char]) -> (i32, Vec<usize>) {
    let target_length = letters.len();
    let query_length = wanted.len();
    let mut scores = vec![0i32; query_length * target_length];
    let mut runs = vec![0i32; query_length * target_length];
    for query_index in 0..query_length {
        let wanted_letter = wanted[query_index];
        for target_index in 0..target_length {
            let current = query_index * target_length + target_index;
            // The score of this letter of the word, standing earlier in the
            // text: the best of them is carried along.
            let left = if target_index > 0 {
                scores[current - 1]
            } else {
                0
            };
            scores[current] = left;
            runs[current] = 0;
            let letter = letters[target_index];
            if !the_same_letter(wanted_letter, letter) {
                continue;
            }
            // The score of the word without its last letter, standing right
            // before this one.
            let diagonal = if query_index > 0 && target_index > 0 {
                scores[(query_index - 1) * target_length + target_index - 1]
            } else {
                0
            };
            if query_index > 0 && diagonal == 0 {
                // The letters before this one have to have matched already.
                continue;
            }
            let run = if query_index > 0 && target_index > 0 {
                runs[(query_index - 1) * target_length + target_index - 1]
            } else {
                0
            };
            let score =
                diagonal + the_points_of_the_letter(wanted_letter, letters, target_index, run);
            if score >= left {
                runs[current] = run + 1;
                scores[current] = score;
            }
        }
    }
    // The places of the match, found by walking back from the end.
    let mut places: Vec<usize> = Vec::new();
    let mut query_index = query_length as i64 - 1;
    let mut target_index = target_length as i64 - 1;
    while query_index >= 0 && target_index >= 0 {
        let current = query_index as usize * target_length + target_index as usize;
        if runs[current] == 0 {
            // This letter is not one of the match: the match stands earlier.
            target_index -= 1;
            continue;
        }
        places.push(target_index as usize);
        query_index -= 1;
        target_index -= 1;
    }
    places.reverse();
    (scores[query_length * target_length - 1], places)
}

/// What a letter of the word is worth where it stands.
fn the_points_of_the_letter(wanted: char, letters: &[char], index: usize, run: i32) -> i32 {
    // The letter matches.
    let mut score = 1;
    // The letters that stand together are worth more: the second one of a run
    // is worth six more, the third twelve more, and so on.
    if run > 0 {
        score += run.min(3) * 6 + (run - 3).max(0) * 3;
    }
    // The case of the letter counts a little.
    if wanted == letters[index] {
        score += 1;
    }
    if index == 0 {
        // The very first letter of the text.
        score += 8;
    } else if let Some(separator) = the_separator_before(letters, index) {
        // The letter stands at the beginning of a word: right after a sign
        // that is not a letter.
        score += separator;
    } else if letters[index].is_ascii_uppercase() && run == 0 {
        // The hump of a name that is written in camel case. A letter that
        // stands right after the one before it is not a hump.
        score += 2;
    }
    score
}

/// The places of the match, in bytes.
///
/// The places that stand next to each other are one place.
fn the_ranges_of(letters: &[char], places: &[usize]) -> Vec<Range<usize>> {
    let mut offsets: Vec<usize> = Vec::with_capacity(letters.len());
    let mut at = 0;
    for letter in letters {
        offsets.push(at);
        at += letter.len_utf8();
    }
    let mut ranges: Vec<Range<usize>> = Vec::new();
    for place in places {
        let start = offsets[*place];
        let end = start + letters[*place].len_utf8();
        if let Some(last) = ranges.last_mut()
            && last.end == start
        {
            last.end = end;
            continue;
        }
        ranges.push(start..end);
    }
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scores of VS Code, taken from the scorer of VS Code itself.
    ///
    /// The file is `vendor/vscode-fuzzy/scoreFuzzy.ts`; the numbers are the
    /// ones it gives, so the two answers are the same answer.
    #[test]
    fn the_scores_are_the_scores_of_vs_code() {
        let cases: [(&str, &str, i32); 12] = [
            ("HelLo-World", "HelLo-World", 280),
            ("HelLo-World", "hello-world", 277),
            ("HelLo-World", "HW", 16),
            ("HelLo-World", "hw", 14),
            ("HelLo-World", "H", 10),
            ("HelLo-World", "h", 9),
            ("HelLo-World", "W", 6),
            ("HelLo-World", "Ld", 6),
            ("HelLo-World", "ld", 5),
            ("HelLo-World", "w", 5),
            ("HelLo-World", "L", 4),
            ("HelLo-World", "l", 3),
        ];
        for (text, needle, expected) in cases {
            assert_eq!(
                the_score_of(text, needle),
                Some(expected),
                "{text} for {needle}"
            );
        }
    }

    /// The scores of the paths, taken from the scorer of VS Code.
    #[test]
    fn the_scores_of_the_paths_are_the_scores_of_vs_code() {
        let cases: [(&str, &str, i32); 7] = [
            ("src/main.rs", "smr", 23),
            ("src/main.rs", "main", 49),
            ("crates/platform/src/app/language/mod.rs", "plm", 22),
            ("crates/platform/src/app/language/mod.rs", "language", 159),
            ("README.md", "rm", 15),
            ("a/b/c/d.rs", "abcd", 31),
            ("中文/文件.rs", "文件", 15),
        ];
        for (text, needle, expected) in cases {
            assert_eq!(
                the_score_of(text, needle),
                Some(expected),
                "{text} for {needle}"
            );
        }
    }

    #[test]
    fn the_letters_that_match_the_separators_are_the_separators_of_both_kinds() {
        // VS Code: a slash and a backslash are the same sign.
        assert_eq!(the_score_of("a\\b", "a/b"), Some(36));
        assert_eq!(the_score_of("a/b", "a\\b"), Some(36));
    }

    #[test]
    fn a_letter_that_is_not_in_the_text_is_not_a_match() {
        assert_eq!(the_score_of("HelLo-World", "4"), None);
        assert!(the_score_of("abc", "ac").is_some());
    }

    #[test]
    fn the_letters_may_stand_apart() {
        // VS Code: the letters of `ac` in `abc` are worth twelve.
        assert_eq!(the_score_of("abc", "ac"), Some(12));
    }

    #[test]
    fn the_place_of_the_match_is_the_place_of_the_letters() {
        let found = the_match_of("abc", "ac").expect("it matches");
        assert_eq!(found.ranges, vec![0..1, 2..3]);
        let found = the_match_of("src/main.rs", "smr").expect("it matches");
        assert_eq!(found.ranges, vec![0..1, 4..5, 9..10]);
    }

    #[test]
    fn the_places_of_a_match_in_a_text_that_is_not_english_are_in_bytes() {
        let found = the_match_of("打开文档", "开文").expect("it matches");
        assert_eq!(found.ranges, vec![3..9]);
        let found = the_match_of("Open File", "ope").expect("it matches");
        assert_eq!(found.ranges, vec![0..3]);
        assert_eq!(the_match_of("Open", "xyz"), None);
    }

    #[test]
    fn the_places_of_a_match_in_a_path_are_in_bytes() {
        // The second `文` of the path is the one that matches: it stands
        // behind the separator.
        let found = the_match_of("中文/文件.rs", "文件").expect("it matches");
        assert_eq!(found.ranges, vec![7..13]);
    }

    #[test]
    fn a_word_that_is_not_in_the_text_is_not_a_match() {
        assert_eq!(the_score_of("FooBar", "zz"), None);
    }

    #[test]
    fn the_case_of_the_letters_does_not_count() {
        assert!(the_score_of("FooBar", "FB").is_some());
        assert!(the_score_of("foo bar", "FB").is_some());
    }

    #[test]
    fn the_letters_that_stand_together_are_worth_more() {
        let together = the_score_of("abc", "abc").expect("it matches");
        let apart = the_score_of("a b c", "abc").expect("it matches");
        assert!(together > apart, "{together} is not better than {apart}");
    }

    #[test]
    fn the_letters_at_the_beginning_of_a_word_are_a_better_match() {
        let hump = the_score_of("FooBar", "fb").expect("it matches");
        let middle = the_score_of("Foobar", "fb").expect("it matches");
        assert!(hump > middle, "{hump} is not better than {middle}");
    }

    #[test]
    fn a_text_that_begins_with_the_word_is_a_better_match() {
        let front = the_score_of("settings.json", "sett").expect("it matches");
        let inside = the_score_of("my settings.json", "sett").expect("it matches");
        assert!(front > inside, "{front} is not better than {inside}");
    }

    #[test]
    fn the_best_of_several_texts_is_the_score_of_the_thing() {
        let best = the_best_score_of(["nothing here", "FooBar"], "fb").expect("it matches");
        assert_eq!(best, the_score_of("FooBar", "fb").expect("it matches"));
    }

    #[test]
    fn an_empty_word_matches_everything() {
        assert_eq!(the_score_of("anything", ""), Some(0));
        assert_eq!(
            the_match_of("anything", "").expect("it matches").ranges,
            Vec::new()
        );
    }

    #[test]
    fn the_letters_that_are_not_ascii_have_a_case_too() {
        assert!(the_score_of("Ärger", "ä").is_some());
    }

    #[test]
    fn a_name_that_begins_with_the_word_is_worth_much_more() {
        // VS Code: a name that begins with the word gets a much higher base
        // score than one that holds the word in the middle.
        let front = the_score_of_a_thing("settings.json", None, "sett").expect("it matches");
        let inside = the_score_of_a_thing("my settings.json", None, "sett").expect("it matches");
        assert!(
            front.score > inside.score,
            "{} is not better than {}",
            front.score,
            inside.score
        );
        // The word at the front of the name is the place that is marked.
        assert_eq!(front.label_match, vec![0..4]);
    }

    #[test]
    fn a_shorter_name_holds_more_of_the_word() {
        // VS Code: of `window.ts` and `windowActions.ts`, the word `window`
        // is the bigger share of the first one.
        let short = the_score_of_a_thing("window.ts", None, "window").expect("it matches");
        let long = the_score_of_a_thing("windowActions.ts", None, "window").expect("it matches");
        assert!(
            short.score > long.score,
            "{} is not better than {}",
            short.score,
            long.score
        );
    }

    #[test]
    fn a_description_is_looked_at_when_the_name_does_not_hold_the_word() {
        let found = the_score_of_a_thing("main.rs", Some("src"), "src").expect("it matches");
        // The word is in the description, so the name is not marked.
        assert!(found.label_match.is_empty());
        assert_eq!(found.description_match, vec![0..3]);
    }

    #[test]
    fn a_thing_that_holds_the_word_nowhere_is_not_a_match() {
        assert_eq!(the_score_of_a_thing("main.rs", Some("src"), "zzz"), None);
    }
}
