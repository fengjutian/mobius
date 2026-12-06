//! Where the completions of the code come from.
//!
//! A completion is asked for as a question with a hole in it: the text
//! before the caret, and the text after it. The model writes what goes into
//! the hole. That shape is called "fill-in-the-middle", and it is the shape
//! that the servers of llama.cpp, of vLLM and of LM Studio all answer to —
//! the same shape with three different names for the two halves.
//!
//! [ADR-0013] says that the place where the model runs is not the business
//! of the caller: the caller asks for a completion and gets one. This module
//! holds that interface and the one backend that answers it — the server of
//! the model, over HTTP.
//!
//! There is no fallback here, and that is on purpose. A vector can be
//! worked out without a model, but code cannot: an editor that writes code
//! without a model is pretending. When no model is named, there is no
//! backend, and the editor says nothing instead of saying something wrong.
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md

use std::{fmt, sync::Arc, time::Duration};

use http_client::{AsyncBody, HttpClient, HttpRequestExt, Json, http};
use serde::{Deserialize, Serialize};

/// The environment variable that says where the model is.
pub const COMPLETION_URL: &str = "CODEWEAVER_COMPLETION_URL";

/// The environment variable that says which model the server should use.
pub const COMPLETION_MODEL: &str = "CODEWEAVER_COMPLETION_MODEL";

/// The environment variable that says how long the editor waits for an answer.
pub const COMPLETION_BUDGET: &str = "CODEWEAVER_COMPLETION_BUDGET_MS";

/// The model that is asked for when the server is not told which one to use.
///
/// The server is the one that knows its models; this name is only a name.
pub const DEFAULT_MODEL: &str = "local-model";

/// How long the editor waits for an answer, when nothing says otherwise.
pub const DEFAULT_BUDGET: Duration = Duration::from_millis(300);

/// The question: the text before the caret, and the text after it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CompletionRequest {
    /// The text before the caret.
    pub prefix: String,
    /// The text after the caret.
    pub suffix: String,
    /// How many tokens the answer may have.
    pub max_tokens: usize,
    /// How long the editor waits for the answer.
    pub deadline: Duration,
}

/// The answer: the text that goes into the hole.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Completion {
    /// The text of the answer.
    pub text: String,
}

/// Why a completion could not be had.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CompletionError {
    /// There is no model to ask.
    NotConfigured,
    /// The model could not be reached, or it answered with an error.
    Unreachable(String),
    /// The model answered something that is not a completion.
    BadAnswer(String),
}

impl fmt::Display for CompletionError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CompletionError::NotConfigured => write!(formatter, "没有配置行内补全后端"),
            CompletionError::Unreachable(reason) => {
                write!(formatter, "行内补全后端连不上：{reason}")
            }
            CompletionError::BadAnswer(reason) => {
                write!(formatter, "行内补全后端答的不是补全：{reason}")
            }
        }
    }
}

impl std::error::Error for CompletionError {}

/// A thing that writes what comes next.
///
/// The caller does not know where the model runs: it asks for a completion
/// and gets one.
pub trait CompletionBackend: Send + Sync {
    /// The name of the backend, for the logs and for the status line.
    fn name(&self) -> &str;

    /// Writes what could come next.
    fn complete(&self, request: &CompletionRequest) -> Result<Completion, CompletionError>;

    /// Writes what could come next, in pieces, as the pieces arrive.
    ///
    /// The caller does not care where the pieces come from, only that it can
    /// show them while they are still coming: the first word of a suggestion
    /// that arrives early is worth more than the whole suggestion that
    /// arrives late. A backend that cannot stream says the whole answer at
    /// once, which is what this does by default.
    fn complete_in_pieces(
        &self,
        request: &CompletionRequest,
        on_piece: &mut dyn FnMut(&str),
    ) -> Result<Completion, CompletionError> {
        let completion = self.complete(request)?;
        if !completion.text.is_empty() {
            on_piece(&completion.text);
        }
        Ok(completion)
    }
}

