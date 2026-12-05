//! The code lenses of the language server.
//!
//! A code lens is a line of text that belongs to a line of the code: the
//! number of references of a function, the number of tests that cover it, a
//! command that can be run from there. The server sends them, and the editor
//! draws them next to the line they belong to.

use codeweaver_lsp::Client;
use codeweaver_text::Buffer;

use crate::editor_view::EditorView;

/// A lens: a line of text that belongs to a line of the code.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodeLens {
    /// The line of the document the lens belongs to.
    pub line: usize,
    /// The text of the lens.
    pub text: String,
}

/// Keeps the lenses that say something.
///
/// A lens without a command says nothing, and a lens whose title is empty
/// says nothing either: the server sends them along with the others, and
/// they are not drawn.
pub fn keep(lenses: Vec<(usize, String)>) -> Vec<CodeLens> {
    lenses
        .into_iter()
        .filter_map(|(line, text)| {
            let text = text.trim().to_owned();
            if text.is_empty() {
                None
            } else {
                Some(CodeLens { line, text })
            }
        })
        .collect()
}

/// Which file, and which text of that file, a request was made about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Request {
    uri: String,
    version: u64,
}

/// The code lenses of the file that is open.
pub(crate) struct CodeLenses {
    /// The request that is on its way, or that has been answered.
    asked: Option<Request>,
}

impl CodeLenses {
    pub(crate) fn new() -> Self {
        Self { asked: None }
    }

    /// Asks the server for the lenses of the file that is open, and puts the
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
            for answer in server.drain_code_lenses() {
                let Some(asked) = self.asked.clone() else { continue };
                // The answer is about a file that is not the one on screen.
                if Some(asked.uri.as_str()) != uri {
                    continue;
                }
                match answer {
                    Ok(lenses) => {
                        let lenses = keep(
                            lenses
                                .iter()
                                .filter_map(|lens| {
                                    let command = lens.command.as_ref()?;
                                    Some((lens.range.start.line as usize, command.title.clone()))
                                })
                                .collect(),
                        );
                        if view.set_code_lenses(buffer.version(), lenses) {
                            changed = true;
                        }
                    }
                    Err(error) => {
                        tracing::warn!("could not read the code lenses: {error}");
                    }
                }
            }
        }

        let supported = server.filter(|server| {
            server.is_running() && server.is_ready() && server.supports_code_lens()
        });
        let (Some(server), Some(uri)) = (supported, uri) else {
            self.asked = None;
            return view.set_code_lenses(buffer.version(), Vec::new()) || changed;
        };
        let current = Request { uri: uri.to_owned(), version: buffer.version() };
        if self.asked.as_ref() != Some(&current) {
            match server.request_code_lens(uri) {
                Ok(_) => self.asked = Some(current),
                Err(error) => {
                    tracing::warn!("could not ask the server for the code lenses: {error}");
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

    #[test]
    fn a_lens_without_a_title_is_not_drawn() {
        let lenses = keep(vec![
            (3, "3 references".to_owned()),
            (7, "   ".to_owned()),
            (9, "run the test".to_owned()),
        ]);
        assert_eq!(lenses.len(), 2);
        assert_eq!(lenses[0].line, 3);
        assert_eq!(lenses[0].text, "3 references");
        assert_eq!(lenses[1].line, 9);
    }

    #[test]
    fn the_text_of_a_lens_is_trimmed() {
        let lenses = keep(vec![(0, "  12 references  ".to_owned())]);
        assert_eq!(lenses[0].text, "12 references");
    }
}
