//! The signature help of the language server.
//!
//! When the caret is inside a call, the server can say what the call looks
//! like: the name of the function, the parameters it takes and which of them
//! the caret is on. The editor shows that as a tip next to the caret, the way
//! the hover of a name is shown.

use codeweaver_lsp::{Client, protocol::Position};
use codeweaver_text::Buffer;

/// One parameter of a signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Parameter {
    /// The text of the parameter, as the server writes it.
    pub label: String,
    /// What the server says about it.
    pub documentation: Option<String>,
}

/// One signature of a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signature {
    /// The text of the signature, as the server writes it.
    pub label: String,
    /// The parameters of the signature.
    pub parameters: Vec<Parameter>,
    /// What the server says about the signature itself.
    pub documentation: Option<String>,
}

/// The signature that is in force.
///
/// The server sends every signature of the call and says which one is the one
/// being used. When it does not say, the first one is the one: that is the
/// one the person is calling.
pub fn choose(signatures: &[Signature], active: Option<usize>) -> Option<&Signature> {
    match active {
        Some(index) => signatures.get(index).or_else(|| signatures.first()),
        None => signatures.first(),
    }
}

/// The parameter the caret is on.
///
/// The server counts the parameters from zero. A server that says nothing
/// about the parameter means the editor does not know which one it is.
pub fn parameter_of(signature: &Signature, active: Option<usize>) -> Option<&Parameter> {
    let index = active?;
    signature.parameters.get(index)
}

/// The text of the tip.
///
/// The signature is the first line. The parameter the caret is on is the
/// second, and what the server says about it is the third.
pub fn tip(signature: &Signature, parameter: Option<&Parameter>) -> String {
    let mut lines = vec![signature.label.clone()];
    match parameter {
        Some(parameter) => {
            lines.push(parameter.label.clone());
            if let Some(documentation) = &parameter.documentation {
                lines.push(documentation.clone());
            }
        }
        None => {
            if let Some(documentation) = &signature.documentation {
                lines.push(documentation.clone());
            }
        }
    }
    lines.join("\n")
}

/// Which file, and which place in that file, a request was made about.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
    uri: String,
    position: Position,
    version: u64,
}

/// The tip of the call the caret is in.
pub(crate) struct SignatureHelp {
    /// The place the tip is about.
    place: Option<Place>,
    /// Whether a request is on its way.
    pending: bool,
    /// The text of the tip.
    text: Option<String>,
}

impl SignatureHelp {
    pub(crate) fn new() -> Self {
        Self { place: None, pending: false, text: None }
    }

    /// The text of the tip, if there is one.
    pub(crate) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }

    /// Throws the tip away.
    pub(crate) fn clear(&mut self) {
        self.text = None;
        self.place = None;
        self.pending = false;
    }

    /// Asks the server what the call at the caret looks like.
    pub(crate) fn ask(
        &mut self,
        server: Option<&Client>,
        uri: Option<&str>,
        buffer: &Buffer,
        caret: usize,
    ) {
        let Some(server) = server.filter(|server| {
            server.is_running() && server.is_ready() && server.supports_signature_help()
        }) else {
            return;
        };
        let Some(uri) = uri else { return };
        let position = codeweaver_lsp::positions::position_at(buffer, caret);
        match server.request_signature_help(uri, position) {
            Ok(_) => {
                self.place = Some(Place { uri: uri.to_owned(), position, version: buffer.version() });
                self.pending = true;
            }
            Err(error) => {
                tracing::warn!("could not ask the server about the signature: {error}");
                self.place = None;
                self.pending = false;
                self.text = None;
            }
        }
    }

    /// Picks up the answer of the server, and keeps the tip while the caret
    /// stays where it is.
    ///
    /// Returns whether the tip on screen changed.
    pub(crate) fn poll(
        &mut self,
        server: Option<&Client>,
        uri: Option<&str>,
        buffer: &Buffer,
        caret: usize,
    ) -> bool {
        let mut changed = false;
        if let Some(server) = server {
            for answer in server.drain_signature_helps() {
                let Some(place) = self.place.clone() else { continue };
                // The answer is about another file, or about another place in
                // this one: the person kept typing.
                if Some(place.uri.as_str()) != uri || place.version != buffer.version() {
                    continue;
                }
                match answer {
                    Ok(help) => {
                        let signatures: Vec<Signature> = help
                            .signatures
                            .iter()
                            .map(|signature| Signature {
                                label: signature.label.clone(),
                                parameters: signature
                                    .parameters
                                    .iter()
                                    .map(|parameter| Parameter {
                                        label: parameter.label.clone(),
                                        documentation: parameter.documentation.clone(),
                                    })
                                    .collect(),
                                documentation: signature.documentation.clone(),
                            })
                            .collect();
                        let text = choose(
                            &signatures,
                            help.active_signature.map(|index| index as usize),
                        )
                        .map(|signature| {
                            let parameter =
                                parameter_of(signature, help.active_parameter.map(|index| index as usize));
                            tip(signature, parameter)
                        });
                        self.pending = false;
                        if self.text != text {
                            self.text = text;
                            changed = true;
                        }
                    }
                    Err(error) => {
                        tracing::warn!("could not read the signature help: {error}");
                        self.pending = false;
                    }
                }
            }
        }

        // The tip is about the place the caret is at: when the caret moves
        // somewhere else, the tip is not about that place anymore.
        let moved = self.place.as_ref().is_some_and(|place| {
            place.position != codeweaver_lsp::positions::position_at(buffer, caret)
        });
        if moved {
            self.text = None;
            self.place = None;
            self.pending = false;
            changed = true;
        }
        changed
    }

    /// Whether a request is on its way.
    pub(crate) fn pending(&self) -> bool {
        self.pending
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signature() -> Signature {
        Signature {
            label: "fn add(a: i32, b: i32) -> i32".to_owned(),
            parameters: vec![
                Parameter { label: "a: i32".to_owned(), documentation: None },
                Parameter { label: "b: i32".to_owned(), documentation: Some("the second one".to_owned()) },
            ],
            documentation: Some("adds two numbers".to_owned()),
        }
    }

    #[test]
    fn the_signature_the_server_points_at_is_the_one_that_is_shown() {
        let signatures = vec![signature(), Signature { label: "other".to_owned(), ..signature() }];
        assert_eq!(choose(&signatures, Some(1)).map(|one| one.label.as_str()), Some("other"));
        assert_eq!(choose(&signatures, None).map(|one| one.label.as_str()), Some(signatures[0].label.as_str()));
        // A server that points at a signature that is not there falls back to
        // the first one.
        assert_eq!(choose(&signatures, Some(9)).map(|one| one.label.as_str()), Some(signatures[0].label.as_str()));
    }

    #[test]
    fn the_parameter_the_caret_is_on_is_the_one_that_is_shown() {
        let signature = signature();
        assert_eq!(
            parameter_of(&signature, Some(1)).map(|one| one.label.as_str()),
            Some("b: i32")
        );
        assert!(parameter_of(&signature, None).is_none());
        assert!(parameter_of(&signature, Some(9)).is_none());
    }

    #[test]
    fn the_tip_says_the_signature_and_the_parameter() {
        let signature = signature();
        let text = tip(&signature, parameter_of(&signature, Some(1)));
        assert_eq!(text, "fn add(a: i32, b: i32) -> i32\nb: i32\nthe second one");
    }

    #[test]
    fn a_tip_without_a_parameter_says_what_the_server_says_about_the_signature() {
        let signature = signature();
        let text = tip(&signature, None);
        assert_eq!(text, "fn add(a: i32, b: i32) -> i32\nadds two numbers");
    }
}
