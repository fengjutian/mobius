//! Finding the bracket that goes with another one.
//!
//! The editor draws a block of colour on the bracket that belongs with the one
//! next to the caret. Which bracket belongs with which is not a question about
//! counting characters: the syntax tree knows the answer. A pair of brackets
//! is two children of the same parent, and the tree of a string or of a
//! comment holds no such pair.
//!
//! So the rule is short: find the bracket next to the caret, look at its
//! parent, and look for the other half among the brothers of that bracket.
//! Nothing is counted, nothing is guessed, and a bracket inside a string is
//! simply a bracket with no brother to be found.

use std::ops::Range;

use tree_sitter::{Node, Tree};

use crate::Syntax;

/// The bracket that goes with this one.
fn other_half(byte: u8) -> Option<u8> {
    match byte {
        b'(' => Some(b')'),
        b')' => Some(b'('),
        b'[' => Some(b']'),
        b']' => Some(b'['),
        b'{' => Some(b'}'),
        b'}' => Some(b'{'),
        _ => None,
    }
}

/// Whether the bracket opens something.
fn opens(byte: u8) -> bool {
    matches!(byte, b'(' | b'[' | b'{')
}

/// The kind of a bracket.
///
/// The kind is what says the color of the bracket: the round brackets are one
/// color, the square ones another, and the curly ones a third, so that the
/// eye can tell at once which pair belongs to which.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BracketKind {
    /// `(` and `)`.
    Round,
    /// `[` and `]`.
    Square,
    /// `{` and `}`.
    Curly,
}

/// The kind of the bracket of this byte.
fn kind_of(byte: u8) -> Option<BracketKind> {
    match byte {
        b'(' | b')' => Some(BracketKind::Round),
        b'[' | b']' => Some(BracketKind::Square),
        b'{' | b'}' => Some(BracketKind::Curly),
        _ => None,
    }
}

/// The bracket next to the caret, and the one that goes with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BracketMatch {
    /// The bracket next to the caret, in bytes.
    pub near: Range<usize>,
    /// The bracket that goes with it, when there is one.
    ///
    /// There is none when the bracket is alone: it opens something that is
    /// never closed, or it closes something that was never opened. An alone
    /// bracket is a mistake in the text, and the editor says so.
    pub mate: Option<Range<usize>>,
    /// What kind of bracket it is.
    pub kind: BracketKind,
}

/// The bracket the node is, when it is one.
///
/// A bracket is a single character with no children of its own. The check on
/// the name matters: the text of a string is a node of its own in most
/// grammars, and the bracket inside it is *not* a bracket of the program.
fn bracket_of(text: &str, node: Node) -> Option<u8> {
    if node.child_count() != 0 || node.is_named() {
        return None;
    }
    let start = node.start_byte();
    if node.end_byte() != start + 1 {
        return None;
    }
    let byte = *text.as_bytes().get(start)?;
    other_half(byte)?;
    Some(byte)
}

/// The bracket at the byte, when the byte is a bracket of the program.
fn bracket_at<'a>(tree: &'a Tree, text: &str, offset: usize) -> Option<Node<'a>> {
    if offset >= text.len() {
        return None;
    }
    let node = tree
        .root_node()
        .descendant_for_byte_range(offset, offset + 1)?;
    bracket_of(text, node).map(|_| node)
}

/// The bracket that goes with this one, among its brothers.
///
/// The brothers are the children of the parent. A pair of brackets is two of
/// them, so the other half is found by walking them. The walk keeps count of
/// the brackets of the same kind it passes, because a parent may hold more
/// than one pair.
fn mate_of<'a>(text: &str, node: Node<'a>) -> Option<Node<'a>> {
    let byte = bracket_of(text, node)?;
    let flipped = other_half(byte)?;
    let parent = node.parent()?;
    let mut cursor = parent.walk();
    let brothers: Vec<Node> = parent.children(&mut cursor).collect();
    let index = brothers
        .iter()
        .position(|brother| brother.id() == node.id())?;

    if opens(byte) {
        let mut depth = 0u32;
        for brother in brothers.iter().skip(index + 1) {
            let Some(other) = bracket_of(text, *brother) else {
                continue;
            };
            if other == byte {
                depth += 1;
            } else if other == flipped {
                if depth == 0 {
                    return Some(*brother);
                }
                depth -= 1;
            }
        }
    } else {
        let mut depth = 0u32;
        for brother in brothers.iter().take(index).rev() {
            let Some(other) = bracket_of(text, *brother) else {
                continue;
            };
            if other == byte {
                depth += 1;
            } else if other == flipped {
                if depth == 0 {
                    return Some(*brother);
                }
                depth -= 1;
            }
        }
    }
    None
}

