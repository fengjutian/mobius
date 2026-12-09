//! The filter of the problems panel.
//!
//! A project can have thousands of diagnostics, and a person who wants the
//! ones about one file or one word should not have to read through all of
//! them. The filter narrows the list down while it is being typed, the way
//! the find box of the side bar does.
//!
//! The filter matches on the **message** of a diagnostic and on the **path**
//! of the file it is in. It does not match on the line number: a person who
//! remembers a line number remembers it exactly, and a filter that matched
//! "line 12" would hide everything else for no reason.
//!
//! The words are matched the way a person expects: the needle can be several
//! words, and they have to appear **in that order**, each one somewhere after
//! the one before it. So `unused var` finds a diagnostic that says
//! "unused variable" but not one that says "variable is unused".

use std::collections::BTreeMap;

/// The height of the filter row, in the same pixels as the rows of the panel.
pub const ROW_HEIGHT: f32 = 22.0;

/// What the filter is looking for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProblemFilter {
    /// The words that are being looked for.
    needle: String,
    /// Whether the filter is being typed into.
    ///
    /// The filter is only written to when it has the keyboard: a filter that
    /// takes the keys of a panel that does not have them would swallow the
    /// keys of the editor.
    focused: bool,
}

impl ProblemFilter {
    /// A filter that lets everything through.
    pub fn new() -> Self {
        Self::default()
    }

    /// What is being looked for.
    pub fn needle(&self) -> &str {
        &self.needle
    }

    /// Whether the filter has the keyboard.
    pub fn focused(&self) -> bool {
        self.focused
    }

    /// Whether the filter is looking for anything at all.
    pub fn is_empty(&self) -> bool {
        self.needle.is_empty()
    }

    /// Gives the filter the keyboard, or takes it away.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
    }

    /// Looks for something: the list narrows down to what matches.
    pub fn look_for(&mut self, character: char) {
        self.needle.push(character);
    }

    /// Takes the last character of what is being looked for away.
    pub fn forget_the_last(&mut self) {
        self.needle.pop();
    }

    /// Throws the filter away.
    pub fn clear(&mut self) {
        self.needle.clear();
    }

    /// Whether a diagnostic in this file is one the person is looking for.
    ///
    /// `path` is the path of the file the diagnostic is in, and `message` is
    /// what the diagnostic says.
    pub fn lets_through(&self, path: &str, message: &str) -> bool {
        let words: Vec<String> = self.needle
            .split_whitespace()
            .map(|word| word.to_lowercase())
            .collect();
        if words.is_empty() {
            return true;
        }
        let path = path.to_lowercase();
        let message = message.to_lowercase();
        // The words have to come in the order they were typed: each one
        // somewhere after the one before it.
        //
        // The path and the message are searched as **one** text, with the
        // path in front: a person who types "main unused" is looking for a
        // problem in main.rs that says "unused", and the words of the path
        // come before the words of the message because the path comes
        // before the message.
        let haystack = format!("{path} {message}");
        let mut at = 0;
        for word in &words {
            match haystack[at..].find(word.as_str()) {
                Some(place) => at += place + word.len(),
                None => return false,
            }
        }
        true
    }

    /// The diagnostics that the filter lets through, by file.
    ///
    /// The files come back sorted by name, and the diagnostics of a file keep
    /// their own order: the order the language server gave them is the order
    /// of the lines.
    pub fn filter<'a, T>(
        &self,
        diagnostics: impl IntoIterator<Item = (&'a String, &'a Vec<T>)>,
        text_of: impl Fn(&T) -> &str,
    ) -> BTreeMap<String, Vec<&'a T>> {
        let mut kept: BTreeMap<String, Vec<&'a T>> = BTreeMap::new();
        for (path, entries) in diagnostics {
            let ones: Vec<&'a T> = entries
                .iter()
                .filter(|entry| self.lets_through(path, text_of(entry)))
                .collect();
            if !ones.is_empty() {
                kept.insert(path.clone(), ones);
            }
        }
        kept
    }
}

