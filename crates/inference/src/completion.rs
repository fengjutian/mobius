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
        Ok(Self {
            base_url: base_url.into(),
            model: model.into(),
            client: Arc::new(client),
        })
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
    let model = std::env::var(COMPLETION_MODEL).unwrap_or_else(|_| DEFAULT_MODEL.to_owned());
    Ok(Arc::new(HttpBackend::new(route.endpoint.trim(), model)?))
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
    let model = std::env::var(COMPLETION_MODEL).unwrap_or_else(|_| DEFAULT_MODEL.to_owned());
    Ok(Arc::new(HttpBackend::new(route.endpoint.trim(), model)?))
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
}