/// The bracket that goes with the one next to the caret.
///
/// The caret stands between two characters, so the bracket in front of it and
/// the bracket behind it are both candidates. The one in front is looked at
/// first: the caret that follows a bracket is the one people write.
pub fn matching_bracket(tree: &Tree, text: &str, caret: usize) -> Option<Range<usize>> {
    bracket_at_the_caret(tree, text, caret)?.mate
}

/// The bracket next to the caret, and the one that goes with it.
///
/// The answer says whether the bracket has a mate at all: a bracket that has
/// none is alone in the text, and the editor says so instead of saying
/// nothing.
///
/// The bracket in front of the caret is looked at first, and the one behind
/// it after it — the caret that follows a bracket is the one people write.
/// A bracket that has no mate does not end the search: the other side of the
/// caret may still hold one that does.
pub fn bracket_at_the_caret(tree: &Tree, text: &str, caret: usize) -> Option<BracketMatch> {
    let mut offsets = Vec::new();
    if caret > 0 {
        offsets.push(caret - 1);
    }
    offsets.push(caret);
    let mut alone: Option<BracketMatch> = None;
    for offset in offsets {
        let Some(node) = bracket_at(tree, text, offset) else {
            continue;
        };
        let Some(byte) = bracket_of(text, node) else {
            continue;
        };
        let Some(kind) = kind_of(byte) else {
            continue;
        };
        let near = node.start_byte()..node.end_byte();
        let mate = mate_of(text, node).map(|mate| mate.start_byte()..mate.end_byte());
        if mate.is_some() {
            return Some(BracketMatch { near, mate, kind });
        }
        // The bracket is alone. The other side of the caret may still hold a
        // pair, so the search goes on; this one is kept for the answer.
        if alone.is_none() {
            alone = Some(BracketMatch {
                near,
                mate: None,
                kind,
            });
        }
    }
    alone
}

impl Syntax {
    /// The bracket that goes with the one next to the caret.
    ///
    /// The document has to be parsed first: a pair of brackets is a fact about
    /// the syntax tree, not about the characters. A document without a grammar
    /// has no answer, and none is made up.
    pub fn matching_bracket(&self, text: &str, caret: usize) -> Option<Range<usize>> {
        let tree = self.tree.as_ref()?;
        matching_bracket(tree, text, caret)
    }

    /// The bracket next to the caret, and the one that goes with it.
    ///
    /// The answer says whether the bracket has a mate at all.
    pub fn bracket_at_the_caret(&self, text: &str, caret: usize) -> Option<BracketMatch> {
        let tree = self.tree.as_ref()?;
        bracket_at_the_caret(tree, text, caret)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LanguageId;

    /// The handle of the language of that name.
    fn lang(name: &str) -> LanguageId {
        crate::registry::language_of(name).unwrap_or_else(|| panic!("{name} is a language"))
    }

    /// The bracket that goes with the one next to the caret of the text.
    fn matching_of(language: LanguageId, text: &str, caret: usize) -> Option<Range<usize>> {
        let mut syntax = Syntax::new();
        syntax.set_language(Some(language));
        syntax.parse_text(text, 1, text.lines().count().max(1));
        syntax.matching_bracket(text, caret)
    }

    /// The text of the bracket that was found.
    fn found(language: LanguageId, text: &str, caret: usize) -> Option<String> {
        matching_of(language, text, caret).map(|range| text[range].to_owned())
    }

    #[test]
    fn the_bracket_of_a_call_is_found() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let caret = text.find("foo(").unwrap() + 4;
        assert_eq!(found(lang("rust"), text, caret), Some(")".to_owned()));
    }

