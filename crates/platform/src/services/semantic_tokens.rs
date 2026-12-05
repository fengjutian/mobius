//! The semantic tokens of the language server.
//!
//! The grammar of a language says that a word is a name. The language server
//! says more: it knows whether the name is a function, a parameter or a
//! field, even when the two look the same on the screen. The server sends
//! that as a flat list of numbers, and this is where the numbers become the
//! text of the document with a kind for each part of it.
//!
//! The colors themselves belong to the theme: a token is turned into one of
//! the kinds the editor already has, and the theme says what each kind looks
//! like. A kind the editor does not know is left alone, and the text keeps
//! the color the grammar gave it.

use std::ops::Range;

use codeweaver_lsp::{Client, positions, protocol::Position};
use codeweaver_syntax::HighlightKind;
use codeweaver_text::Buffer;

use crate::editor_view::EditorView;

/// One piece of the text, with the kind the server gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticToken {
    /// The byte range of the piece in the document.
    pub range: Range<usize>,
    /// What the server said the piece is.
    pub kind: HighlightKind,
}

/// The kind of a token the server named, in the editor's own words.
///
/// The server names the kinds the way the protocol names them. The editor has
/// its own kinds, and the names that mean the same thing are put together.
/// A name the editor does not know is not a reason to drop the token: it is
/// a reason to leave the text the way the grammar colored it.
pub fn kind_of(token_type: &str) -> Option<HighlightKind> {
    Some(match token_type {
        "namespace" | "module" => HighlightKind::Module,
        "type" | "class" | "enum" | "interface" | "struct" | "typeParameter" => HighlightKind::Type,
        "parameter" | "variable" | "self" | "symbol" => HighlightKind::Variable,
        "property" => HighlightKind::Property,
        "enumMember" => HighlightKind::Constant,
        "function" | "method" | "event" => HighlightKind::Function,
        "macro" | "decorator" => HighlightKind::Attribute,
        "keyword" | "modifier" => HighlightKind::Keyword,
        "comment" => HighlightKind::Comment,
        "string" | "regexp" => HighlightKind::String,
        "number" => HighlightKind::Number,
        "operator" => HighlightKind::Operator,
        "label" => HighlightKind::Label,
        _ => return None,
    })
}

/// The tokens of the server, in the bytes of the document.
///
/// The server sends the tokens as one flat list of numbers, five for each
/// token: how many lines down the token is, how far to the right of the
/// token before it it starts, how long it is, which kind it is and which
/// modifiers it has. The places are in UTF-16 code units, like every other
/// place of the protocol, so they are turned into bytes here.
pub fn decode(buffer: &Buffer, token_types: &[String], data: &[u32]) -> Vec<SemanticToken> {
    let mut tokens = Vec::new();
    let mut line = 0u32;
    let mut character = 0u32;
    for group in data.chunks_exact(5) {
        let (delta_line, delta_start, length, token_type) = (group[0], group[1], group[2], group[3]);
        line += delta_line;
        // The place of a token is relative to the token before it: to the
        // start of the line when the token is on another line, and to the end
        // of the token before it when it is on the same line.
        if delta_line > 0 {
            character = delta_start;
        } else {
            character = character.saturating_add(delta_start);
        }
        let Some(kind) = token_types
            .get(token_type as usize)
            .and_then(|name| kind_of(name))
        else {
            continue;
        };
        if line as usize >= buffer.line_count() {
            break;
        }
        let start = positions::offset_at(buffer, Position::new(line, character));
        let end = positions::offset_at(buffer, Position::new(line, character.saturating_add(length)));
        let (Some(start), Some(end)) = (start, end) else {
            continue;
        };
        if end <= start {
            continue;
        }
        tokens.push(SemanticToken { range: start..end, kind });
    }
    tokens.sort_by_key(|token| token.range.start);
    tokens
}

/// Which file, and which text of that file, a request was made about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    uri: String,
    version: u64,
}

/// The semantic tokens of the file that is open.
///
/// The server is asked again when the text changes, because the tokens are
/// about the text that was there when the question was asked.
pub(crate) struct SemanticTokens {
    /// The request that is on its way, or that has been answered.
    asked: Option<Request>,
}

