//! Where the vectors come from.
//!
//! [ADR-0013] says that the inference backend is an interface, and that the
//! place where the model runs is not the business of the caller: the caller
//! asks for a vector and gets one. This crate holds that interface for the
//! one thing that is needed first — the embedding — and the two backends that
//! answer it:
//!
//! - **the local server**: an HTTP endpoint that speaks the shape of OpenAI's
//!   `/v1/embeddings`. Ollama, LM Studio and the server of llama.cpp all
//!   answer in that shape, and that is where a real embedding model runs;
//! - **the lexical vector**: a vector that is worked out here, with no model
//!   at all. It finds text that is written differently but reads the same —
//!   `save`, `saved` and `saving` — and it is what the editor falls back to
//!   when there is no server. It is **not** a language model, and the editor
//!   says so when it is the one that answered.
//!
//! The interface is deliberately small: a batch of texts goes in and a batch
//! of vectors comes out. Everything that is not about the model — the index,
//! the budget, the search — lives elsewhere, so that a new model is a new
//! backend and not a new editor.
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md

pub mod completion;
pub mod router;

pub use router::{
    Configured, Device, Placement, Privacy, Route, RouteError, Router, Scale, Task,
};

use std::{fmt, sync::Arc};

use http_client::{AsyncBody, HttpClient, Json};
use serde::{Deserialize, Serialize};

/// The environment variable that says where the embedding server is.
pub const EMBEDDING_URL: &str = "CODEWEAVER_EMBEDDING_URL";

/// The environment variable that says which model the server should use.
pub const EMBEDDING_MODEL: &str = "CODEWEAVER_EMBEDDING_MODEL";

/// The model that is asked for when the server is not told which one to use.
pub const DEFAULT_MODEL: &str = "nomic-embed-text";

/// The environment variable that says how the agent endpoint is started.
///
/// The agent endpoint is a program of its own; it answers the questions about
/// the place ([ADR-0013] §2), and it is the one way out of the editor that
/// this crate knows of.
pub const AGENT_COMMAND: &str = "CODEWEAVER_ACP_COMMAND";

/// The name the agent endpoint goes by in the routing table.
pub const AGENT_MODEL: &str = "agent";

/// The name the vector that is worked out in the process goes by.
pub const LEXICAL_MODEL: &str = "lexical";

/// How many numbers the lexical vector has.
///
/// It is a small number on purpose: the lexical vector is a fallback, and a
/// fallback that costs more memory than the thing it stands in for is not a
/// fallback.
pub const LEXICAL_DIMENSIONS: usize = 256;

/// A batch of texts to be turned into vectors.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EmbedRequest {
    /// The texts, in the order they are to be answered in.
    pub texts: Vec<String>,
}

impl EmbedRequest {
    /// A request of one text.
    pub fn one(text: impl Into<String>) -> Self {
        Self {
            texts: vec![text.into()],
        }
    }
}

/// The vectors of a batch.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EmbeddingBatch {
    /// One vector for each text, in the same order.
    pub vectors: Vec<Vec<f32>>,
}

impl EmbeddingBatch {
    /// How many vectors the batch holds.
    pub fn len(&self) -> usize {
        self.vectors.len()
    }

    /// Whether the batch holds nothing.
    pub fn is_empty(&self) -> bool {
        self.vectors.is_empty()
    }
}

/// Why a batch could not be turned into vectors.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EmbedError {
    /// There is no backend to ask.
    NotConfigured,
    /// The backend could not be reached, or answered with an error.
    Unreachable(String),
    /// The backend answered something that is not a batch of vectors.
    BadAnswer(String),
}

impl fmt::Display for EmbedError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EmbedError::NotConfigured => write!(formatter, "没有配置 embedding 后端"),
            EmbedError::Unreachable(reason) => write!(formatter, "embedding 后端连不上：{reason}"),
            EmbedError::BadAnswer(reason) => {
                write!(formatter, "embedding 后端答的不是向量：{reason}")
            }
        }
    }
}

impl std::error::Error for EmbedError {}

