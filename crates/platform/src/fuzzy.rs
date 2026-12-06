//! Finding the thing that the letters the person typed stand for.
//!
//! A person who writes `fb` in the command panel means the command that is
//! called `formatBar`, not the command whose name has the letters `f` and `b`
//! next to each other. The scorer here says how well a text matches a word:
//! the letters of the word must be in the text, in the same order, and the
//! closer they stand to the front of the text and to the beginning of a word,
//! the better the match is.
//!
//! The same scorer serves the three places where a person writes a few
//! letters to find something: the completions of the language server, the
//! command panel and the quick open. They all answer the same question, so
//! they all give the same answer.

/// How well the text of a thing matches the word that has been typed.
///
/// The word is in the text when its letters are in it, in the same order:
/// `fb` is in `FooBar`. The score says how well it is in there: a word
/// that stands at the front of the text is a better match than one that is
/// spread over it, and the letters that stand at the beginning of a word
/// of the text are a better match than the ones in the middle of it.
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
    let mut first = None;
    let mut last = None;
    for (index, letter) in letters.iter().enumerate() {
        if taken >= wanted.len() {
            break;
        }
        if !the_same_letter(letter, &wanted[taken]) {
            continue;
        }
        if first.is_none() {
            first = Some(index);
            // The nearer the front of the text the first letter stands, the
            // better the match.
            score -= index as i32;
        }
        if last.is_some_and(|previous| previous + 1 == index) {
            // Letters that stand together are a better match than letters
            // that stand apart.
            score += 10;
        }
        if starts_a_word(&letters, index) {
            // A letter that stands at the beginning of a word of the text is
            // a better match than one in the middle of it.
            score += 15;
        }
        last = Some(index);
        taken += 1;
    }
    if taken < wanted.len() {
        return None;
    }
    // The word is in the text.
    score += 100;
    // A word that stands at the front of the text is a better match than one
    // that is spread over it.
    if first == Some(0) {
        score += 100;
    }
    // The whole word is the text: nothing matches that better.
    if letters.len() == wanted.len() {
        score += 50;
    }
    Some(score)
}

/// The best score of a thing, over the texts that are looked at.
///
/// A command is found by its name, by its id and by the group it is in: the
/// best of the three is the score of the command.
pub fn the_best_score_of<'a>(texts: impl IntoIterator<Item = &'a str>, needle: &str) -> Option<i32> {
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

/// Whether the letter at `index` stands at the beginning of a word.
///
/// The beginning of a word is the start of the text, the place after a sign
/// that is not a letter, and the hump of a name that is written in camel
/// case: `FooBar` has two words in it.
fn starts_a_word(letters: &[char], index: usize) -> bool {
    if index == 0 {
        return true;
    }
    let before = letters[index - 1];
    let here = letters[index];
    if !before.is_alphanumeric() {
        return true;
    }
    before.is_lowercase() && here.is_uppercase()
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
    fn a_word_at_the_front_is_a_better_match_than_one_spread_out() {
        let front = the_score_of("FooBar", "fb").expect("it matches");
        let spread = the_score_of("Faraway Bee", "fb").expect("it matches");
        assert!(front > spread, "{front} is not better than {spread}");
    }

    #[test]
    fn the_letters_at_the_beginning_of_a_word_are_a_better_match() {
        let hump = the_score_of("FooBar", "fb").expect("it matches");
        let middle = the_score_of("Foobar", "fb").expect("it matches");
        assert!(hump > middle, "{hump} is not better than {middle}");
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