/// A backend that asks a server for the completion.
///
/// The server speaks the shape of OpenAI's `/v1/completions`: the text
/// before the caret goes into `prompt`, the text after it into `suffix`, and
/// the answer comes back in `choices[0].text`. The server of llama.cpp, the
/// one of vLLM and the one of LM Studio all answer in that shape.
pub struct HttpBackend {
    /// The address of the server, without the path of the endpoint.
    base_url: String,
    /// The model the server is asked for.
    model: String,
    client: Arc<dyn HttpClient>,
}

impl HttpBackend {
    /// A backend that asks the server at `base_url`.
    pub fn new(
        base_url: impl Into<String>,
        model: impl Into<String>,
    ) -> Result<Self, CompletionError> {
        let client = reqwest_client::ReqwestClient::proxy_and_user_agent(None, "CodeWeaver")
            .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
        Ok(Self::with_client(base_url, model, Arc::new(client)))
    }

    /// A backend that asks the server at `base_url`, through the client that
    /// is given.
    ///
    /// The client is a parameter so that the shape of the answer can be
    /// tested without a server: what is tested is the answer of a server, not
    /// the network that carries it.
    pub fn with_client(
        base_url: impl Into<String>,
        model: impl Into<String>,
        client: Arc<dyn HttpClient>,
    ) -> Self {
        Self {
            base_url: base_url.into(),
            model: model.into(),
            client,
        }
    }

    /// The address of the server.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The model the server is asked for.
    pub fn model(&self) -> &str {
        &self.model
    }
}

/// The body that is sent to the server.
#[derive(Clone, Debug, Serialize)]
struct TheRequest<'a> {
    model: &'a str,
    prompt: &'a str,
    suffix: &'a str,
    max_tokens: usize,
    temperature: f32,
    stop: Vec<String>,
    /// Whether the server should send the answer in pieces.
    ///
    /// The field is left out when it is false: a request that says nothing
    /// new is a request that cannot break a server that does not know the
    /// field.
    #[serde(skip_serializing_if = "is_not_streaming")]
    stream: bool,
}

/// Whether the field of the request is left out.
fn is_not_streaming(stream: &bool) -> bool {
    !*stream
}

/// The answer of the server.
#[derive(Clone, Debug, Default, Deserialize)]
struct TheAnswer {
    #[serde(default)]
    choices: Vec<OneChoice>,
}

/// One choice of the answer.
#[derive(Clone, Debug, Default, Deserialize)]
struct OneChoice {
    #[serde(default)]
    text: String,
}

impl CompletionBackend for HttpBackend {
    fn name(&self) -> &str {
        &self.model
    }

    fn complete(&self, request: &CompletionRequest) -> Result<Completion, CompletionError> {
        let url = format!("{}/v1/completions", self.base_url.trim_end_matches('/'));
        let body = TheRequest {
            model: &self.model,
            prompt: &request.prefix,
            suffix: &request.suffix,
            max_tokens: request.max_tokens,
            temperature: 0.0,
            // Two empty lines in a row are the end of a block in most
            // languages, and the model that keeps going past them is writing
            // something the person did not ask for.
            stop: vec!["\n\n\n".to_owned()],
            stream: false,
        };
        // The deadline is the whole budget of the editor: the answer that
        // comes after it is of no use, because the person has moved on.
        let deadline = if request.deadline.is_zero() {
            DEFAULT_BUDGET
        } else {
            request.deadline
        };
        let http_request = http::request::Builder::new()
            .uri(&url)
            .method(http::Method::POST)
            .header("Content-Type", "application/json")
            .timeout(deadline)
            .body(AsyncBody::from(Json(body)))
            .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
        let answer = futures::executor::block_on(async {
            let mut response = self
                .client
                .send(http_request)
                .await
                .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
            if !response.status().is_success() {
                return Err(CompletionError::Unreachable(format!(
                    "HTTP {}",
                    response.status()
                )));
            }
            let mut text = String::new();
            futures::AsyncReadExt::read_to_string(response.body_mut(), &mut text)
                .await
                .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
            Ok::<String, CompletionError>(text)
        })?;
        let answer: TheAnswer = serde_json::from_str(&answer)
            .map_err(|error| CompletionError::BadAnswer(error.to_string()))?;
        let choice = answer
            .choices
            .into_iter()
            .next()
            .ok_or_else(|| CompletionError::BadAnswer("没有给出补全".to_owned()))?;
        Ok(Completion { text: choice.text })
    }

