pub(crate) mod ai_ask {
    //! A question, and the material it is about.
    //!
    //! The five features of the roadmap that ask a **remote** model something
    //! about the place — the selection, the changes, the commit message, the
    //! debug stop, the terminal — all do it the same way:
    //!
    //! - **one action**: the editor asks the agent one question, and the answer
    //!   lands in the panel of the agent;
    //! - **one kind of material**: the thing the question is about travels with
    //!   the question as a piece of the context ([ADR-0014]), so that the model
    //!   can tell what is the request and what is the material.
    //!
    //! This is the shape of the feature in Visual Studio Code as well: the
    //! inline chat is one surface, and `/explain`, the review of the changes and
    //! the help for a failed command are the same surface with other material.
    //!
    //! [ADR-0014]: ../../../docs/adr/0014-context-builder.md

    use mobius_context::{Piece, PieceKind, Span};

    /// How many lines of the terminal are sent.
    pub const TERMINAL_LINES: usize = 40;

    /// How many lines of the output of the debugger are sent.
    pub const DEBUG_OUTPUT_LINES: usize = 20;

    /// One piece of the material of a question.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Material {
        /// What the material is. The panel shows it, and the model reads it
        /// before the material itself.
        pub reason: String,
        /// The name of the thing the material is, as the model sees it.
        pub path: String,
        /// The material.
        pub text: String,
    }

    impl Material {
        /// The piece of the context this material is.
        pub fn piece(&self) -> Piece {
            Piece::new(
                PieceKind::Material,
                &self.path,
                Span::new(0, 0),
                &self.text,
                &self.reason,
            )
        }
    }

    /// One question, with the material it is about.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Question {
        /// What the question is called, for the log and for the status bar.
        pub title: String,
        /// The question itself. It is what the model is asked.
        pub question: String,
        /// The material the question is about.
        pub material: Vec<Material>,
    }

    impl Question {
        /// The pieces of the material, as the context of a request holds them.
        pub fn pieces(&self) -> Vec<Piece> {
            self.material.iter().map(Material::piece).collect()
        }
    }

    /// The question about the selected code.
    ///
    /// A selection that is not there is a question about the line the caret is
    /// on: a person who asks "what is this" means the line under the caret.
    pub fn about_the_selection(path: &str, text: &str, language: &str) -> Question {
        Question {
            title: "解释选中的代码".to_owned(),
            question: format!(
                "请解释下面这段代码是做什么的、为什么这样写。文件是 {path}，语言是 {language}。\n\n{}",
                text.trim()
            ),
            material: vec![Material {
                reason: format!("选中的代码 · {path}"),
                path: path.to_owned(),
                text: text.to_owned(),
            }],
        }
    }

    /// The question about the changes of the working tree.
    pub fn about_the_changes(diff: &str) -> Question {
        Question {
            title: "审查改动".to_owned(),
            question: "请审查下面这些改动，指出其中可能有问题的地方：逻辑错误、没有处理的边界、\
                      与周围代码不一致的地方。只说真问题，不要说客套话。"
                .to_owned(),
            material: vec![Material {
                reason: "工作区的改动".to_owned(),
                path: "工作区的改动".to_owned(),
                text: diff.to_owned(),
            }],
        }
    }

    /// The question about the commit message.
    pub fn about_the_commit_message(diff: &str) -> Question {
        Question {
            title: "写提交信息".to_owned(),
            question: "请为下面这些改动写一条提交信息：用 Conventional Commits 的写法\
                      （`fix:`、`feat:`、`refactor:` 之类），一句话说清做了什么，不要写正文。"
                .to_owned(),
            material: vec![Material {
                reason: "要提交的改动".to_owned(),
                path: "要提交的改动".to_owned(),
                text: diff.to_owned(),
            }],
        }
    }

    /// The question about the place where the program stopped.
    pub fn about_the_debug_stop(place: &str, frames: &[String], output: &[String]) -> Question {
        let mut text = format!("程序停在：{place}\n\n调用栈：\n");
        for frame in frames {
            text.push_str(frame);
            text.push('\n');
        }
        if !output.is_empty() {
            text.push_str("\n输出：\n");
            for line in output {
                text.push_str(line);
                text.push('\n');
            }
        }
        Question {
            title: "归因这次停住".to_owned(),
            question: "调试程序停在了这里。请说明为什么停在这里：程序想做什么、被什么挡住了，\
                      以及接下来该看什么。只说依据材料能看出来的。"
                .to_owned(),
            material: vec![Material {
                reason: "调试停住的地方".to_owned(),
                path: "调试停住的地方".to_owned(),
                text,
            }],
        }
    }

    /// The question about the terminal.
    pub fn about_the_terminal(command: &str, output: &[String]) -> Question {
        let mut text = String::new();
        if !command.trim().is_empty() {
            text.push_str("跑过的命令：\n");
            text.push_str(command.trim());
            text.push_str("\n\n");
        }
        text.push_str("终端的输出：\n");
        for line in output {
            text.push_str(line);
            text.push('\n');
        }
        Question {
            title: "终端的建议".to_owned(),
            question: "终端里的命令没有成功。请说说它为什么失败，以及接下来该怎么做；\
                      如果命令本身写错了，给出应该写的命令。"
                .to_owned(),
            material: vec![Material {
                reason: "终端".to_owned(),
                path: "终端".to_owned(),
                text,
            }],
        }
    }

    /// The last lines of a list of lines.
    ///
    /// The output of the terminal and of the debugger grows without end, and only
    /// the end of it is about what is happening now.
    pub fn the_tail(lines: &[String], count: usize) -> Vec<String> {
        if lines.len() <= count {
            return lines.to_vec();
        }
        lines[lines.len() - count..].to_vec()
    }

    /// The message of a commit that an answer holds.
    ///
    /// The answer of a model is not the message itself: it may be fenced, it
    /// may have a line of talk in front of it, and it may have the message in
    /// quotes. The message is the first line that says what kind of change it
    /// is, the way Conventional Commits says it.
    ///
    /// An answer that says nothing of the kind gives its first line of words:
    /// a message that is not in the shape of Conventional Commits is still a
    /// message, and the person can change it.
    pub fn the_message_of_the_commit(answer: &str) -> String {
        let mut fallback = String::new();
        for line in answer.lines() {
            let line = line.trim();
            // The fences of a block of code are not a message, and neither is
            // the title of a section of markdown.
            if line.is_empty() || line.starts_with("```") || line.starts_with('#') {
                continue;
            }
            let line = strip_the_quotes(line);
            if let Some(message) = the_conventional_commit(&line) {
                return message;
            }
            // The answer may say in which line the message is.
            if let Some(rest) = after_the_words(&line) {
                let rest = strip_the_quotes(rest);
                if let Some(message) = the_conventional_commit(&rest) {
                    return message;
                }
                if fallback.is_empty() && !rest.is_empty() {
                    fallback = rest;
                }
                continue;
            }
            if fallback.is_empty() {
                fallback = line;
            }
        }
        fallback
    }

    /// The message of a commit that a line holds, if the line says it the way
    /// Conventional Commits says it.
    ///
    /// The kind of the change comes first: a few letters, and now and then a
    /// scope in brackets. The talk of a model comes first too sometimes, and
    /// that is not a kind of change.
    fn the_conventional_commit(line: &str) -> Option<String> {
        let (kind, rest) = line.split_once(':').or_else(|| line.split_once('：'))?;
        if kind.is_empty() || kind.len() > 20 {
            return None;
        }
        if !kind.chars().all(|letter| {
            letter.is_ascii_lowercase()
                || letter.is_ascii_digit()
                || matches!(letter, '-' | '_' | '(' | ')' | '/' | '!' | '.')
        }) {
            return None;
        }
        if !kind.chars().any(|letter| letter.is_ascii_alphabetic()) {
            return None;
        }
        let rest = rest.trim();
        if rest.is_empty() {
            return None;
        }
        Some(format!("{kind}: {rest}"))
    }

    /// The words that the answer may say before the message.
    fn after_the_words(line: &str) -> Option<&str> {
        let ascii = line.to_ascii_lowercase();
        let mut found: Option<(usize, &str)> = None;
        if let Some(at) = ascii.find("commit message") {
            found = Some((at, "commit message"));
        }
        for word in ["提交信息", "提交消息"] {
            if let Some(at) = line.find(word)
                && found.is_none_or(|(current, _)| at < current)
            {
                found = Some((at, word));
            }
        }
        let (at, word) = found?;
        let rest = line[at + word.len()..].trim_start();
        let rest = rest
            .strip_prefix(':')
            .or_else(|| rest.strip_prefix('：'))
            .unwrap_or(rest);
        Some(rest.trim())
    }

    /// The text of a line without the quotes that hold it.
    fn strip_the_quotes(line: &str) -> String {
        let trimmed = line.trim();
        for (open, close) in [('"', '"'), ('\'', '\''), ('`', '`'), ('“', '”'), ('‘', '’')]
        {
            if trimmed.len() > open.len_utf8()
                && trimmed.starts_with(open)
                && trimmed.ends_with(close)
            {
                return trimmed[open.len_utf8()..trimmed.len() - close.len_utf8()]
                    .trim()
                    .to_owned();
            }
        }
        trimmed.to_owned()
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_question_about_the_selection_carries_the_code() {
            let question = about_the_selection("src/app.rs", "let x = 1;", "Rust");
            assert!(question.question.contains("let x = 1;"));
            assert_eq!(question.material.len(), 1);
            assert_eq!(question.material[0].text, "let x = 1;");
        }

        #[test]
        fn the_material_is_a_piece_of_its_own_kind() {
            let question = about_the_selection("src/app.rs", "let x = 1;", "Rust");
            let piece = question.pieces().remove(0);
            assert_eq!(piece.kind, PieceKind::Material);
            assert_eq!(piece.text, "let x = 1;");
            assert!(piece.reason.contains("src/app.rs"), "got {}", piece.reason);
        }

        #[test]
        fn the_question_about_the_changes_carries_the_diff() {
            let question = about_the_changes("--- a/x\n+++ b/x\n");
            assert!(
                question.question.contains("审查"),
                "got {}",
                question.question
            );
            assert!(question.material[0].text.contains("+++ b/x"));
        }

        #[test]
        fn the_question_about_the_commit_message_asks_for_one_line() {
            let question = about_the_commit_message("--- a/x\n+++ b/x\n");
            assert!(question.question.contains("Conventional Commits"));
            assert!(question.question.contains("一句话"));
        }

        #[test]
        fn the_question_about_the_debug_stop_names_the_place() {
            let question = about_the_debug_stop(
                "src/app.rs:42",
                &["#0 main at src/app.rs:42".to_owned()],
                &["panic: boom".to_owned()],
            );
            let text = &question.material[0].text;
            assert!(text.contains("src/app.rs:42"), "got {text}");
            assert!(text.contains("#0 main"), "got {text}");
            assert!(text.contains("panic: boom"), "got {text}");
        }

        #[test]
        fn the_question_about_the_terminal_carries_the_command_and_the_output() {
            let question = about_the_terminal("cargo build", &["error: no such file".to_owned()]);
            let text = &question.material[0].text;
            assert!(text.contains("cargo build"), "got {text}");
            assert!(text.contains("error: no such file"), "got {text}");
        }

        #[test]
        fn the_tail_keeps_the_end_of_the_output() {
            let lines: Vec<String> = (0..100).map(|line| format!("line {line}")).collect();
            let tail = the_tail(&lines, 3);
            assert_eq!(tail.len(), 3);
            assert_eq!(tail[2], "line 99");
        }

        #[test]
        fn the_message_of_a_commit_is_the_line_that_says_what_kind_it_is() {
            let answer = "Sure, here it is:\n\nfeat: 加上命令面板\n\nThat is all.";
            assert_eq!(
                the_message_of_the_commit(answer),
                "feat: 加上命令面板",
                "the talk of the answer is not the message"
            );
        }

        #[test]
        fn a_fenced_message_is_the_message() {
            let answer = "```\nfix: 修好空指针\n```";
            assert_eq!(the_message_of_the_commit(answer), "fix: 修好空指针");
        }

        #[test]
        fn a_message_in_quotes_is_the_message() {
            assert_eq!(
                the_message_of_the_commit("\"fix: 修好空指针\""),
                "fix: 修好空指针"
            );
            assert_eq!(
                the_message_of_the_commit("`fix: 修好空指针`"),
                "fix: 修好空指针"
            );
        }

        #[test]
        fn a_scope_may_be_in_the_message() {
            assert_eq!(
                the_message_of_the_commit("refactor(ui): 把面板拆开"),
                "refactor(ui): 把面板拆开"
            );
        }

        #[test]
        fn the_answer_may_say_in_which_line_the_message_is() {
            let answer = "提交信息：fix: 修好空指针";
            assert_eq!(the_message_of_the_commit(answer), "fix: 修好空指针");
        }

        #[test]
        fn an_answer_without_a_message_gives_its_first_line_of_words() {
            let answer = "把空指针修好了，改了三个地方。";
            assert_eq!(
                the_message_of_the_commit(answer),
                "把空指针修好了，改了三个地方。"
            );
            assert_eq!(the_message_of_the_commit(""), "");
        }

        #[test]
        fn a_title_of_markdown_is_not_a_message() {
            let answer = "# 提交信息\n\n这个改动修了空指针。";
            assert_eq!(the_message_of_the_commit(answer), "这个改动修了空指针。");
        }
    }
}