/// A thing that turns texts into vectors.
///
/// The caller does not know where the model runs: it asks for a vector and
/// gets one, and the routing of the request to a place is the business of
/// the backend.
pub trait EmbeddingBackend: Send + Sync {
    /// The name of the backend, for the status line and for the logs.
    fn name(&self) -> &str;

    /// How many numbers a vector has.
    fn dimensions(&self) -> usize;

    /// Turns a batch of texts into a batch of vectors.
    fn embed(&self, request: &EmbedRequest) -> Result<EmbeddingBatch, EmbedError>;

    /// Turns one text into one vector.
    fn embed_one(&self, text: &str) -> Result<Vec<f32>, EmbedError> {
        let batch = self.embed(&EmbedRequest::one(text))?;
        batch
            .vectors
            .into_iter()
            .next()
            .ok_or_else(|| EmbedError::BadAnswer("后端没有给出向量".to_owned()))
    }
}

/// A backend that asks an HTTP server for the vectors.
///
/// The server speaks the shape of OpenAI: the texts go into the body of a
/// `POST /v1/embeddings` and the vectors come back in the order of the
/// texts.
pub struct HttpBackend {
    /// The address of the server, without the path of the endpoint.
    base_url: String,
    /// The model the server should use.
    model: String,
    /// The name the editor shows: the model, and where it is.
    ///
    /// Where it is matters as much as which model it is: the same model on
    /// this machine and the same model across the city are not the same thing
    /// to the person whose code is going there.
    label: String,
    client: Arc<dyn HttpClient>,
}