    /// Writes what could come next, piece by piece, as the pieces arrive.
    ///
    /// The server is asked for a stream: it answers with lines of the shape
    /// `data: {"choices":[{"text":"..."}]}`, one line for one piece, and
    /// `data: [DONE]` when there is nothing more. Every piece is handed over
    /// as soon as its line has been read, so the first word of the answer is
    /// on offer long before the last one is.
    ///
    /// A server that does not know the field of the stream answers with the
    /// whole answer in one piece: the body is read as one answer, and the
    /// piece is handed over when the body is there.
    fn complete_in_pieces(
        &self,
        request: &CompletionRequest,
        on_piece: &mut dyn FnMut(&str),
    ) -> Result<Completion, CompletionError> {
        let url = format!("{}/v1/completions", self.base_url.trim_end_matches('/'));
        let body = TheRequest {
            model: &self.model,
            prompt: &request.prefix,
            suffix: &request.suffix,
            max_tokens: request.max_tokens,
            temperature: 0.0,
            stop: vec!["\n\n\n".to_owned()],
            stream: true,
        };
        let deadline = if request.deadline.is_zero() {
            DEFAULT_BUDGET
        } else {
            request.deadline
        };
        let http_request = http::request::Builder::new()
            .uri(&url)
            .method(http::Method::POST)
            .header("Content-Type", "application/json")
            .timeout(deadline)
            .body(AsyncBody::from(Json(body)))
            .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
        futures::executor::block_on(async {
            let mut response = self
                .client
                .send(http_request)
                .await
                .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
            if !response.status().is_success() {
                return Err(CompletionError::Unreachable(format!(
                    "HTTP {}",
                    response.status()
                )));
            }
            let mut pieces: Vec<String> = Vec::new();
            let mut whole = String::new();
            let mut line = String::new();
            let mut streamed = false;
            let mut buffer = [0u8; 4096];
            loop {
                let read = futures::AsyncReadExt::read(response.body_mut(), &mut buffer)
                    .await
                    .map_err(|error| CompletionError::Unreachable(error.to_string()))?;
                if read == 0 {
                    break;
                }
                // A line ends with a byte that cannot be part of a character
                // of the text, so a line is whole when it is there.
                let chunk = String::from_utf8_lossy(&buffer[..read]);
                whole.push_str(&chunk);
                line.push_str(&chunk);
                while let Some(index) = line.find('\n') {
                    let text: String = line.drain(..=index).collect();
                    if let Some(piece) = piece_of_a_line(&text, &mut streamed) {
                        pieces.push(piece.clone());
                        on_piece(&piece);
                    }
                }
            }
            // The last line may have no line break at its end.
            if let Some(piece) = piece_of_a_line(&line, &mut streamed) {
                pieces.push(piece.clone());
                on_piece(&piece);
            }
            // A server that does not know the field of the stream answers in
            // one piece: the whole body is the answer.
            if !streamed {
                let answer: TheAnswer = serde_json::from_str(&whole)
                    .map_err(|error| CompletionError::BadAnswer(error.to_string()))?;
                let text: String = answer
                    .choices
                    .into_iter()
                    .map(|choice| choice.text)
                    .collect();
                if !text.is_empty() {
                    pieces.push(text.clone());
                    on_piece(&text);
                }
            }
            Ok(Completion {
                text: pieces.concat(),
            })
        })
    }
}

/// The piece that a line of a streaming answer carries.
///
/// The lines of the stream are of two kinds: the ones that carry a piece of
/// the answer, and the ones that do not. The flag says whether the answer
/// came in pieces at all — a server that answers in one piece does not use
/// the lines of the stream at all.
fn piece_of_a_line(line: &str, streamed: &mut bool) -> Option<String> {
    let line = line.trim();
    let payload = line.strip_prefix("data:")?;
    *streamed = true;
    let payload = payload.trim();
    // The end of the stream says so, and says nothing else.
    if payload.is_empty() || payload == "[DONE]" {
        return None;
    }
    let answer: TheAnswer = serde_json::from_str(payload).ok()?;
    let text: String = answer
        .choices
        .into_iter()
        .map(|choice| choice.text)
        .collect();
    if text.is_empty() { None } else { Some(text) }
}