impl SemanticTokens {
    pub(crate) fn new() -> Self {
        Self { asked: None }
    }

    /// Asks the server for the tokens of the file that is open, and puts the
    /// answer in the view.
    ///
    /// Returns whether the file on screen changed.
    pub(crate) fn poll(
        &mut self,
        server: Option<&Client>,
        uri: Option<&str>,
        buffer: &Buffer,
        view: &mut EditorView,
    ) -> bool {
        let mut changed = false;
        if let Some(server) = server {
            for answer in server.drain_semantic_tokens() {
                let Some(asked) = self.asked.clone() else { continue };
                // The answer is about a file that is not the one on screen.
                if Some(asked.uri.as_str()) != uri {
                    continue;
                }
                match answer {
                    Ok(tokens) => {
                        let decoded = match server.semantic_tokens_legend() {
                            Some(legend) => decode(buffer, &legend.token_types, &tokens.data),
                            None => Vec::new(),
                        };
                        if view.set_semantic_tokens(buffer.version(), decoded) {
                            changed = true;
                        }
                    }
                    Err(error) => {
                        tracing::warn!("could not read the semantic tokens: {error}");
                    }
                }
            }
        }

        let supported = server.filter(|server| {
            server.is_running() && server.is_ready() && server.supports_semantic_tokens()
        });
        let (Some(server), Some(uri)) = (supported, uri) else {
            self.asked = None;
            return view.set_semantic_tokens(buffer.version(), Vec::new()) || changed;
        };
        let current = Request { uri: uri.to_owned(), version: buffer.version() };
        if self.asked.as_ref() != Some(&current) {
            match server.request_semantic_tokens(uri) {
                Ok(_) => self.asked = Some(current),
                Err(error) => {
                    tracing::warn!("could not ask the server for the semantic tokens: {error}");
                    self.asked = None;
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn legend() -> Vec<String> {
        ["namespace", "type", "function", "variable", "parameter"]
            .iter()
            .map(|name| (*name).to_owned())
            .collect()
    }

    #[test]
    fn the_kinds_of_the_protocol_become_the_kinds_of_the_editor() {
        assert_eq!(kind_of("function"), Some(HighlightKind::Function));
        assert_eq!(kind_of("typeParameter"), Some(HighlightKind::Type));
        assert_eq!(kind_of("enumMember"), Some(HighlightKind::Constant));
        assert_eq!(kind_of("namespace"), Some(HighlightKind::Module));
        // A name the editor does not know leaves the text alone.
        assert_eq!(kind_of("somethingNew"), None);
    }

    #[test]
    fn the_numbers_of_the_server_become_the_bytes_of_the_document() {
        let buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
        // One token: the name `main` on the first line, four characters long,
        // of the kind `function` (the third of the legend).
        let tokens = decode(&buffer, &legend(), &[0, 3, 4, 2, 0]);
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].range, 3..7);
        assert_eq!(tokens[0].kind, HighlightKind::Function);
    }

    #[test]
    fn a_token_on_another_line_is_measured_from_the_start_of_that_line() {
        let buffer = Buffer::new("fn main() {\n    let x = 1;\n}\n");
        // The second token is on the second line, four characters to the
        // right: that is the `l` of `let`, which is twelve bytes into the
        // document.
        let tokens = decode(&buffer, &legend(), &[0, 3, 4, 2, 0, 1, 4, 1, 3, 0]);
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[1].range, 16..17);
        assert_eq!(tokens[1].kind, HighlightKind::Variable);
    }

    #[test]
    fn a_token_of_a_kind_the_editor_does_not_know_is_left_out() {
        let buffer = Buffer::new("let x = 1;\n");
        // The kind is the tenth of the legend, and the legend does not have
        // a tenth kind.
        let tokens = decode(&buffer, &legend(), &[0, 4, 1, 9, 0]);
        assert!(tokens.is_empty());
    }

    #[test]
    fn a_token_outside_the_document_is_left_out() {
        let buffer = Buffer::new("let x = 1;\n");
        // The line is past the end of the document.
        let tokens = decode(&buffer, &legend(), &[9, 0, 3, 2, 0]);
        assert!(tokens.is_empty());
    }
}
