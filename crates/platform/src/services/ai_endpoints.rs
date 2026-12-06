//! Where the models are.
//!
//! The editor does not run the models: the models run somewhere else, and
//! the editor asks them. This module says where they are.
//!
//! The settings of the person come first: what the person wrote down in the
//! settings of the editor is what they meant. The environment is behind them,
//! so the scripts that set the variables still work.
//!
//! **Where the data ends up is decided by the address and not by the name**:
//! the same model on this machine and the same model across the city are not
//! the same thing to the person whose code is going there ([ADR-0013] §2).
//!
//! [ADR-0013]: ../../../docs/adr/0013-inference-backend.md

use std::sync::Arc;

use codeweaver_inference::{
    Configured, Device, EmbeddingBackend, Placement, Privacy, Task,
    completion::{CompletionBackend, backend_for_device, backend_for_with},
};

use crate::user_settings::UserSettings;

/// The name of the setting that says where the model of the line completion
/// is.
pub const COMPLETION_URL: &str = "ai.completionUrl";

/// The name of the setting that says which model of the line completion is
/// used.
pub const COMPLETION_MODEL: &str = "ai.completionModel";

/// The name of the setting that says where the model of the semantic index
/// is.
pub const EMBEDDING_URL: &str = "ai.embeddingUrl";

/// The name of the setting that says which model of the semantic index is
/// used.
pub const EMBEDDING_MODEL: &str = "ai.embeddingModel";

/// The endpoints the person configured.
///
/// A setting that is not there is not an endpoint, and a setting that is
/// empty is not an endpoint either: the box of the settings says "未设置"
/// when it is empty, and an endpoint that is not there is the same thing.
pub fn the_configured_endpoints(settings: &UserSettings) -> Configured {
    Configured {
        embedding_url: settings.text(EMBEDDING_URL).map(str::to_owned),
        embedding_model: settings.text(EMBEDDING_MODEL).map(str::to_owned),
        completion_url: settings.text(COMPLETION_URL).map(str::to_owned),
        completion_model: settings.text(COMPLETION_MODEL).map(str::to_owned),
    }
}

/// The backend of the line completion, when there is one.
///
/// There is none when no model is named: the editor cannot write code on its
/// own, and it does not pretend to.
pub fn the_completion_backend(settings: &UserSettings) -> Option<Arc<dyn CompletionBackend>> {
    backend_for_with(&the_configured_endpoints(settings), Privacy::MayLeave).ok()
}

/// The backend of the line completion, with the state of the machine taken
/// into account.
///
/// A model that does not fit in the memory that is free is not the route that
/// is used: the routing table of [ADR-0013] §2 decides, and the caller only
/// says what the machine is like.
pub fn the_completion_backend_on(
    settings: &UserSettings,
    device: Device,
) -> Option<Arc<dyn CompletionBackend>> {
    backend_for_device(&the_configured_endpoints(settings), Privacy::MayLeave, device).ok()
}

/// The backend of the semantic index.
///
/// The vector that is worked out in the process is always there as the
/// fallback: a private project can always be indexed, even when the model is
/// somewhere else.
pub fn the_embedding_backend(settings: &UserSettings) -> Box<dyn EmbeddingBackend> {
    codeweaver_inference::the_backend_for_with(
        &the_configured_endpoints(settings),
        Privacy::MayLeave,
    )
}

/// The backend of the semantic index, with the state of the machine taken
/// into account.
///
/// A model that does not fit in the memory that is free is not the route that
/// is used, and the vector that is worked out in the process is the way out:
/// the index is still built, only less well.
pub fn the_embedding_backend_on(
    settings: &UserSettings,
    device: Device,
) -> Box<dyn EmbeddingBackend> {
    codeweaver_inference::the_backend_for_device(
        &the_configured_endpoints(settings),
        Privacy::MayLeave,
        device,
    )
}

/// Where the vectors of the semantic index come from.
///
/// It is the route of the routing table, in the words the program that builds
/// the index understands: the address of the endpoint and the model to ask
/// for. The vector that is worked out in the process is the way out when
/// there is no endpoint, or when the model does not fit on this machine
/// ([ADR-0013] §2).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    /// The address of the endpoint, or `process` for the vector that is
    /// worked out in the editor.
    pub address: String,
    /// The model to ask for.
    pub model: String,
    /// Where the work goes: `local` or `remote`.
    pub place: &'static str,
}

/// The endpoint of the semantic index.
pub fn the_endpoint_of_the_semantic_index(
    settings: &UserSettings,
    device: Device,
) -> Endpoint {
    let router = codeweaver_inference::Router::from_env_and(&the_configured_endpoints(settings));
    match router.choose(Task::Embedding, Privacy::MayLeave, device) {
        Ok(route) => Endpoint {
            place: the_place_of_a_placement(route.placement),
            address: route.endpoint.clone(),
            model: route.model.clone(),
        },
        Err(_) => Endpoint {
            address: crate::index_process::THE_PROCESS.to_owned(),
            model: codeweaver_inference::LEXICAL_MODEL.to_owned(),
            place: "local",
        },
    }
}

/// The place the work of the line completion goes: `local` or `remote`.
///
/// It is the place of the route, and it is written down with the work
/// ([ADR-0013] §6).
pub fn the_place_of_the_completion(settings: &UserSettings, device: Device) -> &'static str {
    let router = codeweaver_inference::Router::from_env_and(&the_configured_endpoints(settings));
    match router.choose(Task::Completion, Privacy::MayLeave, device) {
        Ok(route) => the_place_of_a_placement(route.placement),
        Err(_) => "local",
    }
}