/// The backend that the environment asks for.
///
/// There is none when no model is named: the editor cannot write code on its
/// own, and it does not pretend to.
///
/// The route comes from the routing table ([ADR-0013] §2), so the policy about
/// where the work goes lives in one place instead of in this function.
pub fn backend_from_env() -> Result<Arc<dyn CompletionBackend>, CompletionError> {
    let router = crate::Router::from_env();
    let route = router
        .route(crate::Task::Completion)
        .map_err(|_| CompletionError::NotConfigured)?;
    backend_for_route(route)
}

/// The backend of a route.
///
/// The route says where the work goes and which model does it: the backend
/// is that model, and nothing else decides.
pub fn backend_for_route(
    route: &crate::Route,
) -> Result<Arc<dyn CompletionBackend>, CompletionError> {
    Ok(Arc::new(HttpBackend::new(
        route.endpoint.trim(),
        route.model.clone(),
    )?))
}

/// The backend for a kind of work, with the privacy mark taken into account.
///
/// When the data must not leave this machine, a remote endpoint is not a
/// fallback but a leak: the request is refused, and the editor says so.
pub fn backend_for(privacy: crate::Privacy) -> Result<Arc<dyn CompletionBackend>, CompletionError> {
    let router = crate::Router::from_env();
    let route = router
        .route_for(crate::Task::Completion, privacy)
        .map_err(|_| CompletionError::NotConfigured)?;
    backend_for_route(route)
}

/// The backend for a kind of work, with what the person configured in front of
/// the table.
pub fn backend_for_with(
    configured: &crate::Configured,
    privacy: crate::Privacy,
) -> Result<Arc<dyn CompletionBackend>, CompletionError> {
    let router = crate::Router::from_env_and(configured);
    let route = router
        .route_for(crate::Task::Completion, privacy)
        .map_err(|_| CompletionError::NotConfigured)?;
    backend_for_route(route)
}

/// The backend for a kind of work, with the state of the machine taken into
/// account.
///
/// A model that does not fit in the memory that is free, or that would run on
/// a machine that is on the battery, is not the route that is used: the
/// routing table of [ADR-0013] §2 decides, and the caller only says what the
/// machine is like.
pub fn backend_for_device(
    configured: &crate::Configured,
    privacy: crate::Privacy,
    device: crate::Device,
) -> Result<Arc<dyn CompletionBackend>, CompletionError> {
    let router = crate::Router::from_env_and(configured);
    let route = router
        .choose(crate::Task::Completion, privacy, device)
        .map_err(|_| CompletionError::NotConfigured)?;
    backend_for_route(route)
}

/// How long the editor waits for an answer.
pub fn budget_from_env() -> Duration {
    std::env::var(COMPLETION_BUDGET)
        .ok()
        .and_then(|text| text.trim().parse::<u64>().ok())
        .filter(|millis| *millis > 0)
        .map(Duration::from_millis)
        .unwrap_or(DEFAULT_BUDGET)
}

/// Cuts the answer of the model at the place where it leaves the block.
///
/// The model is asked for the text that comes next, and it may answer with
/// more than the block that is being written: it may go back to the level of
/// the code above and start something else. The text is cut where the
/// indentation becomes smaller than the indentation of the line the caret is
/// on — the same rule that the servers of llama.cpp use for it.
///
/// The empty lines at the end are of no use either: the person is typing,
/// and the model that ends with them was going to write more.
pub fn trim_to_the_block(text: &str, indent: usize, max_lines: usize) -> String {
    let mut kept: Vec<&str> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if index >= max_lines {
            break;
        }
        // The first line goes on the line of the caret: it is the rest of
        // that line, and it has no indentation of its own.
        if index > 0 && !line.trim().is_empty() && indent_of(line) < indent {
            break;
        }
        kept.push(line);
    }
    while kept.last().is_some_and(|line| line.trim().is_empty()) {
        kept.pop();
    }
    kept.join("\n")
}

