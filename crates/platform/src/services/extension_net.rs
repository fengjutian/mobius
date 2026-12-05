//! The network, for the extensions that ask for it.
//!
//! The request goes on a thread of its own: the window must not wait for the
//! network, and an extension that asks for a slow address must not freeze
//! the editor. The answer comes back through a channel, and the window
//! collects it the same way it collects what the language server says.

use std::sync::mpsc::{Receiver, Sender, channel};

/// What the network said, and which question it answers.
#[derive(Clone, Debug, PartialEq)]
pub struct Answered {
    /// The extension that asked.
    pub extension: String,
    /// The number of the question the answer belongs to.
    pub id: u64,
    /// What was said: the answer, or why there is none.
    pub answer: Result<serde_json::Value, String>,
}

/// The place the answers of the network come to.
pub struct Answers {
    sender: Sender<Answered>,
    receiver: Receiver<Answered>,
}

impl Default for Answers {
    fn default() -> Self {
        Answers::new()
    }
}

impl Answers {
    /// A place where nothing has come in yet.
    pub fn new() -> Answers {
        let (sender, receiver) = channel();
        Answers { sender, receiver }
    }

    /// The handle the thread of the request sends the answer through.
    pub fn sender(&self) -> &Sender<Answered> {
        &self.sender
    }

    /// Takes the answers that came in, without waiting.
    pub fn drain(&self) -> Vec<Answered> {
        self.receiver.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_that_came_in_is_taken_out() {
        let answers = Answers::new();
        answers
            .sender()
            .send(Answered {
                extension: "one".to_owned(),
                id: 7,
                answer: Ok(serde_json::json!({ "status": 200 })),
            })
            .expect("the answer is sent");
        let taken = answers.drain();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].extension, "one");
        assert_eq!(taken[0].id, 7);
        assert!(answers.drain().is_empty(), "it is taken only once");
    }
}