/// The place the work of the questions goes: `local` or `remote`.
///
/// The agent endpoint is a program on this machine, but the model behind it
/// is not something the editor can see: it counts as *may leave* unless the
/// person says that it is local ([ADR-0013] §2).
pub fn the_place_of_the_questions() -> &'static str {
    let router = codeweaver_inference::Router::from_env_and(&Configured::default());
    match router.route(Task::Question) {
        Ok(route) => the_place_of_a_placement(route.placement),
        Err(_) => "remote",
    }
}

/// The name of the model of the line completion, and where it is.
///
/// The name says which model it is and where its data ends up: `qwen（本机）`
/// and `qwen（远程）` are not the same promise.
pub fn the_name_of_the_completion_model(settings: &UserSettings) -> String {
    let router = codeweaver_inference::Router::from_env_and(&the_configured_endpoints(settings));
    match router.route(Task::Completion) {
        Ok(route) => format!(
            "{}（{}）",
            route.model,
            the_name_of_the_place(route.placement)
        ),
        Err(_) => "没有配置行内补全的模型".to_owned(),
    }
}

/// The name of the model of the semantic index, and where it is.
pub fn the_name_of_the_embedding_model(settings: &UserSettings) -> String {
    let router = codeweaver_inference::Router::from_env_and(&the_configured_endpoints(settings));
    match router.route(Task::Embedding) {
        Ok(route) => format!(
            "{}（{}）",
            route.model,
            the_name_of_the_place(route.placement)
        ),
        Err(_) => "词法向量（没有模型，本机）".to_owned(),
    }
}

/// The name of a place, for the person.
fn the_name_of_the_place(placement: Placement) -> &'static str {
    match placement {
        Placement::Local => "本机",
        Placement::Remote => "远程",
    }
}

/// The name of a place, as the telemetry writes it: `local` or `remote`.
fn the_place_of_a_placement(placement: Placement) -> &'static str {
    match placement {
        Placement::Local => "local",
        Placement::Remote => "remote",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::user_settings::UserSettings;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// The settings of a person who wrote some of them down.
    ///
    /// The settings live in a file, so the file is written: a setting that is
    /// not in a file is not a setting of anybody.
    fn settings_of(pairs: &[(&str, &str)]) -> UserSettings {
        let mut map = serde_json::Map::new();
        for (key, value) in pairs {
            map.insert((*key).to_owned(), serde_json::Value::from(*value));
        }
        let text = serde_json::to_string(&serde_json::Value::Object(map))
            .expect("the settings are written");
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("codeweaver-ai-endpoints-{count}.json"));
        std::fs::write(&path, text).expect("the file of the settings is written");
        let settings = UserSettings::read(Some(path.clone()));
        std::fs::remove_file(&path).ok();
        settings
    }

    /// The number of the files of the tests, so that two tests do not write
    /// into the same file.
    static COUNT: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn a_setting_that_is_not_there_is_not_an_endpoint() {
        let settings = settings_of(&[]);
        let configured = the_configured_endpoints(&settings);
        assert!(configured.completion_url.is_none());
        assert!(configured.embedding_url.is_none());
        assert_eq!(
            the_name_of_the_completion_model(&settings),
            "没有配置行内补全的模型"
        );
    }

    #[test]
    fn what_the_person_wrote_is_the_endpoint() {
        let settings = settings_of(&[
            (COMPLETION_URL, "http://127.0.0.1:11434"),
            (COMPLETION_MODEL, "qwen2.5-coder:7b"),
        ]);
        let configured = the_configured_endpoints(&settings);
        assert_eq!(
            configured.completion_url.as_deref(),
            Some("http://127.0.0.1:11434")
        );
        assert_eq!(
            configured.completion_model.as_deref(),
            Some("qwen2.5-coder:7b")
        );
    }

    #[test]
    fn the_name_of_the_model_says_where_its_data_ends_up() {
        let local = settings_of(&[(COMPLETION_URL, "http://127.0.0.1:11434")]);
        assert!(
            the_name_of_the_completion_model(&local).contains("本机"),
            "the data stays on this machine"
        );
        let remote = settings_of(&[(COMPLETION_URL, "https://api.example.com")]);
        assert!(
            the_name_of_the_completion_model(&remote).contains("远程"),
            "the data goes somewhere else"
        );
    }

    #[test]
    fn a_model_that_is_configured_gives_a_backend() {
        let settings = settings_of(&[(COMPLETION_URL, "http://127.0.0.1:11434")]);
        let backend = the_completion_backend(&settings);
        assert!(backend.is_some(), "there is a backend to ask");
    }

    #[test]
    fn the_index_has_a_backend_even_without_a_model() {
        let settings = settings_of(&[]);
        let backend = the_embedding_backend(&settings);
        assert_eq!(backend.name(), "词法向量（没有模型，本机）");
    }

    #[test]
    fn the_path_of_the_settings_is_not_used_by_the_endpoints() {
        // The endpoints are in the file of the settings, and the file of the
        // settings may be anywhere: the endpoints do not care.
        let settings = UserSettings::read(None);
        let configured = the_configured_endpoints(&settings);
        assert!(configured.completion_url.is_none());
        let _ = PathBuf::new();
    }
}