    #[test]
    fn the_bracket_behind_the_caret_is_found() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let caret = text.find("foo(1)").unwrap() + 5;
        assert_eq!(found(lang("rust"), text, caret), Some("(".to_owned()));
    }

    #[test]
    fn the_bracket_in_front_of_the_caret_is_found() {
        let text = "fn main() {\n    let value = compute(first_argument, second_argument);\n}\n";
        let caret = text.find("second_argument)").unwrap() + "second_argument)".len();
        assert_eq!(found(lang("rust"), text, caret), Some("(".to_owned()));
    }

    #[test]
    fn the_braces_of_a_block_are_paired() {
        let text = "fn main() {\n    let x = 1;\n}\n";
        let caret = text.find('{').unwrap() + 1;
        assert_eq!(found(lang("rust"), text, caret), Some("}".to_owned()));
    }

    #[test]
    fn the_brackets_of_an_array_are_paired() {
        let text = "fn main() {\n    let a = [1, 2];\n}\n";
        let caret = text.find('[').unwrap() + 1;
        assert_eq!(found(lang("rust"), text, caret), Some("]".to_owned()));
    }

    #[test]
    fn nested_brackets_are_paired_with_their_own() {
        let text = "fn main() {\n    foo((1));\n}\n";
        let outer = text.find("foo(").unwrap() + 4;
        let inner = outer + 1;
        assert_eq!(found(lang("rust"), text, outer), Some(")".to_owned()));
        assert_eq!(found(lang("rust"), text, inner), Some(")".to_owned()));
    }

    #[test]
    fn the_brackets_of_different_kinds_are_not_mixed() {
        let text = "fn main() {\n    let a = [1, (2)];\n}\n";
        let caret = text.find('[').unwrap() + 1;
        assert_eq!(found(lang("rust"), text, caret), Some("]".to_owned()));
        let inner = text.find("(2)").unwrap() + 1;
        assert_eq!(found(lang("rust"), text, inner), Some(")".to_owned()));
    }

    #[test]
    fn a_bracket_in_a_string_is_not_paired() {
        let text = "fn main() {\n    let s = \"(\";\n}\n";
        let caret = text.find("\"(").unwrap() + 2;
        assert_eq!(found(lang("rust"), text, caret), None);
    }

    #[test]
    fn a_bracket_in_a_comment_is_not_paired() {
        let text = "fn main() {\n    // (\n}\n";
        let caret = text.find("// (").unwrap() + 3;
        assert_eq!(found(lang("rust"), text, caret), None);
    }

    #[test]
    fn a_bracket_without_a_pair_finds_nothing() {
        let text = "fn main() {\n";
        let caret = text.find('{').unwrap() + 1;
        assert_eq!(found(lang("rust"), text, caret), None);
    }

    #[test]
    fn a_character_that_is_not_a_bracket_finds_nothing() {
        let text = "fn main() {\n    let x = 1;\n}\n";
        let caret = text.find("let").unwrap() + 1;
        assert_eq!(found(lang("rust"), text, caret), None);
    }

    #[test]
    fn the_caret_between_two_brackets_finds_the_other_half() {
        let text = "fn main() {\n    let a = (1);\n}\n";
        let caret = text.find('(').unwrap() + 1;
        assert_eq!(found(lang("rust"), text, caret), Some(")".to_owned()));
    }

    #[test]
    fn the_brackets_of_python_are_found() {
        let text = "def f(a):\n    return [a]\n";
        let caret = text.find('(').unwrap() + 1;
        assert_eq!(found(lang("python"), text, caret), Some(")".to_owned()));
        let bracket = text.find('[').unwrap() + 1;
        assert_eq!(found(lang("python"), text, bracket), Some("]".to_owned()));
    }

    #[test]
    fn the_brackets_of_javascript_are_found() {
        let text = "function f(a) {\n  return [a];\n}\n";
        let caret = text.find('(').unwrap() + 1;
        assert_eq!(
            found(lang("javascript"), text, caret),
            Some(")".to_owned())
        );
        let brace = text.find('{').unwrap() + 1;
        assert_eq!(
            found(lang("javascript"), text, brace),
            Some("}".to_owned())
        );
    }

    #[test]
    fn the_brackets_of_go_are_found() {
        let text = "package main\n\nfunc f(a int) int {\n\treturn a\n}\n";
        let caret = text.find('(').unwrap() + 1;
        assert_eq!(found(lang("go"), text, caret), Some(")".to_owned()));
    }

    #[test]
    fn the_brackets_of_c_are_found() {
        let text = "int main(void) {\n  return 0;\n}\n";
        let caret = text.find('(').unwrap() + 1;
        assert_eq!(found(lang("c"), text, caret), Some(")".to_owned()));
    }

    #[test]
    fn the_brackets_of_json_are_found() {
        let text = "{\n  \"a\": [1, 2]\n}\n";
        let brace = text.find('{').unwrap() + 1;
        assert_eq!(found(lang("json"), text, brace), Some("}".to_owned()));
        let bracket = text.find('[').unwrap() + 1;
        assert_eq!(found(lang("json"), text, bracket), Some("]".to_owned()));
    }

    #[test]
    fn a_document_without_a_grammar_has_no_bracket() {
        let text = "fn main() {}\n";
        let mut syntax = Syntax::new();
        syntax.parse_text(text, 1, 1);
        assert_eq!(syntax.matching_bracket(text, 10), None);
    }

    #[test]
    fn the_bracket_found_is_the_whole_bracket() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let caret = text.find("foo(").unwrap() + 4;
        let range = matching_of(lang("rust"), text, caret).expect("a bracket is found");
        assert_eq!(range.len(), 1);
        assert_eq!(&text[range], ")");
    }

    /// The bracket next to the caret, and the one that goes with it.
    fn bracket_of(language: LanguageId, text: &str, caret: usize) -> Option<BracketMatch> {
        let mut syntax = Syntax::new();
        syntax.set_language(Some(language));
        syntax.parse_text(text, 1, text.lines().count().max(1));
        syntax.bracket_at_the_caret(text, caret)
    }

    #[test]
    fn a_pair_says_where_both_of_the_brackets_are() {
        let text = "fn main() {\n    foo(1);\n}\n";
        let opening = text.find("foo(").unwrap() + 3;
        let caret = opening + 1;
        let found = bracket_of(lang("rust"), text, caret).expect("a bracket is found");
        assert_eq!(found.near, opening..opening + 1);
        let mate = found.mate.expect("the bracket has a mate");
        assert_eq!(&text[mate], ")");
    }

    #[test]
    fn a_bracket_without_a_pair_is_alone() {
        let text = "fn main() {\n";
        let caret = text.find('{').unwrap() + 1;
        let found = bracket_of(lang("rust"), text, caret).expect("a bracket is found");
        assert_eq!(found.mate, None, "the bracket has no mate");
        assert_eq!(&text[found.near], "{");
    }

    #[test]
    fn a_bracket_says_what_kind_it_is() {
        let text = "fn main() {\n    let a = [1];\n}\n";
        let brace = text.find('{').unwrap() + 1;
        let found = bracket_of(lang("rust"), text, brace).expect("a bracket is found");
        assert_eq!(found.kind, BracketKind::Curly);
        let square = text.find('[').unwrap() + 1;
        let found = bracket_of(lang("rust"), text, square).expect("a bracket is found");
        assert_eq!(found.kind, BracketKind::Square);
        let text = "fn main() {\n    foo(1);\n}\n";
        let round = text.find("foo(").unwrap() + 4;
        let found = bracket_of(lang("rust"), text, round).expect("a bracket is found");
        assert_eq!(found.kind, BracketKind::Round);
    }

    #[test]
    fn a_bracket_in_a_string_is_not_a_bracket_at_all() {
        let text = "fn main() {\n    let s = \"(\";\n}\n";
        let caret = text.find("\"(").unwrap() + 2;
        assert_eq!(bracket_of(lang("rust"), text, caret), None);
    }

    #[test]
    fn the_other_side_of_the_caret_is_looked_at_when_the_first_bracket_is_alone() {
        // The bracket in front of the caret is alone, but the one behind it
        // has a mate: the pair is the answer.
        let text = "fn main() {\n    let a = (1);\n}\n";
        let caret = text.find('(').unwrap() + 1;
        let found = bracket_of(lang("rust"), text, caret).expect("a bracket is found");
        assert!(found.mate.is_some(), "the pair is the answer");
    }
}
