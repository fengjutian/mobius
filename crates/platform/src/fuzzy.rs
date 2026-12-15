//! Finding the thing that the letters the person typed stand for.
//!
//! A person who writes `fb` in the command panel means the command that is
//! called `formatBar`, not the command whose name has the letters `f` and `b`
//! next to each other. The scorer here says how well a text matches a word:
//! the letters of the word must be in the text, in the same order, and the
//! better they stand — right after each other, at the beginning of a word —
//! the better the match is.
//!
//! The scoring is the one of VS Code (`vs/base/common/fuzzyScorer.ts`): the
//! points are given letter by letter, and the letters that stand together are
//! worth the most. What is left out is the matrix of VS Code, which looks for
//! the best of several ways the word can lie in the text: here the letters
//! are taken at the first place they fit, which is the same answer in almost
//! every case.
//!
//! The same scorer serves the three places where a person writes a few
//! letters to find something: the completions of the language server, the
//! command panel and the quick open. They all answer the same question, so
//! they all give the same answer.

/// What a text that begins with the word is worth.
///
/// VS Code gives the words that stand at the front of the text a much higher
/// base score than the ones that are somewhere in the middle of it, so that
/// writing the beginning of a name finds that name first. The points of the
/// letters themselves are far below this number, so the front of the text
/// always wins.
const PREFIX_BONUS: i32 = 10_000;

/// How well the text of a thing matches the word that has been typed.
///
/// The word is in the text when its letters are in it, in the same order:
/// `fb` is in `FooBar`. The score says how well it is in there: a word that
/// stands at the front of the text is a better match than one that is spread
/// over it, and the letters that stand at the beginning of a word of the text
/// are a better match than the ones in the middle of it.
///
/// `None` means that the word is not in the text at all: the item is of
/// no use then.
pub fn the_score_of(text: &str, needle: &str) -> Option<i32> {
    if needle.is_empty() {
        return Some(0);
    }
    let letters: Vec<char> = text.chars().collect();
    let wanted: Vec<char> = needle.chars().collect();
    let mut score = 0i32;
    let mut taken = 0usize;
    // How many of the letters of the word stand together at the end.
    let mut standing = 0usize;
    // Where the last letter that matched stood.
    let mut last: Option<usize> = None;
    for (index, letter) in letters.iter().enumerate() {
        if taken >= wanted.len() {
            break;
        }
        if !the_same_letter(letter, &wanted[taken]) {
            continue;
        }
        // Does this letter stand right after the last one that matched?
        let together = last.is_some_and(|previous| previous + 1 == index);
        // The letters that stand together are worth more than letters that
        // stand apart: the second one of a run is worth six more, the third
        // twelve more, and so on.
        let bonus = if together {
            (standing.min(3) * 6 + standing.saturating_sub(3) * 3) as i32
        } else {
            0
        };
        score += 1 + bonus;
        // The case of the letter counts a little.
        if *letter == wanted[taken] {
            score += 1;
        }
        if index == 0 {
            // The very first letter of the text.
            score += 8;
        } else if let Some(separator) = the_separator_before(&letters, index) {
            // The letter stands at the beginning of a word: right after a
            // sign that is not a letter.
            score += separator;
        } else if letter.is_uppercase() && !together {
            // The hump of a name that is written in camel case. A letter that
            // stands right after the one before it is not a hump.
            score += 2;
        }
        standing = if together { standing + 1 } else { 1 };
        last = Some(index);
        taken += 1;
    }
    if taken < wanted.len() {
        return None;
    }
    // A text that begins with the word is a better match than one that holds
    // it somewhere in the middle.
    if begins_with_the_word(&letters, &wanted) {
        score += PREFIX_BONUS;
    }
    Some(score)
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

/// Whether two letters are the same letter.
///
/// The case does not count: `for` finds「格式化」as well as `FOR`.
pub fn the_same_letter(left: &char, right: &char) -> bool {
    if left == right {
        return true;
    }
    if left.is_ascii() && right.is_ascii() {
        return left.eq_ignore_ascii_case(right);
    }
    // The letters that are not ASCII may still have a case: `Ä` and `ä` are
    // the same letter.
    left.to_lowercase().eq(right.to_lowercase())
}

/// What the sign before a letter is worth, when it begins a word.
///
/// A path separator is worth more than the other signs: a person who writes
/// `mr` means the file in the folder `src`, not the file whose name holds
/// the letters apart.
fn the_separator_before(letters: &[char], index: usize) -> Option<i32> {
    if index == 0 {
        return None;
    }
    let before = letters[index - 1];
    if before == '/' || before == '\\' {
        return Some(5);
    }
    if matches!(before, '_' | '-' | '.' | ' ' | '\'' | '"' | ':') {
        return Some(4);
    }
    None
}

/// Whether the text begins with the word.
fn begins_with_the_word(letters: &[char], wanted: &[char]) -> bool {
    letters.len() >= wanted.len()
        && letters
            .iter()
            .zip(wanted.iter())
            .all(|(letter, wanted)| the_same_letter(letter, wanted))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_that_is_not_in_the_text_is_not_a_match() {
        assert_eq!(the_score_of("FooBar", "zz"), None);
    }

    #[test]
    fn the_letters_of_the_word_may_stand_apart() {
        assert!(the_score_of("FooBar", "fb").is_some());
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
    }

    #[test]
    fn the_letters_that_are_not_ascii_have_a_case_too() {
        assert!(the_score_of("Ärger", "ä").is_some());
    }
}