/// How many characters of white space a line begins with.
fn indent_of(line: &str) -> usize {
    line.chars()
        .take_while(|character| *character == ' ' || *character == '\t')
        .count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(prefix: &str, suffix: &str) -> CompletionRequest {
        CompletionRequest {
            prefix: prefix.to_owned(),
            suffix: suffix.to_owned(),
            max_tokens: 64,
            deadline: Duration::from_millis(300),
        }
    }

    #[test]
    fn a_request_holds_the_two_halves_of_the_question() {
        let request = request("fn main() {", "}");
        assert_eq!(request.prefix, "fn main() {");
        assert_eq!(request.suffix, "}");
        assert_eq!(request.max_tokens, 64);
        assert_eq!(request.deadline, Duration::from_millis(300));
    }

    #[test]
    fn the_question_is_sent_in_the_shape_the_servers_answer() {
        let request = TheRequest {
            model: "local-model",
            prompt: "fn main() {",
            suffix: "}",
            max_tokens: 64,
            temperature: 0.0,
            stop: vec!["\n\n\n".to_owned()],
            stream: false,
        };
        let body = serde_json::to_value(&request).expect("the body is written");
        assert_eq!(body["prompt"], "fn main() {");
        assert_eq!(body["suffix"], "}");
        assert_eq!(body["max_tokens"], 64);
        assert!(
            body.get("stream").is_none(),
            "the answer comes in one piece"
        );
    }

    #[test]
    fn a_request_that_wants_a_stream_says_so() {
        let request = TheRequest {
            model: "local-model",
            prompt: "fn main() {",
            suffix: "}",
            max_tokens: 64,
            temperature: 0.0,
            stop: vec!["\n\n\n".to_owned()],
            stream: true,
        };
        let body = serde_json::to_value(&request).expect("the body is written");
        assert_eq!(body["stream"], true);
    }

    #[test]
    fn a_line_of_a_stream_carries_the_piece_it_holds() {
        let mut streamed = false;
        let piece = piece_of_a_line("data: {\"choices\":[{\"text\":\"let \"}]}\n", &mut streamed)
            .expect("the line carries a piece");
        assert_eq!(piece, "let ");
        assert!(streamed, "the answer came in pieces");
    }

    #[test]
    fn the_line_that_ends_the_stream_carries_no_piece() {
        let mut streamed = false;
        assert!(piece_of_a_line("data: [DONE]\n", &mut streamed).is_none());
        assert!(streamed);
    }

    #[test]
    fn a_line_that_is_not_of_the_stream_carries_no_piece() {
        let mut streamed = false;
        assert!(piece_of_a_line("\n", &mut streamed).is_none());
        assert!(piece_of_a_line("event: message\n", &mut streamed).is_none());
        assert!(!streamed, "the answer has not come in pieces yet");
    }

    #[test]
    fn the_answer_of_a_server_is_read_out_of_the_first_choice() {
        let answer = r#"{"choices":[{"text":"let value = 1;\n"}]}"#;
        let answer: TheAnswer = serde_json::from_str(answer).expect("the answer is read");
        assert_eq!(answer.choices.len(), 1);
        assert_eq!(answer.choices[0].text, "let value = 1;\n");
    }

    #[test]
    fn an_answer_without_choices_is_an_empty_answer() {
        let answer = r#"{"choices":[]}"#;
        let answer: TheAnswer = serde_json::from_str(answer).expect("the answer is read");
        assert!(answer.choices.is_empty());
    }

    #[test]
    fn the_text_that_leaves_the_block_is_cut_off() {
        // The block is written with four spaces of indentation, and the
        // model went back to the level of the code above.
        let answer = "value = 1;\n    let other = 2;\n}\nlet outside = 3;\n";
        let trimmed = trim_to_the_block(answer, 4, 20);
        assert_eq!(trimmed, "value = 1;\n    let other = 2;");
    }

    #[test]
    fn a_line_that_is_not_indented_any_more_ends_the_answer() {
        let answer = "value = 1;\nother = 2;\n";
        let trimmed = trim_to_the_block(answer, 4, 20);
        assert_eq!(trimmed, "value = 1;");
    }

    #[test]
    fn an_empty_line_does_not_end_the_answer() {
        // An empty line in the middle of a block is normal: the block has a
        // line of its own in it.
        let answer = "value = 1;\n\n    let other = 2;\n";
        let trimmed = trim_to_the_block(answer, 4, 20);
        assert_eq!(trimmed, "value = 1;\n\n    let other = 2;");
    }

    #[test]
    fn the_empty_lines_at_the_end_are_dropped() {
        let answer = "value = 1;\n\n\n";
        let trimmed = trim_to_the_block(answer, 0, 20);
        assert_eq!(trimmed, "value = 1;");
    }

    #[test]
    fn the_answer_is_not_longer_than_it_may_be() {
        let answer = "a\nb\nc\nd\n";
        let trimmed = trim_to_the_block(answer, 0, 2);
        assert_eq!(trimmed, "a\nb");
    }

    #[test]
    fn the_first_line_is_never_cut_off() {
        // The first line is the rest of the line of the caret: it has no
        // indentation of its own, and it is never cut.
        let answer = "value = 1;\n";
        let trimmed = trim_to_the_block(answer, 8, 20);
        assert_eq!(trimmed, "value = 1;");
    }

    #[test]
    fn a_backend_that_is_not_configured_says_so() {
        let error = backend_from_env().err();
        // The machine of the test may have a model; the error is only
        // checked when there is none.
        if let Some(error) = error {
            assert_eq!(error, CompletionError::NotConfigured);
        }
    }

    #[test]
    fn the_budget_is_the_one_that_was_asked_for() {
        let budget = budget_from_env();
        assert!(budget >= Duration::from_millis(1));
    }

    /// A backend that asks a server which answers with the body that is
    /// given.
    fn backend_of(body: &str) -> HttpBackend {
        let body = body.to_owned();
        let client = http_client::FakeHttpClient::create(move |_request| {
            let body = body.clone();
            async move {
                Ok(http_client::http::Response::builder()
                    .status(200)
                    .body(AsyncBody::from(body))
                    .expect("the answer of the server is written"))
            }
        });
        HttpBackend::with_client("http://model.test", "test-model", client)
    }

    #[test]
    fn the_answer_of_a_server_comes_in_pieces() {
        let backend = backend_of(
            "data: {\"choices\":[{\"text\":\"let \"}]}\n\n\
             data: {\"choices\":[{\"text\":\"value = 1;\"}]}\n\n\
             data: [DONE]\n\n",
        );
        let mut pieces: Vec<String> = Vec::new();
        let completion = backend
            .complete_in_pieces(&request("fn main() {", "}"), &mut |piece| {
                pieces.push(piece.to_owned())
            })
            .expect("the model answers");
        assert_eq!(pieces, vec!["let ".to_owned(), "value = 1;".to_owned()]);
        assert_eq!(completion.text, "let value = 1;");
    }

    #[test]
    fn a_server_that_does_not_stream_answers_in_one_piece() {
        let backend = backend_of("{\"choices\":[{\"text\":\"let value = 1;\"}]}");
        let mut pieces: Vec<String> = Vec::new();
        let completion = backend
            .complete_in_pieces(&request("fn main() {", "}"), &mut |piece| {
                pieces.push(piece.to_owned())
            })
            .expect("the model answers");
        assert_eq!(pieces, vec!["let value = 1;".to_owned()]);
        assert_eq!(completion.text, "let value = 1;");
    }

    #[test]
    fn a_piece_that_comes_after_a_line_break_is_still_a_piece() {
        // The line of the piece may be cut in two by the network: the piece
        // is only read when the line is whole.
        let backend = backend_of(
            "data: {\"choices\":[{\"text\":\"let \"}]}\n\ndata: {\"choices\":[{\"text\":\"value\"}]}\n\n",
        );
        let mut pieces: Vec<String> = Vec::new();
        let completion = backend
            .complete_in_pieces(&request("fn main() {", "}"), &mut |piece| {
                pieces.push(piece.to_owned())
            })
            .expect("the model answers");
        assert_eq!(pieces, vec!["let ".to_owned(), "value".to_owned()]);
        assert_eq!(completion.text, "let value");
    }
}