pub(crate) mod ai_endpoints {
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

    use mobius_inference::{
        Configured, Device, EmbeddingBackend, Placement, Privacy, Task,
        completion::{CompletionBackend, backend_for_device},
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
        backend_for_device(
            &the_configured_endpoints(settings),
            Privacy::MayLeave,
            device,
        )
        .ok()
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
        mobius_inference::the_backend_for_device(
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
    pub fn the_endpoint_of_the_semantic_index(settings: &UserSettings, device: Device) -> Endpoint {
        let router = mobius_inference::Router::from_env_and(&the_configured_endpoints(settings));
        match router.choose(Task::Embedding, Privacy::MayLeave, device) {
            Ok(route) => Endpoint {
                place: the_place_of_a_placement(route.placement),
                address: route.endpoint.clone(),
                model: route.model.clone(),
            },
            Err(_) => Endpoint {
                address: crate::index_process::THE_PROCESS.to_owned(),
                model: mobius_inference::LEXICAL_MODEL.to_owned(),
                place: "local",
            },
        }
    }

    /// The place the work of the line completion goes: `local` or `remote`.
    ///
    /// It is the place of the route, and it is written down with the work
    /// ([ADR-0013] §6).
    pub fn the_place_of_the_completion(settings: &UserSettings, device: Device) -> &'static str {
        let router = mobius_inference::Router::from_env_and(&the_configured_endpoints(settings));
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
        let router = mobius_inference::Router::from_env_and(&Configured::default());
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
        let router = mobius_inference::Router::from_env_and(&the_configured_endpoints(settings));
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
        let router = mobius_inference::Router::from_env_and(&the_configured_endpoints(settings));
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
            let path =
                crate::testing::scratch_dir(&format!("ai-endpoints-{count}")).join("settings.json");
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
            let backend = the_completion_backend_on(&settings, Device::default());
            assert!(backend.is_some(), "there is a backend to ask");
        }

        #[test]
        fn the_index_has_a_backend_even_without_a_model() {
            let settings = settings_of(&[]);
            let backend = the_embedding_backend_on(&settings, Device::default());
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
}