impl HttpBackend {
    /// A backend that asks the server at `base_url`.
    pub fn new(base_url: impl Into<String>, model: impl Into<String>) -> Result<Self, EmbedError> {
        let client = reqwest_client::ReqwestClient::proxy_and_user_agent(None, "CodeWeaver")
            .map_err(|error| EmbedError::Unreachable(error.to_string()))?;
        let base_url = base_url.into();
        let model = model.into();
        let placement = match router::placement_of(&base_url) {
            Placement::Local => "本机",
            Placement::Remote => "远程",
        };
        Ok(Self {
            label: format!("{model}（{placement}）"),
            base_url,
            model,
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
struct TheRequest {
    model: String,
    input: Vec<String>,
}

/// The answer of the server.
#[derive(Clone, Debug, Deserialize)]
struct TheAnswer {
    data: Vec<OneVector>,
}

/// One vector of the answer.
#[derive(Clone, Debug, Deserialize)]
struct OneVector {
    embedding: Vec<f32>,
    #[serde(default)]
    index: usize,
}

impl EmbeddingBackend for HttpBackend {
    fn name(&self) -> &str {
        &self.label
    }

    fn dimensions(&self) -> usize {
        // The size of the vectors is not known before the first answer. The
        // index says what it is once there is one.
        0
    }

    fn embed(&self, request: &EmbedRequest) -> Result<EmbeddingBatch, EmbedError> {
        if request.texts.is_empty() {
            return Ok(EmbeddingBatch::default());
        }
        let url = format!("{}/v1/embeddings", self.base_url.trim_end_matches('/'));
        let body = AsyncBody::from(Json(TheRequest {
            model: self.model.clone(),
            input: request.texts.clone(),
        }));
        let answer = futures::executor::block_on(async {
            let mut response = self
                .client
                .post_json(&url, body)
                .await
                .map_err(|error| EmbedError::Unreachable(error.to_string()))?;
            if !response.status().is_success() {
                return Err(EmbedError::Unreachable(format!(
                    "HTTP {}",
                    response.status()
                )));
            }
            let mut text = String::new();
            futures::AsyncReadExt::read_to_string(response.body_mut(), &mut text)
                .await
                .map_err(|error| EmbedError::Unreachable(error.to_string()))?;
            Ok::<String, EmbedError>(text)
        })?;
        let answer: TheAnswer = serde_json::from_str(&answer)
            .map_err(|error| EmbedError::BadAnswer(error.to_string()))?;
        if answer.data.len() != request.texts.len() {
            return Err(EmbedError::BadAnswer(format!(
                "要了 {} 个向量，拿到 {} 个",
                request.texts.len(),
                answer.data.len()
            )));
        }
        // The server is free to answer the vectors in any order: the index
        // says which text each one belongs to.
        let mut vectors: Vec<Option<Vec<f32>>> = vec![None; answer.data.len()];
        for one in answer.data {
            if one.index >= vectors.len() {
                return Err(EmbedError::BadAnswer("向量多了".to_owned()));
            }
            vectors[one.index] = Some(one.embedding);
        }
        let mut batch = EmbeddingBatch::default();
        for vector in vectors {
            match vector {
                Some(vector) => batch.vectors.push(vector),
                None => return Err(EmbedError::BadAnswer("向量少了".to_owned())),
            }
        }
        Ok(batch)
    }
}

/// A vector that is worked out here, with no model at all.
///
/// The words of the text are put into buckets by a hash of the word, and the
/// buckets are counted. Two texts that are written differently but read the
/// same end up near each other, because the stem of a word is what is
/// counted: `save`, `saved` and `saving` share one.
///
/// It is a bag of words and not a language model. It cannot tell that
/// "the file is closed" and "the file is saved" are about the same thing; it
/// can only tell that they share words. The editor says which of the two
/// backends answered, so that nobody is left thinking a model was involved.
pub struct LexicalBackend {
    dimensions: usize,
}

impl LexicalBackend {
    /// A backend whose vectors have `dimensions` numbers.
    pub fn new(dimensions: usize) -> Self {
        Self {
            dimensions: dimensions.max(1),
        }
    }

    /// The vector of a text.
    pub fn vector_of(&self, text: &str) -> Vec<f32> {
        let mut vector = vec![0.0f32; self.dimensions];
        let mut wide_run: Vec<char> = Vec::new();
        for word in words_of(text) {
            let stem = stem_of(&word);
            // The stem is worth more than the word: it is what the forms of
            // a word have in common.
            add(&mut vector, self.dimensions, stem.as_bytes(), 1.0);
            add(&mut vector, self.dimensions, word.as_bytes(), 0.5);
            if wide_run.len() > 1 {
                let pair: String = wide_run[wide_run.len() - 2..].iter().collect();
                add(&mut vector, self.dimensions, pair.as_bytes(), 0.5);
            }
            if word.chars().count() == 1 && is_wide(word.chars().next().unwrap_or(' ')) {
                wide_run.push(word.chars().next().unwrap_or(' '));
            } else {
                wide_run.clear();
            }
        }
        normalize(&mut vector);
        vector
    }
}

impl Default for LexicalBackend {
    fn default() -> Self {
        Self::new(LEXICAL_DIMENSIONS)
    }
}

impl EmbeddingBackend for LexicalBackend {
    fn name(&self) -> &str {
        "词法向量（没有模型，本机）"
    }

    fn dimensions(&self) -> usize {
        self.dimensions
    }

    fn embed(&self, request: &EmbedRequest) -> Result<EmbeddingBatch, EmbedError> {
        let mut batch = EmbeddingBatch::default();
        for text in &request.texts {
            batch.vectors.push(self.vector_of(text));
        }
        Ok(batch)
    }
}

/// The backend the editor uses.
///
/// The routing table decides where the vectors come from: the server when the
/// table names one, and the vector that is worked out in this process when the
/// table does not. The editor does not lose the feature because no model was
/// installed, and it says which of the two answered.
pub fn the_backend() -> Box<dyn EmbeddingBackend> {
    the_backend_for(Privacy::MayLeave)
}

/// The backend for a kind of work, with the privacy mark taken into account.
///
/// The mark is read, not guessed ([ADR-0014] §5): when the data must not
/// leave this machine, only the routes that are on this machine are allowed,
/// and the vector that is worked out in the process is one of them.
pub fn the_backend_for(privacy: Privacy) -> Box<dyn EmbeddingBackend> {
    the_backend_for_with(&router::Configured::default(), privacy)
}

/// The backend for a kind of work, with what the person configured in front of
/// the table.
pub fn the_backend_for_with(
    configured: &router::Configured,
    privacy: Privacy,
) -> Box<dyn EmbeddingBackend> {
    let router = Router::from_env_and(configured);
    let Ok(route) = router.route_for(Task::Embedding, privacy) else {
        return Box::new(LexicalBackend::default());
    };
    if route.model == LEXICAL_MODEL {
        return Box::new(LexicalBackend::default());
    }
    backend_for_route(route).unwrap_or_else(|_| Box::new(LexicalBackend::default()))
}

/// The backend for a kind of work, with the state of the machine taken into
/// account.
///
/// A model that does not fit in the memory that is free is not the route that
/// is used. The vector that is worked out in the process is always there as
/// the way out: an index is still built, only less well.
pub fn the_backend_for_device(
    configured: &router::Configured,
    privacy: Privacy,
    device: Device,
) -> Box<dyn EmbeddingBackend> {
    let router = Router::from_env_and(configured);
    let Ok(route) = router.choose(Task::Embedding, privacy, device) else {
        return Box::new(LexicalBackend::default());
    };
    if route.model == LEXICAL_MODEL {
        return Box::new(LexicalBackend::default());
    }
    backend_for_route(route).unwrap_or_else(|_| Box::new(LexicalBackend::default()))
}

/// The backend of a route.
///
/// The route says where the vectors come from and which model makes them:
/// the backend is that model, and nothing else decides.
pub fn backend_for_route(route: &Route) -> Result<Box<dyn EmbeddingBackend>, EmbedError> {
    Ok(Box::new(HttpBackend::new(
        route.endpoint.trim(),
        route.model.clone(),
    )?))
}

/// The backend that the environment asks for.
///
/// It is the server when `CODEWEAVER_EMBEDDING_URL` says where it is, and
/// the lexical vector otherwise.
pub fn backend_from_env() -> Result<Box<dyn EmbeddingBackend>, EmbedError> {
    let Ok(url) = std::env::var(EMBEDDING_URL) else {
        return Err(EmbedError::NotConfigured);
    };
    if url.trim().is_empty() {
        return Err(EmbedError::NotConfigured);
    }
    let model = std::env::var(EMBEDDING_MODEL).unwrap_or_else(|_| DEFAULT_MODEL.to_owned());
    Ok(Box::new(HttpBackend::new(url.trim(), model)?))
}

/// Adds a word to the bucket it belongs to.
fn add(vector: &mut [f32], dimensions: usize, word: &[u8], weight: f32) {
    let bucket = (hash_of(word) % dimensions as u64) as usize;
    vector[bucket] += weight;
}

/// The words of a text, in lower case.
///
/// A word of Latin letters is cut at what is not a letter, and a capital
/// letter in the middle of a word starts a new word: `saveDocument` is two
/// words. A character of wide writing is a word of its own, because the text
/// of Chinese has no spaces to cut it at.
fn words_of(text: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut previous_was_lower = false;
    for ch in text.chars() {
        if is_wide(ch) {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_was_lower = false;
            words.push(ch.to_string());
            continue;
        }
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && previous_was_lower && !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
            previous_was_lower = ch.is_lowercase() || ch.is_numeric();
            for lower in ch.to_lowercase() {
                current.push(lower);
            }
            continue;
        }
        if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
        previous_was_lower = false;
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// The stem of a word: the part that the forms of a word have in common.
///
/// It is not a real stemmer: it takes off the endings that code shares most
/// of (`s`, `es`, `ing`, `ed`, `er`) and stops there.
fn stem_of(word: &str) -> String {
    for ending in ["ing", "ers", "er", "ed", "es", "s"] {
        if word.len() > ending.len() + 2 && word.ends_with(ending) {
            return word[..word.len() - ending.len()].to_owned();
        }
    }
    word.to_owned()
}

/// Whether a character is one that a tokenizer counts as a token of its own.
fn is_wide(ch: char) -> bool {
    matches!(ch as u32,
        0x1100..=0x115F
        | 0x2E80..=0x303E
        | 0x3041..=0x33FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xA000..=0xA4CF
        | 0xAC00..=0xD7A3
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F
        | 0xFF00..=0xFF60
        | 0xFFE0..=0xFFE6
        | 0x20000..=0x2FA1F)
}

/// The hash of some bytes.
///
/// It is the hash of FNV-1a: it is the same on every machine and in every
/// run, so an index that was written yesterday still means the same thing
/// today.
fn hash_of(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Makes a vector of length one, so that the angle between two vectors is
/// the angle between the texts they were made of.
fn normalize(vector: &mut [f32]) {
    let length: f32 = vector.iter().map(|value| value * value).sum::<f32>().sqrt();
    if length > 0.0 {
        for value in vector.iter_mut() {
            *value /= length;
        }
    }
}

/// How close two vectors are, from one (the same) to minus one (opposite).
pub fn closeness(left: &[f32], right: &[f32]) -> f32 {
    let mut sum = 0.0f32;
    let mut count = 0usize;
    for (one, other) in left.iter().zip(right.iter()) {
        sum += one * other;
        count += 1;
    }
    if count == 0 {
        return 0.0;
    }
    sum / count as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_has_the_same_vector() {
        let backend = LexicalBackend::default();
        assert_eq!(
            backend.vector_of("save the file"),
            backend.vector_of("save the file")
        );
    }

    #[test]
    fn the_name_of_the_server_says_where_it_is() {
        let local = HttpBackend::new("http://127.0.0.1:11434", "qwen").expect("the client is made");
        assert_eq!(local.name(), "qwen（本机）");
        let remote =
            HttpBackend::new("https://api.example.com", "gpt").expect("the client is made");
        assert_eq!(remote.name(), "gpt（远程）");
    }

    #[test]
    fn the_vector_that_is_worked_out_here_says_that_it_is_here() {
        assert_eq!(
            LexicalBackend::default().name(),
            "词法向量（没有模型，本机）"
        );
    }

    #[test]
    fn the_forms_of_a_word_are_near_each_other() {
        let backend = LexicalBackend::default();
        let saving = backend.vector_of("saving the document");
        let saved = backend.vector_of("saved the document");
        let unrelated = backend.vector_of("the window is painted");
        assert!(closeness(&saving, &saved) > closeness(&saving, &unrelated));
    }

    #[test]
    fn a_camel_case_name_is_two_words() {
        let words = words_of("saveDocument");
        assert_eq!(words, vec!["save".to_owned(), "document".to_owned()]);
    }

    #[test]
    fn a_wide_character_is_a_word_of_its_own() {
        let words = words_of("保存文件");
        assert_eq!(
            words,
            vec![
                "保".to_owned(),
                "存".to_owned(),
                "文".to_owned(),
                "件".to_owned()
            ]
        );
    }

    #[test]
    fn a_vector_is_of_the_size_that_was_asked_for() {
        let backend = LexicalBackend::new(64);
        assert_eq!(backend.vector_of("hello").len(), 64);
        assert_eq!(backend.dimensions(), 64);
    }

    #[test]
    fn a_vector_of_nothing_is_still_a_vector() {
        let backend = LexicalBackend::default();
        let vector = backend.vector_of("");
        assert_eq!(vector.len(), backend.dimensions());
        assert!(vector.iter().all(|value| *value == 0.0));
    }

    #[test]
    fn a_batch_answers_one_vector_for_each_text() {
        let backend = LexicalBackend::default();
        let batch = backend
            .embed(&EmbedRequest {
                texts: vec!["one".to_owned(), "two".to_owned()],
            })
            .expect("the batch is answered");
        assert_eq!(batch.len(), 2);
        assert_eq!(batch.vectors[0].len(), backend.dimensions());
    }

    #[test]
    fn a_backend_that_is_not_configured_says_so() {
        let error = backend_from_env().err();
        // The environment of the test machine may have a server; the error is
        // only checked when there is none.
        if let Some(error) = error {
            assert_eq!(error, EmbedError::NotConfigured);
        }
    }

    #[test]
    fn the_answer_of_a_server_is_read_in_the_order_of_the_texts() {
        // The shape of the answer is what the OpenAI servers send, and it is
        // checked here because the server is not always there.
        let answer =
            r#"{"data":[{"embedding":[0.0,1.0],"index":1},{"embedding":[1.0,0.0],"index":0}]}"#;
        let answer: TheAnswer = serde_json::from_str(answer).expect("the answer is read");
        assert_eq!(answer.data.len(), 2);
        assert_eq!(answer.data[0].index, 1);
        assert_eq!(answer.data[1].index, 0);
    }
}
