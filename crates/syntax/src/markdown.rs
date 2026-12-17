use std::{collections::VecDeque, ops::Range};

use tree_sitter::Node;

use crate::{Highlight, LanguageId, Syntax};

const MAX_CACHED_FENCES: usize = 32;

#[derive(Default)]
pub(super) struct FenceCache {
    entries: VecDeque<Fence>,
    #[cfg(test)]
    parses: usize,
}

struct Fence {
    language: LanguageId,
    text: String,
    syntax: Syntax,
}

impl FenceCache {
    fn syntax_for(&mut self, language: LanguageId, text: &str) -> &mut Syntax {
        let existing = self
            .entries
            .iter()
            .position(|fence| fence.language == language && fence.text == text);
        let fence = if let Some(index) = existing {
            self.entries
                .remove(index)
                .expect("the matching fence exists")
        } else {
            let mut syntax = Syntax::new();
            syntax.set_language(Some(language.clone()));
            syntax.parse_text(text, 0, text.lines().count());
            #[cfg(test)]
            {
                self.parses += 1;
            }
            Fence {
                language,
                text: text.to_owned(),
                syntax,
            }
        };
        if self.entries.len() == MAX_CACHED_FENCES {
            self.entries.pop_back();
        }
        self.entries.push_front(fence);
        &mut self
            .entries
            .front_mut()
            .expect("the fence was just cached")
            .syntax
    }
}

pub(super) fn highlight_fences(
    node: Node<'_>,
    text: &str,
    visible: &Range<usize>,
    output: &mut Vec<Highlight>,
    cache: &mut FenceCache,
) {
    if node.end_byte() <= visible.start || node.start_byte() >= visible.end {
        return;
    }
    if node.kind() != "fenced_code_block" {
        let mut cursor = node.walk();
        for child in node.named_children(&mut cursor) {
            highlight_fences(child, text, visible, output, cache);
        }
        return;
    }

    let mut cursor = node.walk();
    let mut children = node.named_children(&mut cursor);
    let Some(info) = children.find(|child| child.kind() == "info_string") else {
        return;
    };
    let Some(label) = text[info.byte_range()].split_whitespace().next() else {
        return;
    };
    let label = label.to_ascii_lowercase();
    // The name of the language of the fence is the name the person wrote:
    // `rust`, `c++`, `sh`, `toml`. The registry knows the language, and the
    // names it goes by.
    let language = crate::registry::language_of(&label);
    let Some(language) = language.filter(|language| language.name() != "markdown") else {
        return;
    };
    let Some(content) = children.find(|child| child.kind() == "code_fence_content") else {
        return;
    };
    let range = content.byte_range();
    let start = visible.start.max(range.start);
    let end = visible.end.min(range.end);
    if start >= end {
        return;
    }
    let code = &text[range.clone()];
    let syntax = cache.syntax_for(language, code);
    output.extend(
        syntax
            .highlights_of_text(code, start - range.start..end - range.start)
            .iter()
            .map(|highlight| Highlight {
                range: highlight.range.start + range.start..highlight.range.end + range.start,
                kind: highlight.kind,
            }),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HighlightKind;

    /// The handle of the language of that name.
    fn lang(name: &str) -> LanguageId {
        crate::registry::language_of(name).unwrap_or_else(|| panic!("{name} is a language"))
    }

    #[test]
    fn scrolling_and_edits_reuse_unchanged_fences() {
        let original = "```rust\nfn first() {}\n```\n\n```python\ndef second(): pass\n```\n";
        let mut syntax = Syntax::new();
        syntax.set_language(Some(lang("markdown")));
        syntax.parse_text(original, 0, original.lines().count());
        syntax.highlights_of_text(original, 0..original.len());
        syntax.highlights_of_text(original, 8..15);
        assert_eq!(syntax.markdown_cache.parses, 2);

        let edited = original.replace("first", "renamed");
        syntax.parse_text(&edited, 1, edited.lines().count());
        let highlights = syntax.highlights_of_text(&edited, 0..edited.len());
        let python = edited.find("def second").unwrap();
        assert!(
            highlights
                .iter()
                .any(|item| item.range == (python..python + 3))
        );
        assert_eq!(syntax.markdown_cache.parses, 3);
    }

    #[test]
    fn highlights_known_fences_at_document_byte_offsets() {
        let text = "标题\n\n```rust\nfn main() {}\n```\n\n~~~unknown\nfn ignored() {}\n~~~\n";
        let mut syntax = Syntax::new();
        syntax.set_language(Some(lang("markdown")));
        assert!(syntax.parse_text(text, 0, text.lines().count()));
        let highlights = syntax.highlights_of_text(text, 0..text.len());
        let start = text.find("fn main").unwrap();
        assert!(highlights.iter().any(|highlight| {
            highlight.range == (start..start + 2) && highlight.kind == HighlightKind::Keyword
        }));
        let unknown = text.find("fn ignored").unwrap();
        assert!(
            highlights
                .iter()
                .all(|highlight| highlight.range.end <= unknown)
        );
    }

    #[test]
    fn a_fence_of_a_language_that_came_later_is_highlighted() {
        // The name of the fence is the name the person wrote: `toml`, `sh`
        // and `css` are the languages that came with this migration, and
        // `c++` is the name C++ goes by.
        for (label, code, word) in [
            ("toml", "title = \"a\"\n", "title"),
            ("sh", "echo \"hi\"\n", "echo"),
            ("css", "body { color: red; }\n", "body"),
            ("c++", "int main() { return 0; }\n", "int"),
        ] {
            let text = format!("```{label}\n{code}```\n");
            let mut syntax = Syntax::new();
            syntax.set_language(Some(lang("markdown")));
            assert!(syntax.parse_text(&text, 0, text.lines().count()));
            let highlights = syntax.highlights_of_text(&text, 0..text.len());
            assert!(
                highlights
                    .iter()
                    .any(|highlight| text[highlight.range.clone()].contains(word)),
                "the fence of {label} is not highlighted: {highlights:?}"
            );
        }
    }
}