/// What the filter row says.
///
/// The row is a find box: it shows the words that are being looked for, and
/// a caret at the end of them when it has the keyboard.
pub fn draw(
    scene: &mut mobius_render::FrameScene,
    row: mobius_render::Rect,
    filter: &ProblemFilter,
    theme: &crate::theme::Palette,
) {
    use mobius_render::{TextFamily, TextStyle};

    // The row is a box of its own: it says what it is before it says what
    // is in it.
    scene.push_quad(
        row,
        theme.window.input_background,
        row,
    );
    let label = if filter.is_empty() {
        "筛选问题…".to_owned()
    } else {
        filter.needle().to_owned()
    };
    let color = if filter.is_empty() {
        theme.window.text_quiet
    } else {
        theme.window.text_strong
    };
    scene.push_text(
        label,
        mobius_render::Rect::new(
            row.origin.x + 8.0,
            row.origin.y + 3.0,
            (row.size.width - 16.0).max(1.0),
            18.0,
        ),
        TextStyle {
            clip: row,
            color,
            font_size: 12.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
    // The caret says the row has the keyboard: a person who typed into the
    // filter wants to see that the words went in.
    if filter.focused() {
        let x = row.origin.x + 8.0
            + if filter.is_empty() {
                0.0
            } else {
                // The caret sits after the words. The width of a word is not
                // known here, so the caret is put at the end of the room the
                // words take, which is close enough to say where it is.
                (filter.needle().chars().count() as f32) * 7.0
            };
        scene.push_quad(
            mobius_render::Rect::new(x, row.origin.y + 4.0, 1.0, 15.0),
            theme.window.text_strong,
            row,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_filter_lets_everything_through() {
        let filter = ProblemFilter::new();
        assert!(filter.is_empty());
        assert!(filter.lets_through("src/main.rs", "unused variable"));
    }

    #[test]
    fn a_filter_matches_the_message_of_a_diagnostic() {
        let filter = ProblemFilter {
            needle: "unused".to_owned(),
            focused: false,
        };
        assert!(filter.lets_through("src/main.rs", "the variable is unused"));
        assert!(!filter.lets_through("src/main.rs", "cannot find value"));
    }

    #[test]
    fn a_filter_matches_the_path_of_the_file() {
        let filter = ProblemFilter {
            needle: "main".to_owned(),
            focused: false,
        };
        assert!(filter.lets_through("src/main.rs", "something"));
        assert!(!filter.lets_through("src/other.rs", "something"));
    }

    #[test]
    fn the_words_have_to_come_in_the_order_they_were_typed() {
        let filter = ProblemFilter {
            needle: "unused var".to_owned(),
            focused: false,
        };
        assert!(filter.lets_through("a.rs", "unused variable"));
        assert!(!filter.lets_through("a.rs", "variable is unused"));
    }

    #[test]
    fn a_filter_that_finds_nothing_keeps_nothing() {
        let filter = ProblemFilter {
            needle: "nowhere".to_owned(),
            focused: false,
        };
        let mut diagnostics = BTreeMap::new();
        diagnostics.insert(
            "a.rs".to_owned(),
            vec!["unused variable".to_owned(), "cannot find value".to_owned()],
        );
        let kept = filter.filter(&diagnostics, |entry| entry.as_str());
        assert!(kept.is_empty());
    }

    #[test]
    fn a_filter_keeps_the_files_that_still_have_something_in_them() {
        let filter = ProblemFilter {
            needle: "unused".to_owned(),
            focused: false,
        };
        let mut diagnostics = BTreeMap::new();
        diagnostics.insert(
            "a.rs".to_owned(),
            vec!["unused variable".to_owned(), "cannot find value".to_owned()],
        );
        diagnostics.insert("b.rs".to_owned(), vec!["unused import".to_owned()]);
        let kept = filter.filter(&diagnostics, |entry| entry.as_str());
        assert_eq!(kept.len(), 2);
        assert_eq!(kept["a.rs"].len(), 1);
        assert_eq!(kept["b.rs"].len(), 1);
    }

    #[test]
    fn typing_and_forgetting_change_what_is_looked_for() {
        let mut filter = ProblemFilter::new();
        filter.look_for('u');
        filter.look_for('n');
        assert_eq!(filter.needle(), "un");
        filter.forget_the_last();
        assert_eq!(filter.needle(), "u");
        filter.clear();
        assert!(filter.is_empty());
    }

    #[test]
    fn the_filter_row_shows_the_words_that_are_being_looked_for() {
        let mut scene = mobius_render::FrameScene::default();
        let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
        let theme = crate::theme::Palette {
            text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
            window,
        };
        let mut filter = ProblemFilter::new();
        filter.look_for('u');
        let row = mobius_render::Rect::new(0.0, 0.0, 200.0, ROW_HEIGHT);
        draw(&mut scene, row, &filter, &theme);
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.text.contains('u')),
            "the words are on the row"
        );
    }
}
