pub(crate) mod settings {
    //! The settings of the editor, and the page that shows them.
    //!
    //! The page is the way **VS Code** shows its settings, and the editor follows
    //! it there:
    //!
    //! - a **search box** at the top, which narrows the list down as the letters
    //!   are written;
    //! - a **tree of the kinds of settings** on the left: 常规, 文本编辑器, and so
    //!   on;
    //! - the **settings themselves** on the right, each with a name, a sentence
    //!   about what it does, the name VS Code gives it, and the control that
    //!   changes it — a switch, a box with a number, or a list of choices.
    //!
    //! The settings that are in the list are the settings the editor really has.
    //! A setting that does nothing is worse than no setting at all: the person
    //! changes it, nothing happens, and the editor loses their trust.

    use mobius_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::TextMeasurer;

    use crate::extension_host::ExtensionSetting;
    use crate::i18n::{Locale, Translator};
    use crate::icons::{self, Icon};
    use crate::rename::RenameBox;

    /// The kind of settings that the extensions bring.
    pub const EXTENSIONS: &str = "extensions";

    /// The name of the setting that says how big the text is.
    pub const FONT_SIZE: &str = "editor.fontSize";
    /// The concrete monospace family used by editor and terminal text.
    pub const FONT_FAMILY: &str = "editor.fontFamily";
    /// The name of the setting that says how many lines of a file are highlighted.
    pub const MAX_LINES: &str = "editor.maxTokenizationLineLength";
    /// The name of the setting that says how big a file may be to be highlighted.
    pub const MAX_BYTES: &str = "editor.maxTokenizationFileSize";
    /// The name of the setting that says whether the spaces at the end of a line
    /// are taken away when the file is saved.
    pub const TRIM_TRAILING_WHITESPACE: &str = "files.trimTrailingWhitespace";
    /// The name of the setting that says whether the language server formats the
    /// file when it is saved.
    pub const FORMAT_ON_SAVE: &str = "editor.formatOnSave";
    /// The name of the setting that says how many columns one step of the
    /// indentation takes.
    pub const TAB_SIZE: &str = "editor.tabSize";
    /// The name of the setting that says whether the indentation is written with
    /// spaces.
    pub const INSERT_SPACES: &str = "editor.insertSpaces";
    /// The name of the setting that says whether the indentation is read from the
    /// file itself.
    pub const DETECT_INDENTATION: &str = "editor.detectIndentation";
    /// The name of the setting that says which line ending a file is written
    /// with.
    pub const EOL: &str = "files.eol";
    /// The name of the setting that says which encoding a file is written in.
    ///
    /// It is the name VS Code uses, so a settings file written for that editor
    /// works here too.
    pub const ENCODING: &str = "files.encoding";
    /// The name of the setting that says whether a line break is put at the end
    /// of the file when it is saved.
    pub const INSERT_FINAL_NEWLINE: &str = "files.insertFinalNewline";
    /// The name of the setting that says whether the empty lines at the end of the
    /// file are taken away when it is saved.
    pub const TRIM_FINAL_NEWLINES: &str = "files.trimFinalNewlines";

    /// Whether the server formats the line that is being typed.
    ///
    /// It is on by default: the server says which characters it wants to hear
    /// about, and the editor asks about those and about nothing else.
    pub const FORMAT_ON_TYPE: &str = "editor.formatOnType";
    /// The name of the setting that says which theme the editor is drawn with.
    pub const COLOR_THEME: &str = "workbench.colorTheme";
    /// The name of the setting that says when the editor saves a file by itself.
    pub const AUTO_SAVE: &str = crate::auto_save::MODE;
    /// The name of the setting that says how long the editor waits before it
    /// saves a file by itself.
    pub const AUTO_SAVE_DELAY: &str = crate::auto_save::DELAY;
    /// The name of the setting that says when the work that is not saved is
    /// kept.
    pub const HOT_EXIT: &str = crate::hot_exit::SETTING;
    /// The name of the setting that says how much is written down about how the
    /// editor is used.
    pub const TELEMETRY_LEVEL: &str = crate::telemetry::Level::SETTING;
    /// The name of the setting that says how big a file may be to be treated
    /// like the others.
    pub const LARGE_FILE_MB: &str = crate::large_file::MAX_MEMORY_FOR_LARGE_FILES_MB;
    /// The name of the setting that says how many lines a file may have to be
    /// treated like the others.
    pub const LARGE_FILE_LINES: &str = crate::large_file::MAX_MEMORY_FOR_LARGE_FILES_LINES;
    /// The name of the setting that says whether the editor treats the big files
    /// differently at all.
    pub const LARGE_FILE_OPTIMIZATIONS: &str = crate::large_file::LARGE_FILE_OPTIMIZATIONS;
    /// The name of the setting that says which language the interface is in.
    pub const UI_LANGUAGE: &str = "uiLanguage";
    /// The name of the setting that holds the secrets of the person.
    ///
    /// The secrets are not really settings: they are not written in the file of
    /// the settings, and their value is never shown. They are on the same page
    /// because that is where a person looks for them.
    pub const SECRETS: &str = "secrets";
    /// The name of the setting that says how much CPU the Wasm module of an
    /// extension may spend.
    ///
    /// It is the **total** of the module's whole life, not a rate: the module runs
    /// for as long as the editor runs, so a rate has no end to it.
    pub const WASM_CPU_BUDGET: &str = "extensions.wasmCpuBudget";
    /// The name of the setting that says how much memory the Wasm module of an
    /// extension may hold, in megabytes.
    pub const WASM_MEMORY_MB: &str = "extensions.wasmMemoryMb";

    /// Where the changes of the settings go.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Scope {
        /// The settings of the person, in the file of the person.
        User,
        /// The settings of the folder the editor is in, in the file of that
        /// folder.
        Folder,
        /// The settings of the project, in the file of the workspace.
        Workspace,
    }

    impl Scope {
        /// The name of the scope, for the person.
        #[cfg(test)]
        pub fn title(self) -> &'static str {
            match self {
                Scope::User => "用户",
                Scope::Folder => "文件夹",
                Scope::Workspace => "工作区",
            }
        }
    }

    /// The value of a setting.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        /// A switch that is on or off.
        Flag(bool),
        /// A number.
        Number(f64),
        /// A text.
        Text(String),
    }

    impl Value {
        /// The number behind the value, when there is one.
        pub fn number(&self) -> Option<f64> {
            match self {
                Value::Number(number) => Some(*number),
                _ => None,
            }
        }

        /// The switch behind the value, when there is one.
        pub fn flag(&self) -> Option<bool> {
            match self {
                Value::Flag(flag) => Some(*flag),
                _ => None,
            }
        }

        /// How the value is written into the file of the settings.
        pub fn to_json(&self) -> serde_json::Value {
            match self {
                Value::Flag(flag) => serde_json::Value::from(*flag),
                Value::Number(number) => serde_json::Number::from_f64(*number)
                    .map(serde_json::Value::Number)
                    .unwrap_or(serde_json::Value::Null),
                Value::Text(text) => serde_json::Value::from(text.clone()),
            }
        }
    }

    /// One choice of a list of choices.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Choice {
        /// The value the file of the settings writes.
        pub value: String,
        /// The name of the choice, for the person.
        pub title: String,
    }

    /// How a setting is changed.
    #[derive(Clone, Debug, PartialEq)]
    pub enum Control {
        /// A switch that is on or off.
        Toggle {
            /// Whether it is on now.
            value: bool,
        },
        /// A number that is written in a box.
        Number {
            /// The number now.
            value: f64,
            /// The smallest number that may be written.
            min: f64,
            /// The largest number that may be written.
            max: f64,
            /// How much one notch of the wheel changes the number.
            step: f64,
        },
        /// One of a list of choices.
        Choice {
            /// The choices, in the order they are shown.
            options: Vec<Choice>,
            /// The value of the choice that is picked.
            value: String,
        },
        /// A text that is written in a box.
        Text {
            /// The text that is in the box now.
            value: String,
        },
        /// A secret that is written in a box.
        ///
        /// The value of a secret is **not shown**: the box holds dots, and the
        /// value itself only lives in the store of the secrets, sealed with the
        /// account of the person. A secret that has a value is shown as a row of
        /// dots, and one that has not is shown as the words «未设置».
        ///
        /// The name of the secret is the name of the setting: it is written in
        /// the box of the name, and the value is written in the box of the value.
        Secret {
            /// The name of the secret.
            name: String,
            /// Whether the secret has a value.
            is_set: bool,
        },
    }

    impl Control {
        /// The value the control has now.
        pub fn value(&self) -> Value {
            match self {
                Control::Toggle { value } => Value::Flag(*value),
                Control::Number { value, .. } => Value::Number(*value),
                Control::Choice { value, .. } => Value::Text(value.clone()),
                Control::Text { value } => Value::Text(value.clone()),
                // The value of a secret is never a value that can be written
                // down: the box only knows whether there is one.
                Control::Secret { is_set, .. } => Value::Flag(*is_set),
            }
        }

        /// Puts a value into the control.
        ///
        /// Returns whether the value was taken: a number outside the range of a
        /// box is not taken, because the box cannot show it.
        pub fn set(&mut self, value: &Value) -> bool {
            match (self, value) {
                (Control::Toggle { value: on }, Value::Flag(flag)) => {
                    *on = *flag;
                    true
                }
                (
                    Control::Number {
                        value: number,
                        min,
                        max,
                        ..
                    },
                    Value::Number(wanted),
                ) => {
                    if *wanted < *min || *wanted > *max {
                        return false;
                    }
                    *number = *wanted;
                    true
                }
                (
                    Control::Choice {
                        value: picked,
                        options,
                    },
                    Value::Text(text),
                ) => {
                    if !options.iter().any(|option| option.value == *text) {
                        return false;
                    }
                    *picked = text.clone();
                    true
                }
                (Control::Text { value }, Value::Text(text)) => {
                    *value = text.clone();
                    true
                }
                (Control::Secret { is_set, .. }, Value::Flag(flag)) => {
                    *is_set = *flag;
                    true
                }
                _ => false,
            }
        }
    }

    /// One setting the person can change.
    ///
    /// The names are **owned**: a setting that an extension brings has a name
    /// that is not known when the editor is written, and it has to be written
    /// down somewhere.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Setting {
        /// The name of the setting, the way VS Code names it.
        ///
        /// The name is what the file of the settings uses, so it is the one the
        /// person sees when they open the file by hand.
        pub id: String,
        /// The name of the setting, for the person.
        pub title: String,
        /// What the setting does, in one sentence.
        pub description: String,
        /// The kind of setting it is.
        pub category: String,
        /// How the setting is changed.
        pub control: Control,
        /// The value the editor has when nothing says otherwise.
        pub default: Value,
    }

    impl Setting {
        /// Whether the setting has a value that is not the one it has by default.
        pub fn is_changed(&self) -> bool {
            self.control.value() != self.default
        }
    }

    fn localize_catalog(settings: &mut [Setting], translator: &Translator) {
        for setting in settings {
            let key = match setting.id.as_str() {
                COLOR_THEME => Some("settings.theme"),
                TRIM_TRAILING_WHITESPACE => Some("settings.trim_trailing_whitespace"),
                FORMAT_ON_SAVE => Some("settings.format_on_save"),
                FORMAT_ON_TYPE => Some("settings.format_on_type"),
                FONT_FAMILY => Some("settings.font_family"),
                FONT_SIZE => Some("settings.font_size"),
                MAX_LINES => Some("settings.highlight_line_limit"),
                MAX_BYTES => Some("settings.highlight_size_limit"),
                AUTO_SAVE => Some("settings.auto_save"),
                AUTO_SAVE_DELAY => Some("settings.auto_save_delay"),
                HOT_EXIT => Some("settings.hot_exit"),
                UI_LANGUAGE => Some("settings.language"),
                _ => None,
            };
            if let Some(key) = key {
                setting.title = translator.t(&format!("{key}.title")).to_owned();
                setting.description = translator.t(&format!("{key}.description")).to_owned();
            }
            if setting.id == UI_LANGUAGE
                && let Control::Choice { options, .. } = &mut setting.control
            {
                for option in options {
                    option.title = match option.value.as_str() {
                        "zh-CN" => translator.t("settings.language.zh_cn").to_owned(),
                        "en-US" => translator.t("settings.language.en_us").to_owned(),
                        _ => option.title.clone(),
                    };
                }
            }
            if setting.id == FONT_FAMILY
                && let Control::Choice { options, .. } = &mut setting.control
                && let Some(system) = options.iter_mut().find(|option| option.value.is_empty())
            {
                system.title = translator.t("settings.font_family.system").to_owned();
            }
        }
    }

    fn category_title(locale: Locale, category: &str) -> String {
        let translator = Translator::new(locale);
        let key = match category {
            "general" => "settings.category.general",
            "text" => "settings.category.text",
            "search" => "settings.category.search",
            "files" => "settings.category.files",
            "debug" => "settings.category.debug",
            "telemetry" => "settings.category.telemetry",
            "ai" => "settings.category.ai",
            "ai_advanced" => "settings.category.ai_advanced",
            "secrets" => "settings.category.secrets",
            EXTENSIONS => "settings.category.extensions",
            _ => "settings.scope.other",
        };
        translator.t(key).to_owned()
    }

    /// The values the editor has now.
    ///
    /// The catalog is built from these: a setting that is not in the list does
    /// not exist, and a setting that is in the list shows what it is now.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Values {
        /// How big the text is, in pixels.
        pub font_size: f64,
        /// The concrete monospace family, or an empty string for the system default.
        pub font_family: String,
        /// How many lines of a file are still highlighted.
        pub max_lines: usize,
        /// How big a file may be to be highlighted, in bytes.
        pub max_bytes: usize,
        /// Whether the spaces at the end of a line are taken away when a file is
        /// saved.
        pub trim_trailing_whitespace: bool,
        /// Whether the language server formats the file when it is saved.
        pub format_on_save: bool,
        /// Whether the language server formats the line while it is typed.
        pub format_on_type: bool,
        /// How many columns one step of the indentation takes.
        pub tab_size: f64,
        /// Whether the indentation is written with spaces.
        pub insert_spaces: bool,
        /// Whether the indentation is read from the file itself.
        pub detect_indentation: bool,
        /// Which line ending a file is written with.
        pub eol: String,
        /// Which encoding a file is written in.
        ///
        /// It is the name the settings use: `gbk`, `shift_jis`, and `auto` for
        /// the editor that looks at the file and works it out.
        pub encoding: String,
        /// Whether a line break is put at the end of the file when it is saved.
        pub insert_final_newline: bool,
        /// Whether the empty lines at the end of the file are taken away when it
        /// is saved.
        pub trim_final_newlines: bool,
        /// The id of the theme the editor is drawn with.
        pub color_theme: String,
        /// When the editor saves a file by itself.
        pub auto_save: String,
        /// How long the editor waits before it saves a file by itself, in
        /// milliseconds.
        pub auto_save_delay: f64,
        /// When the work that is not saved is kept.
        pub hot_exit: String,
        /// How much is written down about how the editor is used.
        pub telemetry_level: String,
        /// How big a file may be, in megabytes, before the editor treats it
        /// differently from the others.
        pub large_file_mb: f64,
        /// How many lines a file may have before the editor treats it
        /// differently from the others.
        pub large_file_lines: f64,
        /// Whether the editor treats the big files differently at all.
        pub large_file_optimizations: bool,
        /// The language of the interface.
        pub ui_language: String,
        /// Where the model of the line completion is.
        pub completion_url: String,
        /// Which model of the line completion is used.
        pub completion_model: String,
        /// Where the model of the semantic index is.
        pub embedding_url: String,
        /// Which model of the semantic index is used.
        pub embedding_model: String,
    }

    /// The settings the editor has, with the themes that are on offer.
    ///
    /// Only the settings that really do something are here: a setting that does
    /// nothing is a lie the editor tells the person.
    ///
    /// The themes are **given**, not looked up: the ones of the extensions are in
    /// there too, and the person can pick one of them.
    ///
    /// This is the list **without** the secrets of the person: the editor builds
    /// its own with [`catalog_with_secrets`]. The checks use this one, because a
    /// check that wants a secret asks for it by name.
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn catalog(values: &Values, themes: &crate::theme::Registry) -> Vec<Setting> {
        catalog_with_secrets(values, themes, &[])
    }

    /// The settings the editor has, together with the secrets of the person.
    ///
    /// The secrets are **not** settings: they are not in the file of the
    /// settings, and their value is never shown. They are on the same page
    /// because that is where a person looks for them, and the box of a secret
    /// shows dots instead of the value.
    pub fn catalog_with_secrets(
        values: &Values,
        themes: &crate::theme::Registry,
        secrets: &[(String, bool)],
    ) -> Vec<Setting> {
        let mut settings = the_general_settings(values, themes);
        settings.extend(the_text_settings(values));
        settings.extend(the_files_settings(values));
        settings.extend(the_telemetry_settings(values));
        settings.extend(the_ai_chat_settings());
        for (id, title) in [
            (crate::agent::DEEPSEEK_KEY, "DeepSeek API Key"),
            (crate::agent::MINIMAX_KEY, "MiniMax API Key"),
            (crate::agent::KIMI_KEY, "Kimi API Key"),
            (crate::agent::QWEN_KEY, "Qwen API Key"),
        ] {
            settings.push(Setting {
                id: id.to_owned(),
                title: title.to_owned(),
                description: "保存在本机机密库。留空并保存可删除。".to_owned(),
                category: "ai".to_owned(),
                control: Control::Secret {
                    name: id.to_owned(),
                    is_set: secrets.iter().any(|(name, set)| name == id && *set),
                },
                default: Value::Flag(false),
            });
        }
        settings.extend(the_ai_acp_settings());
        settings.extend(the_ai_settings(values));
        settings.extend(the_files_large_settings(values));
        settings.extend(the_general_language_settings(values));
        settings.extend(the_wasm_limit_settings());
        settings.extend(the_secret_settings(secrets));
        settings
    }

    /// The settings of the kind `extensions` that are about the modules of the
    /// extensions.
    ///
    /// A module of an extension runs **inside** the editor, so it is the editor
    /// that says how much it may have. Both limits are a ceiling: the settings
    /// may make them smaller, never larger.
    fn the_wasm_limit_settings() -> Vec<Setting> {
        let limits = crate::extension_host::WasmLimits::default();
        let megabytes = (limits.memory_bytes / (1024 * 1024)) as f64;
        vec![
            Setting {
                id: WASM_CPU_BUDGET.to_owned(),
                title: "扩展模块的 CPU 额度".to_owned(),
                description: "一个扩展的 Wasm 模块整个运行期间可以花掉的 CPU，单位是 fuel。这是总额，不是每秒的：额度用完了，模块就被停掉。".to_owned(),
                category: EXTENSIONS.to_owned(),
                control: Control::Number {
                    value: limits.cpu_budget as f64,
                    min: 1_000.0,
                    max: 1.0e15,
                    step: 1.0e9,
                },
                default: Value::Number(limits.cpu_budget as f64),
            },
            Setting {
                id: WASM_MEMORY_MB.to_owned(),
                title: "扩展模块的内存上限".to_owned(),
                description: "一个扩展的 Wasm 模块可以占住的线性内存，单位是 MB。要更多时内存的增长被拒绝，但模块还能继续跑。".to_owned(),
                category: EXTENSIONS.to_owned(),
                control: Control::Number {
                    value: megabytes,
                    min: 1.0,
                    max: 1024.0,
                    step: 1.0,
                },
                default: Value::Number(megabytes),
            },
        ]
    }

    /// The settings of the kind `general` that are about the editor itself.
    fn the_general_settings(values: &Values, themes: &crate::theme::Registry) -> Vec<Setting> {
        vec![
            Setting {
                id: COLOR_THEME.to_owned(),
                title: "颜色主题".to_owned(),
                description: "编辑器窗口和文档文字的颜色。".to_owned(),
                category: "general".to_owned(),
                control: Control::Choice {
                    options: themes
                        .all()
                        .iter()
                        .map(|theme| Choice {
                            value: theme.id.clone(),
                            title: theme.label.clone(),
                        })
                        .collect(),
                    value: values.color_theme.clone(),
                },
                default: Value::Text(themes.default_theme().id.clone()),
            },
            Setting {
                id: TRIM_TRAILING_WHITESPACE.to_owned(),
                title: "保存时删除行尾空格".to_owned(),
                description: "保存文件时，每一行末尾的空格和制表符都被删去。".to_owned(),
                category: "general".to_owned(),
                control: Control::Toggle {
                    value: values.trim_trailing_whitespace,
                },
                default: Value::Flag(false),
            },
            Setting {
                id: FORMAT_ON_SAVE.to_owned(),
                title: "保存时格式化".to_owned(),
                description: "文件写进磁盘之后，语言服务器会把它排好版，排好的样子再写回去。"
                    .to_owned(),
                category: "general".to_owned(),
                control: Control::Toggle {
                    value: values.format_on_save,
                },
                default: Value::Flag(false),
            },
            Setting {
                id: FORMAT_ON_TYPE.to_owned(),
                title: "打完就格式化".to_owned(),
                description:
                    "打字的时候，语言服务器会把这行排好版。服务器没有这个本事时，编辑器一次也不会问。"
                        .to_owned(),
                category: "general".to_owned(),
                control: Control::Toggle {
                    value: values.format_on_type,
                },
                default: Value::Flag(true),
            },
        ]
    }

    /// The settings of the kind `text`: the letters and the syntax colours.
    fn the_text_settings(values: &Values) -> Vec<Setting> {
        vec![
            Setting {
                id: FONT_FAMILY.to_owned(),
                title: "字体".to_owned(),
                description: "编辑器与终端使用的等宽字体。内置字体无需在系统中安装。".to_owned(),
                category: "general".to_owned(),
                control: Control::Choice {
                    options: mobius_render::EDITOR_FONT_FAMILIES
                        .iter()
                        .map(|(value, title)| Choice {
                            value: (*value).to_owned(),
                            title: (*title).to_owned(),
                        })
                        .collect(),
                    value: values.font_family.clone(),
                },
                default: Value::Text(String::new()),
            },
            Setting {
                id: FONT_SIZE.to_owned(),
                title: "字号".to_owned(),
                description: "编辑器字体的大小，以像素为单位。".to_owned(),
                category: "text".to_owned(),
                control: Control::Number {
                    value: values.font_size,
                    min: 8.0,
                    max: 40.0,
                    step: 1.0,
                },
                default: Value::Number(14.0),
            },
            Setting {
                id: MAX_LINES.to_owned(),
                title: "语法高亮的行数上限".to_owned(),
                description: "超过这个行数的文件不再做语法高亮。".to_owned(),
                category: "text".to_owned(),
                control: Control::Number {
                    value: values.max_lines as f64,
                    min: 1_000.0,
                    max: 200_000.0,
                    step: 1_000.0,
                },
                default: Value::Number(50_000.0),
            },
            Setting {
                id: MAX_BYTES.to_owned(),
                title: "语法高亮的大小上限".to_owned(),
                description: "超过这个大小的文件不再做语法高亮。".to_owned(),
                category: "text".to_owned(),
                control: Control::Number {
                    value: values.max_bytes as f64,
                    min: 100_000.0,
                    max: 20_000_000.0,
                    step: 100_000.0,
                },
                default: Value::Number(1_000_000.0),
            },
            Setting {
                id: TAB_SIZE.to_owned(),
                title: "缩进宽度".to_owned(),
                description: "按一次 Tab 缩进几个字符。".to_owned(),
                category: "text".to_owned(),
                control: Control::Number {
                    value: values.tab_size,
                    min: 1.0,
                    max: 16.0,
                    step: 1.0,
                },
                default: Value::Number(4.0),
            },
            Setting {
                id: INSERT_SPACES.to_owned(),
                title: "用空格缩进".to_owned(),
                description: "缩进的时候写空格，而不是制表符。".to_owned(),
                category: "text".to_owned(),
                control: Control::Toggle {
                    value: values.insert_spaces,
                },
                default: Value::Flag(true),
            },
            Setting {
                id: DETECT_INDENTATION.to_owned(),
                title: "按文件自己猜缩进".to_owned(),
                description: "打开文件时看它怎么写缩进，就照着它的宽度和空格来。".to_owned(),
                category: "text".to_owned(),
                control: Control::Toggle {
                    value: values.detect_indentation,
                },
                default: Value::Flag(true),
            },
        ]
    }

    /// The settings of the kind `files` that are about writing the file back.
    fn the_files_settings(values: &Values) -> Vec<Setting> {
        vec![
            Setting {
                id: AUTO_SAVE.to_owned(),
                title: "自动保存".to_owned(),
                description: "编辑器在什么时候替人把文件写回磁盘。".to_owned(),
                category: "files".to_owned(),
                control: Control::Choice {
                    options: crate::auto_save::Mode::all()
                        .iter()
                        .map(|mode| Choice {
                            value: mode.id().to_owned(),
                            title: mode.title().to_owned(),
                        })
                        .collect(),
                    value: values.auto_save.clone(),
                },
                default: Value::Text(crate::auto_save::Mode::Off.id().to_owned()),
            },
            Setting {
                id: AUTO_SAVE_DELAY.to_owned(),
                title: "自动保存的等待时间".to_owned(),
                description: "停手多久之后，编辑器把文件写回磁盘，单位是毫秒。".to_owned(),
                category: "files".to_owned(),
                control: Control::Number {
                    value: values.auto_save_delay,
                    min: 100.0,
                    max: 600_000.0,
                    step: 100.0,
                },
                default: Value::Number(crate::auto_save::DEFAULT_DELAY as f64),
            },
            Setting {
                id: HOT_EXIT.to_owned(),
                title: "退出时保留未保存的改动".to_owned(),
                description: "编辑器退出或崩溃后，没有保存的文件在下次启动时被放回编辑器。".to_owned(),
                category: "files".to_owned(),
                control: Control::Choice {
                    options: crate::hot_exit::Mode::all()
                        .iter()
                        .map(|mode| Choice {
                            value: mode.id().to_owned(),
                            title: mode.title().to_owned(),
                        })
                        .collect(),
                    value: values.hot_exit.clone(),
                },
                default: Value::Text(crate::hot_exit::Mode::OnExit.id().to_owned()),
            },
            Setting {
                id: EOL.to_owned(),
                title: "换行符".to_owned(),
                description: "文件写回磁盘时用什么换行。自动就是照文件原来的写法，不改动它。".to_owned(),
                category: "files".to_owned(),
                control: Control::Choice {
                    options: mobius_workspace::Eol::IDS
                        .iter()
                        .filter_map(|id| mobius_workspace::Eol::parse(id))
                        .map(|eol| Choice {
                            value: eol.id().to_owned(),
                            title: eol.label().to_owned(),
                        })
                        .collect(),
                    value: values.eol.clone(),
                },
                default: Value::Text(mobius_workspace::Eol::Auto.id().to_owned()),
            },
            Setting {
                id: ENCODING.to_owned(),
                title: "文件编码".to_owned(),
                description: "文件是什么编码，就用什么编码读回来、存回去。自动就是看文件自己说的和文件的长相来猜：UTF-8、GBK、Shift_JIS 都认得出。".to_owned(),
                category: "files".to_owned(),
                control: Control::Choice {
                    options: mobius_workspace::Encoding::the_choices()
                        .iter()
                        .map(|(value, title)| Choice {
                            value: (*value).to_owned(),
                            title: (*title).to_owned(),
                        })
                        .collect(),
                    value: values.encoding.clone(),
                },
                default: Value::Text("auto".to_owned()),
            },
            Setting {
                id: INSERT_FINAL_NEWLINE.to_owned(),
                title: "文件末尾留一个换行".to_owned(),
                description: "保存时，如果最后一行没有换行，就给它补一个。".to_owned(),
                category: "files".to_owned(),
                control: Control::Toggle {
                    value: values.insert_final_newline,
                },
                default: Value::Flag(false),
            },
            Setting {
                id: TRIM_FINAL_NEWLINES.to_owned(),
                title: "保存时删掉末尾的空行".to_owned(),
                description: "文件末尾多余的空行在保存时被删掉，只留最后一行。".to_owned(),
                category: "files".to_owned(),
                control: Control::Toggle {
                    value: values.trim_final_newlines,
                },
                default: Value::Flag(false),
            },
        ]
    }

    /// The settings of the kind `telemetry`.
    fn the_telemetry_settings(values: &Values) -> Vec<Setting> {
        vec![
            Setting {
                id: TELEMETRY_LEVEL.to_owned(),
                title: "遥测级别".to_owned(),
                description: "编辑器把自己用得怎么样写下来。关掉就什么都不写；写下来的东西只留在本机，不会自己发出去。".to_owned(),
                category: "telemetry".to_owned(),
                control: Control::Choice {
                    options: vec![
                        Choice {
                            value: crate::telemetry::Level::Off.id().to_owned(),
                            title: "关闭".to_owned(),
                        },
                        Choice {
                            value: crate::telemetry::Level::Error.id().to_owned(),
                            title: "只写错误".to_owned(),
                        },
                        Choice {
                            value: crate::telemetry::Level::All.id().to_owned(),
                            title: "写全部".to_owned(),
                        },
                    ],
                    value: values.telemetry_level.clone(),
                },
                default: Value::Text(crate::telemetry::Level::Off.id().to_owned()),
            },
        ]
    }

    /// The settings of the kind `ai` that are about the models.
    fn the_ai_settings(values: &Values) -> Vec<Setting> {
        vec![
            Setting {
                id: crate::ai_endpoints::COMPLETION_URL.to_owned(),
                title: "行内补全的端点".to_owned(),
                description: "写代码的模型在哪里。留空就没有行内补全：编辑器不自己写代码。地址在本机就写本机地址，模型跑在别处就写那个地址。".to_owned(),
                category: "ai".to_owned(),
                control: Control::Text {
                    value: values.completion_url.clone(),
                },
                default: Value::Text(String::new()),
            },
            Setting {
                id: crate::ai_endpoints::COMPLETION_MODEL.to_owned(),
                title: "行内补全的模型".to_owned(),
                description: "端点上用哪个模型。留空就用端点自己说的那个。".to_owned(),
                category: "ai".to_owned(),
                control: Control::Text {
                    value: values.completion_model.clone(),
                },
                default: Value::Text(String::new()),
            },
            Setting {
                id: crate::ai_endpoints::EMBEDDING_URL.to_owned(),
                title: "语义索引的端点".to_owned(),
                description: "算向量的模型在哪里。留空就用编辑器自己算的词法向量：它在本机，没有模型。".to_owned(),
                category: "ai".to_owned(),
                control: Control::Text {
                    value: values.embedding_url.clone(),
                },
                default: Value::Text(String::new()),
            },
            Setting {
                id: crate::ai_endpoints::EMBEDDING_MODEL.to_owned(),
                title: "语义索引的模型".to_owned(),
                description: "端点上用哪个模型。留空就用端点自己说的那个。".to_owned(),
                category: "ai".to_owned(),
                control: Control::Text {
                    value: values.embedding_model.clone(),
                },
                default: Value::Text(String::new()),
            },
        ]
    }

    /// The settings of the kind `files` that are about the big files.
    fn the_files_large_settings(values: &Values) -> Vec<Setting> {
        vec![
            Setting {
                id: LARGE_FILE_OPTIMIZATIONS.to_owned(),
                title: "大文件优化".to_owned(),
                description: "太大的文件不再交给语言服务器，也不再能改：编辑器跟不上这么大的文件。"
                    .to_owned(),
                category: "files".to_owned(),
                control: Control::Toggle {
                    value: values.large_file_optimizations,
                },
                default: Value::Flag(true),
            },
            Setting {
                id: LARGE_FILE_MB.to_owned(),
                title: "大文件的大小上限".to_owned(),
                description: "超过这个大小的文件不再交给语言服务器，也不再能改，单位是 MB。"
                    .to_owned(),
                category: "files".to_owned(),
                control: Control::Number {
                    value: values.large_file_mb,
                    min: 1.0,
                    max: 4096.0,
                    step: 1.0,
                },
                default: Value::Number(
                    (crate::large_file::DEFAULT_MAX_BYTES / (1024 * 1024)) as f64,
                ),
            },
            Setting {
                id: LARGE_FILE_LINES.to_owned(),
                title: "大文件的行数上限".to_owned(),
                description: "超过这个行数的文件不再交给语言服务器，也不再能改。".to_owned(),
                category: "files".to_owned(),
                control: Control::Number {
                    value: values.large_file_lines,
                    min: 1_000.0,
                    max: 2_000_000.0,
                    step: 10_000.0,
                },
                default: Value::Number(crate::large_file::DEFAULT_MAX_LINES as f64),
            },
        ]
    }

    /// The setting of the kind `general` that is about the language of the
    /// interface.
    fn the_general_language_settings(values: &Values) -> Vec<Setting> {
        vec![Setting {
            id: UI_LANGUAGE.to_owned(),
            title: "界面语言".to_owned(),
            description: "编辑器用哪一种语言说话。改完要重新启动编辑器。".to_owned(),
            category: "general".to_owned(),
            control: Control::Choice {
                options: vec![
                    Choice {
                        value: "zh-CN".to_owned(),
                        title: "简体中文".to_owned(),
                    },
                    Choice {
                        value: "en-US".to_owned(),
                        title: "English".to_owned(),
                    },
                ],
                value: values.ui_language.clone(),
            },
            default: Value::Text("en-US".to_owned()),
        }]
    }

    /// The provider settings for AI conversations.
    fn the_ai_chat_settings() -> Vec<Setting> {
        let mut settings = vec![Setting {
            id: crate::agent::PROVIDER.to_owned(),
            title: "AI 对话供应商".to_owned(),
            description: "选择 AI 对话使用的供应商。".to_owned(),
            category: "ai".to_owned(),
            control: Control::Choice {
                options: [
                    ("deepseek", "DeepSeek"),
                    ("minimax-cn", "MiniMax"),
                    ("kimi", "Kimi"),
                    ("qwen", "Qwen"),
                ]
                .into_iter()
                .map(|(value, title)| Choice {
                    value: value.to_owned(),
                    title: title.to_owned(),
                })
                .collect(),
                value: "deepseek".to_owned(),
            },
            default: Value::Text("deepseek".to_owned()),
        }];
        let mut advanced = vec![
            ai_choice_setting(
                crate::agent::BASE_URL,
                "AI 对话 API 基础地址",
                "选择供应商的 API 地址；使用默认地址时由供应商决定。",
                &[
                    ("", "供应商默认地址"),
                    ("https://api.deepseek.com", "DeepSeek 官方地址"),
                    (
                        "https://api.minimaxi.com/anthropic",
                        "MiniMax 中国站官方地址",
                    ),
                ],
            ),
            ai_choice_setting(
                crate::agent::MODEL,
                "AI 对话模型",
                "选择内置供应商支持的对话模型。",
                &[
                    ("", "供应商默认模型"),
                    ("deepseek-flash", "DeepSeek Flash"),
                    ("MiniMax-M3", "MiniMax M3"),
                    ("kimi-k2.5", "Kimi K2.5"),
                    ("qwen3-coder-plus", "Qwen3 Coder Plus"),
                ],
            ),
        ];
        for setting in &mut advanced {
            setting.category = "ai_advanced".to_owned();
        }
        settings.extend(advanced);
        settings
    }

    fn the_ai_acp_settings() -> Vec<Setting> {
        let mut settings = vec![
            ai_choice_setting(
                crate::agent::COMMAND,
                "ACP 启动命令",
                "选择启动 ACP 运行时的本机程序。",
                &[
                    ("", "未设置"),
                    ("node", "Node.js"),
                    ("npx", "npx"),
                    ("bun", "Bun"),
                ],
            ),
            ai_choice_setting(
                crate::agent::ARGS,
                "ACP 启动参数",
                "选择 ACP 服务脚本相对于工作目录的位置。",
                &[
                    ("", "无启动参数"),
                    ("[]", "空参数列表"),
                    (
                        "[\"../codeweaver-hermes-lab/dist/runners/acp-server.js\"]",
                        "相邻仓库 Hermes ACP 服务",
                    ),
                ],
            ),
            ai_choice_setting(
                crate::agent::CWD,
                "ACP 工作目录",
                "选择 ACP 进程的工作目录。",
                &[
                    ("", "当前文件或编辑器工作目录"),
                    (".", "当前目录"),
                    ("..", "上一级目录"),
                ],
            ),
        ];
        for setting in &mut settings {
            setting.category = "ai_advanced".to_owned();
        }
        settings
    }

    fn ai_choice_setting(
        id: &str,
        title: &str,
        description: &str,
        choices: &[(&str, &str)],
    ) -> Setting {
        Setting {
            id: id.to_owned(),
            title: title.to_owned(),
            description: description.to_owned(),
            category: "ai".to_owned(),
            control: Control::Choice {
                options: choices
                    .iter()
                    .map(|(value, title)| Choice {
                        value: (*value).to_owned(),
                        title: (*title).to_owned(),
                    })
                    .collect(),
                value: String::new(),
            },
            default: Value::Text(String::new()),
        }
    }

    /// The secrets of the person, one row for every one that is in the store.
    fn the_secret_settings(secrets: &[(String, bool)]) -> Vec<Setting> {
        let mut settings = Vec::new();
        // The secrets of the person are on the same page, in their own kind.
        //
        // There is one row for every secret that is in the store, and one row
        // for writing a new one. The value of a secret is never in the row: the
        // box shows dots, and the name of the secret is what is written.
        for (name, is_set) in secrets {
            if matches!(
                name.as_str(),
                crate::agent::DEEPSEEK_KEY
                    | crate::agent::MINIMAX_KEY
                    | crate::agent::KIMI_KEY
                    | crate::agent::QWEN_KEY
            ) {
                continue;
            }
            settings.push(Setting {
                id: SECRETS.to_owned(),
                title: "机密".to_owned(),
                description: "编辑器的机密：值不显示，也不写进设置文件。它用 Windows 的账号加密。"
                    .to_owned(),
                category: "secrets".to_owned(),
                control: Control::Secret {
                    name: name.clone(),
                    is_set: *is_set,
                },
                default: Value::Flag(false),
            });
        }
        settings
    }

    /// The settings the extensions bring, as the page shows them, and what could
    /// not be shown.
    ///
    /// The kind of the setting says how it is changed:
    ///
    /// - `boolean` is a switch;
    /// - `number` and `integer` are numbers;
    /// - `string` is a text;
    /// - a setting with a list of choices is a list of choices, whatever its
    ///   kind is: the person picks one of them.
    ///
    /// A kind the editor cannot change is **said out loud**: the setting is not
    /// put on the page, because a setting that cannot be changed is worse than no
    /// setting at all.
    pub fn extension_settings(settings: &[ExtensionSetting]) -> (Vec<Setting>, Vec<String>) {
        let mut page = Vec::new();
        let mut refusals = Vec::new();
        for setting in settings {
            let default = the_default_of(setting);
            let Some(control) = the_control_of(setting, &default) else {
                refusals.push(format!(
                    "扩展 {} 的设置 {} 的种类是 {}，编辑器还改不了",
                    setting.extension, setting.name, setting.kind
                ));
                continue;
            };
            page.push(Setting {
                id: setting.name.clone(),
                title: setting.name.clone(),
                description: setting
                    .description
                    .clone()
                    .unwrap_or_else(|| format!("扩展 {} 带来的设置。", setting.extension)),
                category: EXTENSIONS.to_owned(),
                control,
                default,
            });
        }
        (page, refusals)
    }

    /// The value a setting of an extension has when nothing says otherwise.
    ///
    /// The extension says what it is; when it says nothing, the kind says what it
    /// is: a switch is off, a number is zero, a text is empty.
    fn the_default_of(setting: &ExtensionSetting) -> Value {
        match setting.default.as_ref() {
            Some(serde_json::Value::Bool(flag)) => Value::Flag(*flag),
            Some(serde_json::Value::Number(number)) => {
                Value::Number(number.as_f64().unwrap_or_default())
            }
            Some(serde_json::Value::String(text)) => Value::Text(text.clone()),
            _ => match setting.kind.as_str() {
                "boolean" => Value::Flag(false),
                "number" | "integer" => Value::Number(0.0),
                _ => Value::Text(String::new()),
            },
        }
    }

    /// The control that changes a setting of an extension.
    ///
    /// A number of an extension has no bounds that the editor knows: the bounds
    /// are wide, so that the arrow keys do not stop at a number the setting may
    /// well want.
    fn the_control_of(setting: &ExtensionSetting, default: &Value) -> Option<Control> {
        if !setting.choices.is_empty() {
            let options: Vec<Choice> = setting
                .choices
                .iter()
                .filter_map(|choice| choice.as_str())
                .map(str::to_owned)
                .map(|value| Choice {
                    title: value.clone(),
                    value,
                })
                .collect();
            if options.is_empty() {
                return None;
            }
            let value = match default {
                Value::Text(text) if options.iter().any(|choice| choice.value == *text) => {
                    text.clone()
                }
                _ => options[0].value.clone(),
            };
            return Some(Control::Choice { value, options });
        }
        match (setting.kind.as_str(), default) {
            ("boolean", Value::Flag(flag)) => Some(Control::Toggle { value: *flag }),
            ("number" | "integer", Value::Number(number)) => Some(Control::Number {
                value: *number,
                min: -1_000_000.0,
                max: 1_000_000.0,
                step: 1.0,
            }),
            ("string", Value::Text(text)) => Some(Control::Text {
                value: text.clone(),
            }),
            _ => None,
        }
    }

    /// The list of choices that is open, and the one that is picked in it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Open {
        /// Which of the settings that are shown has its list open.
        pub setting: usize,
        /// Which of the choices is picked.
        pub choice: usize,
    }

    /// The page of the settings.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Page {
        /// The settings the editor has.
        settings: Vec<Setting>,
        /// The text that is written in the search box.
        search: RenameBox,
        /// The kind of settings that are shown. `None` means all of them.
        category: Option<usize>,
        /// Which of the settings that are shown is picked.
        selected: usize,
        /// The list of choices that is open, when one is open.
        open: Option<Open>,
        /// Where the changes go.
        scope: Scope,
        /// The setting whose box is being written in.
        editing: Option<usize>,
        /// The text that is written in the box of the setting.
        box_: RenameBox,
        /// The language used by labels owned by the settings page.
        locale: Locale,
        /// Persistence errors shown next to the control that caused them.
        errors: std::collections::BTreeMap<String, String>,
        /// Last values known to have been accepted by their backing scope.
        committed: std::collections::BTreeMap<String, Value>,
    }

    impl Page {
        /// The page, with the settings the editor has.
        #[cfg(test)]
        pub fn new(settings: Vec<Setting>) -> Self {
            Self::new_localized(settings, &Translator::new(Locale::ZhCn))
        }

        /// The page, with its built-in labels translated for the interface.
        pub fn new_localized(mut settings: Vec<Setting>, translator: &Translator) -> Self {
            localize_catalog(&mut settings, translator);
            let committed = settings
                .iter()
                .map(|setting| (setting.id.clone(), setting.control.value()))
                .collect();
            Page {
                settings,
                search: RenameBox::message(translator.t("settings.search_placeholder")),
                category: None,
                selected: 0,
                open: None,
                scope: Scope::User,
                editing: None,
                box_: RenameBox::message(translator.t("settings.title")),
                locale: translator.locale(),
                errors: std::collections::BTreeMap::new(),
                committed,
            }
        }

        /// The settings the editor has.
        pub fn settings(&self) -> &[Setting] {
            &self.settings
        }

        /// The setting with this name.
        pub fn setting(&self, id: &str) -> Option<&Setting> {
            self.settings.iter().find(|setting| setting.id == id)
        }

        pub fn set_error(&mut self, id: &str, error: Option<String>) {
            if let Some(error) = error {
                self.errors.insert(id.to_owned(), error);
            } else {
                self.errors.remove(id);
            }
        }

        pub fn error(&self, id: &str) -> Option<&str> {
            self.errors.get(id).map(String::as_str)
        }

        /// The kinds of settings that are shown, and the titles of them.
        ///
        /// A kind that has no settings is not in the list.
        pub fn categories(&self) -> Vec<(String, String)> {
            let mut titles = Vec::new();
            for setting in &self.settings {
                let title = category_title(self.locale, &setting.category);
                if !titles.iter().any(|(_, name)| *name == title) {
                    titles.push((setting.category.clone(), title));
                }
            }
            titles
        }

        fn text(&self, key: &str) -> String {
            Translator::new(self.locale).t(key).to_owned()
        }

        /// The kind of settings that is shown.
        pub fn category(&self) -> Option<usize> {
            self.category
        }

        /// Shows one kind of settings, or all of them.
        pub fn pick_category(&mut self, index: Option<usize>) {
            self.category = index;
            self.selected = 0;
            self.open = None;
        }

        /// Where the changes go.
        pub fn scope(&self) -> Scope {
            self.scope
        }

        /// Says where the changes go.
        pub fn set_scope(&mut self, scope: Scope) {
            self.scope = scope;
        }

        /// The text that is written in the search box.
        pub fn search(&self) -> &str {
            self.search.text()
        }

        /// Writes a letter in the search box.
        ///
        /// The list follows the text: the settings that are shown are the ones
        /// whose name, description or setting name holds the text.
        pub fn type_text(&mut self, text: &str) {
            self.search.type_text(text);
            self.selected = 0;
            self.open = None;
        }

        /// Takes a letter back out of the search box.
        pub fn backspace(&mut self) {
            self.search.backspace();
            self.selected = 0;
            self.open = None;
        }

        /// Empties the search box.
        pub fn clear_search(&mut self) {
            self.search.set_text("");
            self.selected = 0;
            self.open = None;
        }

        /// The settings that are shown, as places in the list of the settings.
        pub fn visible(&self) -> Vec<usize> {
            let needle = self.search.text().trim().to_lowercase();
            let categories = self.categories();
            let category = self
                .category
                .and_then(|index| categories.get(index))
                .map(|(id, _)| id.as_str());
            self.settings
                .iter()
                .enumerate()
                .filter(|(_, setting)| self.belongs(setting, &needle, category))
                .map(|(index, _)| index)
                .collect()
        }

        /// Whether a setting is one of the ones that are shown.
        fn belongs(&self, setting: &Setting, needle: &str, category: Option<&str>) -> bool {
            if self.scope != Scope::User && crate::agent::is_endpoint_setting(&setting.id) {
                return false;
            }
            if let Some(category) = category
                && setting.category != category
            {
                return false;
            }
            let provider = self
                .setting(crate::agent::PROVIDER)
                .and_then(|setting| match &setting.control {
                    Control::Choice { value, .. } => Some(value.as_str()),
                    _ => None,
                })
                .unwrap_or("deepseek");
            let key_for_provider = match provider {
                "minimax-cn" => crate::agent::MINIMAX_KEY,
                "kimi" => crate::agent::KIMI_KEY,
                "qwen" => crate::agent::QWEN_KEY,
                _ => crate::agent::DEEPSEEK_KEY,
            };
            if matches!(
                setting.id.as_str(),
                crate::agent::DEEPSEEK_KEY
                    | crate::agent::MINIMAX_KEY
                    | crate::agent::KIMI_KEY
                    | crate::agent::QWEN_KEY
            ) && setting.id != key_for_provider
            {
                return false;
            }
            if needle.is_empty() {
                return true;
            }
            if needle == "@modified" {
                return setting.is_changed();
            }
            if let Some(extension) = needle.strip_prefix("@ext:") {
                return setting.category == "extensions"
                    && (extension.is_empty() || setting.id.to_lowercase().contains(extension));
            }
            let choice_matches = match &setting.control {
                Control::Choice { options, .. } => options.iter().any(|option| {
                    option.title.to_lowercase().contains(needle)
                        || option.value.to_lowercase().contains(needle)
                }),
                _ => false,
            };
            setting.title.to_lowercase().contains(needle)
                || setting.id.to_lowercase().contains(needle)
                || setting.description.to_lowercase().contains(needle)
                || choice_matches
        }

        /// The setting that is picked.
        pub fn selected_setting(&self) -> Option<&Setting> {
            let visible = self.visible();
            let index = visible.get(self.selected)?;
            self.settings.get(*index)
        }

        /// The place of the setting that is picked, in the list of the settings.
        pub fn selected_index(&self) -> Option<usize> {
            let visible = self.visible();
            visible.get(self.selected).copied()
        }

        /// The row a setting is in, in the list that is shown.
        pub fn row_of(&self, setting: usize) -> Option<usize> {
            self.visible().iter().position(|index| *index == setting)
        }

        /// Moves the pick up or down.
        pub fn move_selection(&mut self, delta: isize) {
            let count = self.visible().len() as isize;
            if count == 0 {
                self.selected = 0;
                return;
            }
            let next = self.selected as isize + delta;
            self.selected = next.clamp(0, count - 1) as usize;
        }

        /// Puts the pick on the row that is named.
        pub fn select(&mut self, row: usize) {
            let count = self.visible().len();
            if count == 0 {
                self.selected = 0;
                return;
            }
            self.selected = row.min(count - 1);
        }

        /// The list of choices that is open, when one is open.
        pub fn open(&self) -> Option<Open> {
            self.open
        }

        /// Opens the list of choices of the setting that is picked.
        ///
        /// Returns whether a list is open now: a setting that is not a list of
        /// choices has no list to open.
        pub fn open_choices(&mut self) -> bool {
            let Some(index) = self.selected_index() else {
                return false;
            };
            let Some(setting) = self.settings.get(index) else {
                return false;
            };
            let Control::Choice { value, options } = &setting.control else {
                return false;
            };
            let choice = options
                .iter()
                .position(|option| option.value == *value)
                .unwrap_or(0);
            self.open = Some(Open {
                setting: index,
                choice,
            });
            true
        }

        /// Closes the list of choices.
        pub fn close_choices(&mut self) {
            self.open = None;
        }

        /// Moves the pick in the list of choices.
        pub fn move_in_choices(&mut self, delta: isize) {
            let Some(open) = self.open else {
                return;
            };
            let Some(setting) = self.settings.get(open.setting) else {
                return;
            };
            let Control::Choice { options, .. } = &setting.control else {
                return;
            };
            if options.is_empty() {
                return;
            }
            let count = options.len() as isize;
            let next = open.choice as isize + delta;
            self.open = Some(Open {
                setting: open.setting,
                choice: next.clamp(0, count - 1) as usize,
            });
        }

        /// Takes the choice that is picked.
        ///
        /// Returns the setting that changed and the value it has now.
        pub fn pick_choice(&mut self) -> Option<(String, Value)> {
            let open = self.open?;
            let id = self.settings.get(open.setting)?.id.clone();
            let Control::Choice { options, .. } = &self.settings.get(open.setting)?.control else {
                return None;
            };
            let value = options.get(open.choice)?.value.clone();
            self.open = None;
            let setting = self.settings.get_mut(open.setting)?;
            if !setting.control.set(&Value::Text(value.clone())) {
                return None;
            }
            Some((id, Value::Text(value)))
        }

        /// Flips the switch of the setting that is picked.
        pub fn toggle_selected(&mut self) -> Option<(String, Value)> {
            let index = self.selected_index()?;
            let setting = self.settings.get_mut(index)?;
            let Control::Toggle { value } = &mut setting.control else {
                return None;
            };
            *value = !*value;
            Some((setting.id.clone(), Value::Flag(*value)))
        }

        /// Makes the number of the setting that is picked bigger or smaller.
        pub fn change_number(&mut self, delta: isize) -> Option<(String, Value)> {
            let index = self.selected_index()?;
            let setting = self.settings.get_mut(index)?;
            let Control::Number {
                value,
                min,
                max,
                step,
            } = &mut setting.control
            else {
                return None;
            };
            let next = *value + *step * delta as f64;
            if next < *min || next > *max {
                return None;
            }
            *value = next;
            Some((setting.id.clone(), Value::Number(*value)))
        }

        /// Puts a value into a setting.
        ///
        /// This is how the values that are in the files reach the page.
        pub fn set_value(&mut self, id: &str, value: &Value) -> bool {
            let Some(index) = self.settings.iter().position(|setting| setting.id == id) else {
                return false;
            };
            let Some(setting) = self.settings.get_mut(index) else {
                return false;
            };
            setting.control.set(value)
        }

        /// Restores one control to the catalog value it had before a scope
        /// file overrode it.
        pub fn reset_value(&mut self, id: &str) -> bool {
            let Some(setting) = self.settings.iter_mut().find(|setting| setting.id == id) else {
                return false;
            };
            let value = self
                .committed
                .get(id)
                .cloned()
                .unwrap_or_else(|| setting.default.clone());
            setting.control.set(&value)
        }

        pub fn mark_saved(&mut self, id: &str) {
            if let Some(setting) = self.settings.iter().find(|setting| setting.id == id) {
                self.committed
                    .insert(id.to_owned(), setting.control.value());
            }
        }

        /// The value of a setting.
        pub fn value_of(&self, id: &str) -> Option<Value> {
            self.setting(id).map(|setting| setting.control.value())
        }

        /// Starts to write in the box of the setting that is picked.
        ///
        /// Only a setting that is a box of text can be written in: a switch is
        /// flipped and a list of choices is picked, and neither of them is
        /// written.
        ///
        /// Returns whether the writing started.
        pub fn begin_editing(&mut self) -> bool {
            let Some(index) = self.selected_index() else {
                return false;
            };
            let Some(setting) = self.settings.get(index) else {
                return false;
            };
            // A secret is written in a box too, but the box starts **empty**:
            // the value that is already there is never shown, not even to the
            // editor itself while the person is looking at the page.
            match &setting.control {
                Control::Text { value } => {
                    self.box_ = RenameBox::message("设置");
                    self.box_.set_text(value);
                }
                Control::Number { value, .. } => {
                    self.box_ = RenameBox::message("数字");
                    self.box_.set_text(&value.to_string());
                }
                Control::Secret { .. } => {
                    self.box_ = RenameBox::message("机密");
                    self.box_.set_text("");
                }
                _ => return false,
            }
            self.editing = Some(index);
            true
        }

        /// Whether a box is being written in.
        pub fn is_editing(&self) -> bool {
            self.editing.is_some()
        }

        /// Whether the control in this visible row is the one being edited.
        pub fn is_editing_row(&self, row: usize) -> bool {
            self.editing
                .is_some_and(|editing| self.visible().get(row) == Some(&editing))
        }

        /// The setting whose box is being written in.
        pub fn the_setting_being_written(&self) -> Option<&Setting> {
            let index = self.editing?;
            self.settings.get(index)
        }

        /// The text that is written in the box of the setting.
        pub fn the_text_being_written(&self) -> &str {
            self.box_.text()
        }

        /// Writes a letter in the box of the setting.
        pub fn type_in_the_box(&mut self, text: &str) {
            if self.editing.is_none() {
                return;
            }
            self.box_.type_text(text);
        }

        /// Takes a letter back out of the box of the setting.
        pub fn backspace_in_the_box(&mut self) {
            if self.editing.is_none() {
                return;
            }
            self.box_.backspace();
        }

        /// Removes the character after the caret in the setting field.
        pub fn delete_in_the_box(&mut self) {
            if self.editing.is_some() {
                self.box_.delete();
            }
        }

        /// Moves the setting field's caret without leaving edit mode.
        pub fn move_in_the_box(&mut self, direction: mobius_ui::action::Direction) {
            if self.editing.is_none() {
                return;
            }
            match direction {
                mobius_ui::action::Direction::Left => self.box_.left(),
                mobius_ui::action::Direction::Right => self.box_.right(),
                mobius_ui::action::Direction::Start => self.box_.home(),
                mobius_ui::action::Direction::End => self.box_.end(),
                _ => {}
            }
        }

        /// Keeps what is written in the box of the setting.
        ///
        /// Returns the setting that changed and the value it has now.
        pub fn keep_what_is_written(&mut self) -> Option<(String, Value)> {
            let index = self.editing?;
            let text = self.box_.text().to_owned();
            self.editing = None;
            let setting = self.settings.get_mut(index)?;
            let value = match &setting.control {
                Control::Number { .. } => Value::Number(text.trim().parse().ok()?),
                _ => Value::Text(text),
            };
            if !setting.control.set(&value) {
                return None;
            }
            Some((setting.id.clone(), value))
        }

        /// Keeps what is written in the box of a **secret**.
        ///
        /// The value of a secret is not a value the page can hold: it goes into
        /// the store of the secrets, and the page only learns whether there is
        /// one. So the text is given back as it is, and the page is told that
        /// the secret now has a value.
        pub fn keep_what_is_written_in_a_secret(&mut self) -> Option<(String, String)> {
            let index = self.editing?;
            let text = self.box_.text().to_owned();
            // The setting has to **be** a secret: a box that is not one is left
            // alone, and the writing is not finished yet. The flag is only put
            // down when the setting really is a secret.
            let setting = self.settings.get(index)?;
            if !matches!(setting.control, Control::Secret { .. }) {
                return None;
            }
            self.editing = None;
            let setting = self.settings.get_mut(index)?;
            let Control::Secret { name, is_set } = &mut setting.control else {
                return None;
            };
            let name = name.clone();
            *is_set = !text.is_empty();
            Some((name, text))
        }

        /// Throws away what is written in the box of the setting.
        pub fn cancel_the_writing(&mut self) {
            self.editing = None;
        }
    }

    /// Where the parts of the page are.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Layout {
        /// The row at the top, with the search box and the scopes.
        pub header: Rect,
        /// The box the letters are written in.
        pub search: Rect,
        /// The strip with the kinds of settings.
        pub tree: Rect,
        /// The list of the settings.
        pub list: Rect,
        /// The scope of the user.
        pub scope_user: Rect,
        /// The scope of the folder.
        pub scope_folder: Rect,
        /// The scope of the workspace.
        pub scope_workspace: Rect,
    }

    /// The height of the row at the top of the page.
    pub const HEADER_HEIGHT: f32 = 44.0;
    /// The width of the strip with the kinds of settings.
    pub const TREE_WIDTH: f32 = 156.0;
    /// The height of one setting in the list.
    pub const ROW_HEIGHT: f32 = 68.0;
    /// The width of the control of a setting.
    pub const CONTROL_WIDTH: f32 = 260.0;
    /// The height of the control of a setting.
    pub const CONTROL_HEIGHT: f32 = 26.0;

    /// Where the parts of the page are, for a page that is drawn in `body`.
    pub fn layout(body: Rect) -> Layout {
        let header = Rect::new(body.origin.x, body.origin.y, body.size.width, HEADER_HEIGHT);
        let search = Rect::new(
            body.origin.x + 24.0,
            body.origin.y + 9.0,
            (body.size.width - 276.0).clamp(1.0, 420.0),
            CONTROL_HEIGHT,
        );
        let scope_width = 72.0;
        let scope_workspace = Rect::new(
            body.max_x() - 24.0 - scope_width,
            body.origin.y + 9.0,
            scope_width,
            CONTROL_HEIGHT,
        );
        // The three scopes stand next to each other, in the order of what wins:
        // the user, the folder, the workspace.
        let scope_folder = Rect::new(
            scope_workspace.origin.x - scope_width,
            scope_workspace.origin.y,
            scope_width,
            CONTROL_HEIGHT,
        );
        let scope_user = Rect::new(
            scope_folder.origin.x - scope_width,
            scope_folder.origin.y,
            scope_width,
            CONTROL_HEIGHT,
        );
        let tree = Rect::new(
            body.origin.x,
            header.max_y(),
            TREE_WIDTH.min(body.size.width * 0.28),
            (body.max_y() - header.max_y()).max(1.0),
        );
        let list = Rect::new(
            tree.max_x(),
            header.max_y(),
            (body.max_x() - tree.max_x()).max(1.0),
            (body.max_y() - header.max_y()).max(1.0),
        );
        Layout {
            header,
            search,
            tree,
            list,
            scope_user,
            scope_folder,
            scope_workspace,
        }
    }

    /// The row of one setting in the list.
    pub fn row_rect(list: Rect, index: usize) -> Rect {
        Rect::new(
            list.origin.x,
            list.origin.y + index as f32 * ROW_HEIGHT,
            list.size.width,
            ROW_HEIGHT,
        )
    }

    /// The control of one setting in the list.
    pub fn control_rect(list: Rect, index: usize) -> Rect {
        let row = row_rect(list, index);
        let width = (row.size.width * 0.40).min(CONTROL_WIDTH);
        Rect::new(
            row.max_x() - 16.0 - width,
            row.origin.y + 5.0,
            width,
            CONTROL_HEIGHT,
        )
    }

    /// What is under the cursor.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Hit {
        /// The box the letters are written in.
        Search,
        /// The scope of the user.
        ScopeUser,
        /// The scope of the folder.
        ScopeFolder,
        /// The scope of the workspace.
        ScopeWorkspace,
        /// A kind of settings in the tree.
        Category(usize),
        /// A setting in the list.
        Setting(usize),
        /// The control of a setting.
        Control(usize),
        /// A choice of the list that is open.
        Choice(usize),
        /// Nothing.
        Nothing,
    }

    /// What is under the cursor.
    pub fn hit(page: &Page, layout: &Layout, point: Point) -> Hit {
        if layout.search.contains(point) {
            return Hit::Search;
        }
        if layout.scope_user.contains(point) {
            return Hit::ScopeUser;
        }
        if layout.scope_folder.contains(point) {
            return Hit::ScopeFolder;
        }
        if layout.scope_workspace.contains(point) {
            return Hit::ScopeWorkspace;
        }
        // The list of choices that is open lies over everything else.
        if let Some(open) = page.open()
            && let Some(select) = choice_select_layout(page, layout, open)
            && let Some(row) = select.row_at([point.x, point.y], 0.0)
        {
            return Hit::Choice(row);
        }
        if layout.tree.contains(point) {
            let index = ((point.y - layout.tree.origin.y) / 24.0) as usize;
            let categories = page.categories();
            if index < categories.len() {
                return Hit::Category(index);
            }
            return Hit::Nothing;
        }
        if layout.list.contains(point) {
            let index = ((point.y - layout.list.origin.y) / ROW_HEIGHT) as usize;
            let visible = page.visible();
            if index >= visible.len() {
                return Hit::Nothing;
            }
            if control_rect(layout.list, index).contains(point) {
                return Hit::Control(index);
            }
            return Hit::Setting(index);
        }
        Hit::Nothing
    }

    /// The height of one choice of the list that is open.
    const CHOICE_HEIGHT: f32 = 30.0;

    fn choice_select_layout(
        page: &Page,
        layout: &Layout,
        open: Open,
    ) -> Option<mobius_ui::select::SelectLayout> {
        let row = page.row_of(open.setting)?;
        let control = control_rect(layout.list, row);
        let setting = page.settings().get(open.setting)?;
        let Control::Choice { options, .. } = &setting.control else {
            return None;
        };
        Some(mobius_ui::select::SelectLayout::new(
            [
                control.origin.x,
                control.origin.y,
                control.size.width,
                control.size.height,
            ],
            [
                layout.list.origin.x,
                layout.list.origin.y,
                layout.list.size.width,
                layout.list.size.height,
            ],
            options.len() as f32 * CHOICE_HEIGHT,
            CHOICE_HEIGHT,
            options.len(),
        ))
    }

    /// Where the list of choices is drawn.
    fn choice_rect(page: &Page, layout: &Layout, open: Open) -> Option<Rect> {
        let select = choice_select_layout(page, layout, open)?;
        let [x, y, width, height] = select.popup_bounds();
        Some(Rect::new(x, y, width, height))
    }

    /// The colors the page is drawn with.
    ///
    /// The colors come from the theme that is in force, so that the page looks
    /// the way the editor looks.
    struct Colors {
        background: Color,
        tree: Color,
        foreground: Color,
        description: Color,
        input: Color,
        widget: Color,
        border: Color,
        placeholder: Color,
        picked: Color,
        picked_foreground: Color,
        row: Color,
        accent: Color,
        error: Color,
    }

    fn colors(theme: &crate::theme::Palette) -> Colors {
        let window = &theme.window;
        Colors {
            background: window.editor_background,
            tree: window.side_bar_background,
            foreground: window.foreground,
            description: window.description_foreground,
            input: window.input_background,
            widget: window.widget_background,
            border: window.input_border,
            placeholder: window.input_placeholder_foreground,
            picked: window.list_active_selection_background,
            picked_foreground: window.list_active_selection_foreground,
            row: window.list_inactive_selection_background,
            accent: window.focus_border,
            error: window.error_foreground,
        }
    }

    /// Draws the page of the settings.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        body: Rect,
        page: &Page,
        measurer: &mut dyn TextMeasurer,
        theme: &crate::theme::Palette,
    ) {
        let layout = layout(body);
        let colors = colors(theme);
        scene.push_quad(body, colors.background, viewport);

        draw_header(scene, viewport, &layout, page, &colors, measurer);
        draw_tree(scene, viewport, &layout, page, &colors, measurer);
        draw_list(scene, viewport, &layout, page, &colors, measurer);
        draw_choices(scene, viewport, &layout, page, &colors);
    }

    /// Draws the list of choices that is open.
    ///
    /// The list lies over the settings: it is open on top of them, the way a menu
    /// is.
    fn draw_choices(
        scene: &mut FrameScene,
        viewport: Rect,
        layout: &Layout,
        page: &Page,
        colors: &Colors,
    ) {
        let Some(open) = page.open() else {
            return;
        };
        let Some(rect) = choice_rect(page, layout, open) else {
            return;
        };
        let Some(setting) = page.settings().get(open.setting) else {
            return;
        };
        let Control::Choice { options, value } = &setting.control else {
            return;
        };
        // A small layered shadow separates the popup from the settings rows
        // beneath it without introducing a renderer-specific effect.
        scene.push_overlay_quad(
            Rect::new(
                rect.origin.x - 3.0,
                rect.origin.y + 3.0,
                rect.size.width + 6.0,
                rect.size.height + 4.0,
            ),
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.18,
            },
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(
                rect.origin.x - 1.0,
                rect.origin.y + 1.0,
                rect.size.width + 2.0,
                rect.size.height + 1.0,
            ),
            Color {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.32,
            },
            viewport,
        );
        scene.push_overlay_quad(rect, colors.widget, viewport);
        overlay_stroke(scene, viewport, rect, colors.accent);
        for (index, option) in options.iter().enumerate() {
            let y = rect.origin.y + index as f32 * CHOICE_HEIGHT;
            if index == open.choice {
                scene.push_overlay_quad(
                    Rect::new(
                        rect.origin.x + 2.0,
                        y + 2.0,
                        rect.size.width - 4.0,
                        CHOICE_HEIGHT - 4.0,
                    ),
                    colors.picked,
                    viewport,
                );
            }
            let selected = option.value == *value;
            if selected {
                icons::draw_overlay(
                    scene,
                    viewport,
                    Rect::new(rect.origin.x + 8.0, y + 8.0, 14.0, 14.0),
                    Icon::Check,
                    if index == open.choice {
                        colors.picked_foreground
                    } else {
                        colors.accent
                    },
                );
            }
            let text_left = rect.origin.x + 30.0;
            scene.push_overlay_text(
                option.title.clone(),
                Rect::new(
                    text_left,
                    y + 6.0,
                    (rect.max_x() - text_left - 10.0).max(20.0),
                    CHOICE_HEIGHT - 8.0,
                ),
                TextStyle {
                    clip: rect,
                    color: if index == open.choice {
                        colors.picked_foreground
                    } else {
                        colors.foreground
                    },
                    font_size: 13.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    fn overlay_stroke(scene: &mut FrameScene, viewport: Rect, rect: Rect, color: Color) {
        scene.push_overlay_quad(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
            color,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(rect.origin.x, rect.max_y() - 1.0, rect.size.width, 1.0),
            color,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(rect.origin.x, rect.origin.y, 1.0, rect.size.height),
            color,
            viewport,
        );
        scene.push_overlay_quad(
            Rect::new(rect.max_x() - 1.0, rect.origin.y, 1.0, rect.size.height),
            color,
            viewport,
        );
    }

    /// Draws the row at the top: the search box and the scopes.
    fn draw_header(
        scene: &mut FrameScene,
        viewport: Rect,
        layout: &Layout,
        page: &Page,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        // The box the letters are written in.
        scene.push_quad(layout.search, colors.input, viewport);
        stroke(scene, viewport, layout.search, colors.border);
        let icon = Rect::new(
            layout.search.origin.x + 8.0,
            layout.search.origin.y + 6.0,
            14.0,
            14.0,
        );
        icons::draw(scene, viewport, icon, Icon::Search, colors.placeholder);
        let text = page.search();
        let placeholder = page.text("settings.search_placeholder");
        let shown = if text.is_empty() {
            placeholder.as_str()
        } else {
            text
        };
        let color = if text.is_empty() {
            colors.placeholder
        } else {
            colors.foreground
        };
        scene.push_text(
            shown.to_owned(),
            Rect::new(
                layout.search.origin.x + 30.0,
                layout.search.origin.y + 4.0,
                (layout.search.size.width - 36.0).max(1.0),
                CONTROL_HEIGHT,
            ),
            TextStyle {
                clip: layout.search,
                color,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );

        // The scopes: the settings of the person, of the folder, or of the
        // project.
        for (scope, rect) in [
            (Scope::User, layout.scope_user),
            (Scope::Folder, layout.scope_folder),
            (Scope::Workspace, layout.scope_workspace),
        ] {
            let picked = page.scope() == scope;
            let key = match scope {
                Scope::User => "settings.scope.user",
                Scope::Folder => "settings.scope.folder",
                Scope::Workspace => "settings.scope.workspace",
            };
            let title = page.text(key);
            let width = measurer.measure(&title, 13.0).width;
            scene.push_text(
                title.to_owned(),
                Rect::new(
                    rect.origin.x + (rect.size.width - width) / 2.0,
                    rect.origin.y + 4.0,
                    width + 2.0,
                    CONTROL_HEIGHT,
                ),
                TextStyle {
                    clip: viewport,
                    color: if picked {
                        colors.foreground
                    } else {
                        colors.description
                    },
                    font_size: 13.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
            if picked {
                scene.push_quad(
                    Rect::new(rect.origin.x, rect.max_y() - 2.0, rect.size.width, 2.0),
                    colors.accent,
                    viewport,
                );
            }
        }
    }

    /// Draws the strip with the kinds of settings.
    fn draw_tree(
        scene: &mut FrameScene,
        viewport: Rect,
        layout: &Layout,
        page: &Page,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        scene.push_quad(layout.tree, colors.tree, viewport);
        let categories = page.categories();
        for (index, (_, title)) in categories.iter().enumerate() {
            let y = layout.tree.origin.y + index as f32 * 24.0;
            let rect = Rect::new(layout.tree.origin.x, y, layout.tree.size.width, 24.0);
            let picked = page.category() == Some(index);
            if picked {
                scene.push_quad(rect, colors.picked, viewport);
                scene.push_quad(
                    Rect::new(rect.origin.x, rect.origin.y, 2.0, rect.size.height),
                    colors.accent,
                    viewport,
                );
            }
            let width = measurer.measure(title, 13.0).width;
            scene.push_text(
                (*title).to_owned(),
                Rect::new(rect.origin.x + 16.0, rect.origin.y + 3.0, width + 2.0, 20.0),
                TextStyle {
                    clip: viewport,
                    color: if picked {
                        colors.picked_foreground
                    } else {
                        colors.description
                    },
                    font_size: 13.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// Draws the list of the settings.
    fn draw_list(
        scene: &mut FrameScene,
        viewport: Rect,
        layout: &Layout,
        page: &Page,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        let visible = page.visible();
        for (row, index) in visible.iter().enumerate() {
            let Some(setting) = page.settings().get(*index) else {
                continue;
            };
            let rect = row_rect(layout.list, row);
            let control = control_rect(layout.list, row);
            let text_left = rect.origin.x + 16.0;
            let title_width = (control.origin.x - text_left - 12.0).max(1.0);
            let detail_width = (rect.size.width - 32.0).max(1.0);
            if rect.origin.y > layout.list.max_y() {
                break;
            }
            let picked = page.selected_index() == Some(*index);
            if picked {
                scene.push_quad(
                    Rect::new(
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ),
                    colors.row,
                    viewport,
                );
            }
            // A setting that is not the one it has by default says so with a
            // blue bar on its left, the way VS Code says it.
            if setting.is_changed() {
                scene.push_quad(
                    Rect::new(
                        rect.origin.x,
                        rect.origin.y + 6.0,
                        2.0,
                        rect.size.height - 12.0,
                    ),
                    colors.accent,
                    viewport,
                );
            }
            let title = Rect::new(text_left, rect.origin.y + 8.0, title_width, 20.0);
            scene.push_text(
                setting.title.to_owned(),
                title,
                TextStyle {
                    clip: title,
                    color: colors.foreground,
                    font_size: 13.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
            scene.push_text(
                setting.description.to_owned(),
                Rect::new(text_left, control.max_y() + 2.0, detail_width, 16.0),
                TextStyle {
                    clip: viewport,
                    color: colors.description,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
            let error = page.error(&setting.id);
            scene.push_text(
                error.unwrap_or(&setting.id).to_owned(),
                Rect::new(text_left, rect.origin.y + 50.0, detail_width, 16.0),
                TextStyle {
                    clip: viewport,
                    color: if error.is_some() {
                        colors.error
                    } else {
                        colors.description
                    },
                    font_size: 11.0,
                    line_height: 14.0,
                    family: TextFamily::SansSerif,
                },
            );
            // The text that is written in the box of the setting is the text of
            // the setting when its box is the one that is being written in.
            let written = if page
                .the_setting_being_written()
                .is_some_and(|edited| edited.id == setting.id)
            {
                Some(page.the_text_being_written())
            } else {
                None
            };
            draw_control(
                scene,
                viewport,
                control,
                &setting.control,
                written,
                page,
                colors,
                measurer,
            );
        }
    }

    /// Draws the control of a setting.
    #[allow(clippy::too_many_arguments)]
    fn draw_control(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        control: &Control,
        written: Option<&str>,
        page: &Page,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        match control {
            Control::Toggle { value } => {
                draw_toggle(scene, viewport, rect, value, colors);
            }
            Control::Number { value, .. } => {
                draw_number(scene, viewport, rect, value, colors, measurer);
            }
            Control::Choice { options, value } => {
                draw_choice(scene, viewport, rect, options, value, colors);
            }
            Control::Text { value } => {
                draw_text(
                    scene, viewport, rect, value, written, page, colors, measurer,
                );
            }
            Control::Secret { name, is_set } => {
                draw_secret(
                    scene, viewport, rect, name, is_set, written, colors, measurer,
                );
            }
        }
    }

    /// Draws the control that is a switch that is on or off.
    fn draw_toggle(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        value: &bool,
        colors: &Colors,
    ) {
        let box_rect = Rect::new(rect.max_x() - 16.0, rect.origin.y + 5.0, 16.0, 16.0);
        scene.push_quad(box_rect, colors.input, viewport);
        stroke(scene, viewport, box_rect, colors.border);
        if *value {
            scene.push_quad(box_rect, colors.accent, viewport);
            crate::icons::draw(
                scene,
                viewport,
                box_rect,
                crate::icons::Icon::Check,
                Color::rgb(1.0, 1.0, 1.0),
            );
        }
    }

    /// Draws the control that is a number that is written in a box.
    fn draw_number(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        value: &f64,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        let text = format!("{}", value.round() as i64);
        let width = measurer.measure(&text, 13.0).width;
        scene.push_quad(rect, colors.input, viewport);
        stroke(scene, viewport, rect, colors.border);
        scene.push_text(
            text,
            Rect::new(
                rect.max_x() - width - 10.0,
                rect.origin.y + 4.0,
                width + 2.0,
                CONTROL_HEIGHT,
            ),
            TextStyle {
                clip: rect,
                color: colors.foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    /// Draws the control that is one of a list of choices.
    fn draw_choice(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        options: &[Choice],
        value: &str,
        colors: &Colors,
    ) {
        let title = options
            .iter()
            .find(|option| option.value == *value)
            .map(|option| option.title.clone())
            .unwrap_or_else(|| value.to_owned());
        scene.push_quad(rect, colors.input, viewport);
        stroke(scene, viewport, rect, colors.border);
        scene.push_text(
            title,
            Rect::new(
                rect.origin.x + 10.0,
                rect.origin.y + 4.0,
                (rect.size.width - 40.0).max(20.0),
                CONTROL_HEIGHT,
            ),
            TextStyle {
                clip: rect,
                color: colors.foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        let chevron = Rect::new(rect.max_x() - 22.0, rect.origin.y + 6.0, 14.0, 14.0);
        icons::draw(
            scene,
            viewport,
            chevron,
            Icon::ChevronDown,
            colors.description,
        );
    }

    /// Draws the control that is a text that is written in a box.
    #[allow(clippy::too_many_arguments)]
    fn draw_text(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        value: &str,
        written: Option<&str>,
        page: &Page,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        // The text that is written is the text of the box when the box is
        // being written in, and the text of the setting otherwise.
        let being_written = written.is_some();
        let text = written.unwrap_or(value);
        scene.push_quad(rect, colors.input, viewport);
        stroke(scene, viewport, rect, colors.border);
        let unset = page.text("settings.unset");
        let shown = if text.is_empty() {
            unset.as_str()
        } else {
            text
        };
        let color = if text.is_empty() {
            colors.placeholder
        } else {
            colors.foreground
        };
        scene.push_text(
            shown.to_owned(),
            Rect::new(
                rect.origin.x + 10.0,
                rect.origin.y + 4.0,
                (rect.size.width - 20.0).max(20.0),
                CONTROL_HEIGHT,
            ),
            TextStyle {
                clip: rect,
                color,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The caret of the box that is being written in: the place the
        // next letter goes.
        if being_written {
            let width = measurer.measure(text, 13.0).width;
            scene.push_quad(
                Rect::new(
                    rect.origin.x + 10.0 + width,
                    rect.origin.y + 6.0,
                    1.0,
                    CONTROL_HEIGHT - 12.0,
                ),
                colors.foreground,
                viewport,
            );
        }
    }

    /// Draws the control that is a secret that is written in a box.
    #[allow(clippy::too_many_arguments)]
    fn draw_secret(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        _name: &str,
        is_set: &bool,
        written: Option<&str>,
        colors: &Colors,
        measurer: &mut dyn TextMeasurer,
    ) {
        // The value of a secret is **not shown**: the box holds dots, or
        // the words «未设置» when there is no value.
        let being_written = written.is_some();
        scene.push_quad(rect, colors.input, viewport);
        stroke(scene, viewport, rect, colors.border);
        let dots = "•".repeat(written.unwrap_or("").chars().count());
        let shown = if being_written {
            // While the value is being written, it is shown as dots: the
            // value must not be on the screen while it is typed.
            dots.clone()
        } else if *is_set {
            "••••••••".to_owned()
        } else {
            "未设置".to_owned()
        };
        let color = if !being_written && !*is_set {
            colors.placeholder
        } else {
            colors.foreground
        };
        scene.push_text(
            shown,
            Rect::new(
                rect.origin.x + 10.0,
                rect.origin.y + 4.0,
                (rect.size.width - 20.0).max(20.0),
                CONTROL_HEIGHT,
            ),
            TextStyle {
                clip: rect,
                color,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The caret of the box that is being written in: the place the
        // next letter goes.
        if being_written {
            let width = measurer.measure(&dots, 13.0).width;
            scene.push_quad(
                Rect::new(
                    rect.origin.x + 10.0 + width,
                    rect.origin.y + 6.0,
                    1.0,
                    CONTROL_HEIGHT - 12.0,
                ),
                colors.foreground,
                viewport,
            );
        }
    }

    /// Draws the border of a box.
    fn stroke(scene: &mut FrameScene, viewport: Rect, rect: Rect, color: Color) {
        let width = 1.0;
        scene.push_quad(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, width),
            color,
            viewport,
        );
        scene.push_quad(
            Rect::new(rect.origin.x, rect.max_y() - width, rect.size.width, width),
            color,
            viewport,
        );
        scene.push_quad(
            Rect::new(rect.origin.x, rect.origin.y, width, rect.size.height),
            color,
            viewport,
        );
        scene.push_quad(
            Rect::new(rect.max_x() - width, rect.origin.y, width, rect.size.height),
            color,
            viewport,
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn values() -> Values {
            Values {
                font_size: 14.0,
                font_family: String::new(),
                max_lines: 50_000,
                max_bytes: 1_000_000,
                trim_trailing_whitespace: false,
                format_on_save: false,
                format_on_type: true,
                tab_size: 4.0,
                insert_spaces: true,
                detect_indentation: true,
                eol: "\n".to_owned(),
                encoding: "auto".to_owned(),
                insert_final_newline: false,
                trim_final_newlines: false,
                color_theme: "Dark 2026".to_owned(),
                auto_save: "off".to_owned(),
                auto_save_delay: 1000.0,
                hot_exit: "onExit".to_owned(),
                telemetry_level: "off".to_owned(),
                large_file_mb: 50.0,
                large_file_lines: 200_000.0,
                large_file_optimizations: true,
                ui_language: "zh-CN".to_owned(),
                completion_url: String::new(),
                completion_model: String::new(),
                embedding_url: String::new(),
                embedding_model: String::new(),
            }
        }

        #[test]
        fn the_catalog_holds_the_settings_the_editor_has() {
            let settings = catalog(&values(), &crate::theme::builtin::registry());
            assert!(settings.iter().any(|setting| setting.id == FONT_SIZE));
            assert!(settings.iter().any(|setting| setting.id == MAX_LINES));
            assert!(settings.iter().any(|setting| setting.id == MAX_BYTES));
            assert!(
                settings
                    .iter()
                    .any(|setting| setting.id == TRIM_TRAILING_WHITESPACE)
            );
            assert!(settings.iter().any(|setting| setting.id == FORMAT_ON_SAVE));
            assert!(settings.iter().any(|setting| setting.id == COLOR_THEME));
            assert!(settings.iter().any(|setting| setting.id == AUTO_SAVE));
            assert!(settings.iter().any(|setting| setting.id == AUTO_SAVE_DELAY));
            assert!(settings.iter().any(|setting| setting.id == HOT_EXIT));
        }

        #[test]
        fn the_automatic_save_is_one_of_the_modes_the_editor_has() {
            let settings = catalog(&values(), &crate::theme::builtin::registry());
            let auto_save = settings
                .iter()
                .find(|setting| setting.id == AUTO_SAVE)
                .expect("the automatic save is in the list");
            let Control::Choice { options, .. } = &auto_save.control else {
                panic!("the automatic save is a list of choices");
            };
            assert_eq!(options.len(), 4);
            assert_eq!(
                options[0].value, "off",
                "nothing is saved by itself by default"
            );
            assert_eq!(
                auto_save.default,
                Value::Text("off".to_owned()),
                "a file is saved by hand until the person says otherwise"
            );
        }

        /// Puts the pick on the setting with this name.
        fn select(page: &mut Page, id: &str) {
            let row = page
                .visible()
                .iter()
                .position(|index| page.settings()[*index].id == id)
                .unwrap_or_else(|| panic!("the setting {id} is not in the list"));
            page.select(row);
        }

        #[test]
        fn the_theme_is_one_of_the_themes_the_editor_has() {
            let settings = catalog(&values(), &crate::theme::builtin::registry());
            let theme = settings
                .iter()
                .find(|setting| setting.id == COLOR_THEME)
                .expect("the theme is in the list");
            let Control::Choice { options, .. } = &theme.control else {
                panic!("the theme is a list of choices");
            };
            assert_eq!(options.len(), 8);
            assert_eq!(
                options[0].value, "Dark 2026",
                "the dark theme of VS Code of 2026 is the one the editor is drawn like"
            );
            assert_eq!(
                options[1].value, "CodeWeaver Dark",
                "the theme of the editor itself is still offered"
            );
            assert_eq!(
                theme.default,
                Value::Text("Dark 2026".to_owned()),
                "the editor is drawn like VS Code when nothing says otherwise"
            );
        }

        #[test]
        fn a_setting_shows_the_value_it_has_now() {
            let settings = catalog(
                &Values {
                    font_size: 18.0,
                    ..values()
                },
                &crate::theme::builtin::registry(),
            );
            let font = settings
                .iter()
                .find(|setting| setting.id == FONT_SIZE)
                .expect("the size is in the list");
            assert_eq!(font.control.value(), Value::Number(18.0));
            assert!(font.is_changed(), "18 is not the usual size");
        }

        #[test]
        fn the_kinds_of_settings_are_the_ones_that_have_settings() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let categories = page.categories();
            assert_eq!(categories.len(), 7);
            assert_eq!(categories[0], ("general".to_owned(), "常规".to_owned()));
            assert_eq!(categories[1], ("text".to_owned(), "文本编辑器".to_owned()));
            assert_eq!(categories[2], ("files".to_owned(), "文件".to_owned()));
            assert_eq!(categories[3], ("telemetry".to_owned(), "遥测".to_owned()));
            assert_eq!(categories[4], ("ai".to_owned(), "AI".to_owned()));
            assert_eq!(
                categories[5],
                ("ai_advanced".to_owned(), "AI 高级设置".to_owned())
            );
            // The limits of the modules of the extensions are of their own kind:
            // they are about the extensions, and not about the editor itself.
            assert_eq!(categories[6], ("extensions".to_owned(), "扩展".to_owned()));
        }

        #[test]
        fn the_limits_of_the_modules_of_the_extensions_are_in_the_settings() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let limits = crate::extension_host::WasmLimits::default();
            let cpu = page.setting(WASM_CPU_BUDGET).expect("the budget is there");
            assert_eq!(cpu.control.value(), Value::Number(limits.cpu_budget as f64));
            assert_eq!(cpu.category, "extensions");
            let memory = page.setting(WASM_MEMORY_MB).expect("the memory is there");
            assert_eq!(
                memory.control.value(),
                Value::Number((limits.memory_bytes / (1024 * 1024)) as f64)
            );
        }

        #[test]
        fn the_endpoints_of_the_models_are_in_the_settings() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            for id in [
                crate::ai_endpoints::COMPLETION_URL,
                crate::ai_endpoints::COMPLETION_MODEL,
                crate::ai_endpoints::EMBEDDING_URL,
                crate::ai_endpoints::EMBEDDING_MODEL,
            ] {
                let setting = page.setting(id).expect("the setting is in the list");
                assert_eq!(setting.category, "ai");
                assert!(
                    matches!(setting.control, Control::Text { .. }),
                    "the endpoint is written in a box"
                );
            }
        }

        #[test]
        fn ai_and_ai_advanced_split_common_and_runtime_settings() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let ai = page
                .categories()
                .iter()
                .position(|(id, _)| id == "ai")
                .unwrap();
            page.pick_category(Some(ai));
            let shown = |page: &Page, id: &str| {
                page.visible()
                    .iter()
                    .any(|&index| page.settings()[index].id == id)
            };
            for id in [crate::agent::PROVIDER, crate::agent::DEEPSEEK_KEY] {
                assert!(shown(&page, id));
            }
            for id in [
                crate::agent::BASE_URL,
                crate::agent::MODEL,
                crate::agent::COMMAND,
                crate::agent::ARGS,
                crate::agent::CWD,
                crate::agent::MINIMAX_KEY,
                crate::agent::KIMI_KEY,
                crate::agent::QWEN_KEY,
            ] {
                assert!(!shown(&page, id));
            }
            let advanced = page
                .categories()
                .iter()
                .position(|(id, _)| id == "ai_advanced")
                .unwrap();
            page.pick_category(Some(advanced));
            for id in [
                crate::agent::BASE_URL,
                crate::agent::MODEL,
                crate::agent::COMMAND,
                crate::agent::ARGS,
                crate::agent::CWD,
            ] {
                assert!(shown(&page, id));
            }
            page.set_scope(Scope::Workspace);
            assert!(!shown(&page, crate::agent::COMMAND));
            assert!(!shown(&page, crate::agent::PROVIDER));
            assert!(!shown(&page, crate::agent::DEEPSEEK_KEY));
            let ai = page
                .categories()
                .iter()
                .position(|(id, _)| id == "ai")
                .unwrap();
            page.pick_category(Some(ai));
            assert!(shown(&page, crate::ai_endpoints::COMPLETION_URL));
        }

        #[test]
        fn the_chat_provider_is_picked_from_the_supported_providers() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let provider = page
                .setting(crate::agent::PROVIDER)
                .expect("the chat provider is in the list");
            let Control::Choice { options, value } = &provider.control else {
                panic!("the chat provider is selected instead of typed");
            };
            assert_eq!(value, "deepseek");
            assert_eq!(
                options
                    .iter()
                    .map(|option| option.value.as_str())
                    .collect::<Vec<_>>(),
                ["deepseek", "minimax-cn", "kimi", "qwen"]
            );
        }

        #[test]
        fn ai_advanced_values_are_picked_from_dropdowns() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            for id in [
                crate::agent::BASE_URL,
                crate::agent::MODEL,
                crate::agent::COMMAND,
                crate::agent::ARGS,
                crate::agent::CWD,
            ] {
                let setting = page.setting(id).expect("the AI setting is in the list");
                let Control::Choice { options, .. } = &setting.control else {
                    panic!("{id} must be selected instead of typed");
                };
                assert!(options.len() > 1, "{id} offers useful choices");
                assert_eq!(options[0].value, "", "{id} can be left unset");
            }
        }

        #[test]
        fn an_api_key_can_be_typed_and_is_returned_only_to_the_secret_store() {
            let mut page = Page::new(catalog_with_secrets(
                &values(),
                &crate::theme::builtin::registry(),
                &[],
            ));
            select(&mut page, crate::agent::DEEPSEEK_KEY);
            assert!(
                page.begin_editing(),
                "the API key field accepts keyboard input"
            );
            page.type_in_the_box("sk-secret-value");
            assert_eq!(page.the_text_being_written(), "sk-secret-value");
            let (name, value) = page
                .keep_what_is_written_in_a_secret()
                .expect("the API key is sent to the secret store");
            assert_eq!(name, crate::agent::DEEPSEEK_KEY);
            assert_eq!(value, "sk-secret-value");
            assert_eq!(
                page.value_of(crate::agent::DEEPSEEK_KEY),
                Some(Value::Flag(true))
            );
        }

        #[test]
        fn what_is_written_in_the_box_of_a_setting_is_kept() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            // The setting that is picked is the one that is written in.
            select(&mut page, crate::ai_endpoints::COMPLETION_URL);
            assert!(page.begin_editing(), "the box of the setting is written in");
            assert!(page.is_editing());
            page.type_in_the_box("http://127.0.0.1:11434");
            assert_eq!(page.the_text_being_written(), "http://127.0.0.1:11434");
            let (id, value) = page.keep_what_is_written().expect("the text is kept");
            assert_eq!(id, crate::ai_endpoints::COMPLETION_URL);
            assert_eq!(value, Value::Text("http://127.0.0.1:11434".to_owned()));
            assert!(!page.is_editing(), "the box is not written in anymore");
            assert_eq!(
                page.value_of(crate::ai_endpoints::COMPLETION_URL),
                Some(Value::Text("http://127.0.0.1:11434".to_owned())),
                "the setting has the text that was written"
            );
        }

        #[test]
        fn a_number_can_be_typed_directly() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, FONT_SIZE);
            assert!(page.begin_editing());
            page.backspace_in_the_box();
            page.backspace_in_the_box();
            page.type_in_the_box("20");
            let (id, value) = page.keep_what_is_written().unwrap();
            assert_eq!(id, FONT_SIZE);
            assert_eq!(value, Value::Number(20.0));
        }

        #[test]
        fn search_matches_modified_settings_and_choice_labels() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            assert!(page.set_value(FONT_SIZE, &Value::Number(18.0)));
            page.type_text("@modified");
            assert!(
                page.visible()
                    .iter()
                    .any(|index| page.settings()[*index].id == FONT_SIZE)
            );
            page.clear_search();
            page.type_text("MiniMax M3");
            assert!(
                page.visible()
                    .iter()
                    .any(|index| page.settings()[*index].id == crate::agent::MODEL)
            );
        }

        #[test]
        fn the_page_knows_when_a_click_stays_in_the_edited_box() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, crate::ai_endpoints::COMPLETION_URL);
            let edited_row = page
                .row_of(
                    page.selected_index()
                        .expect("the selected setting is visible"),
                )
                .expect("the edited setting has a row");
            assert!(page.begin_editing());
            assert!(page.is_editing_row(edited_row));
            assert!(!page.is_editing_row(edited_row + 1));
        }

        #[test]
        fn a_setting_that_is_not_a_box_is_not_written_in() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, COLOR_THEME);
            assert!(!page.begin_editing(), "a list of choices is not written in");
            assert!(!page.is_editing());
        }

        #[test]
        fn writing_in_the_search_box_narrows_the_list_down() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            assert_eq!(page.visible().len(), 36);
            page.type_text("字号");
            let visible = page.visible();
            assert_eq!(visible.len(), 1);
            assert_eq!(page.setting(FONT_SIZE).unwrap().title, "字号");
        }

        #[test]
        fn the_search_looks_at_the_name_of_the_setting_too() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            page.type_text("colorTheme");
            assert_eq!(page.visible().len(), 1);
            assert_eq!(page.setting(COLOR_THEME).unwrap().title, "颜色主题");
        }

        #[test]
        fn a_kind_of_settings_shows_only_the_settings_of_that_kind() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            page.pick_category(Some(0));
            let visible = page.visible();
            assert_eq!(
                visible.len(),
                6,
                "the general settings include the font family"
            );
            assert_eq!(page.setting(COLOR_THEME).unwrap().title, "颜色主题");
            assert_eq!(
                page.setting(TRIM_TRAILING_WHITESPACE).unwrap().title,
                "保存时删除行尾空格"
            );
            assert_eq!(page.setting(FORMAT_ON_SAVE).unwrap().title, "保存时格式化");
            assert_eq!(page.setting(FORMAT_ON_TYPE).unwrap().title, "打完就格式化");
            assert!(
                visible
                    .iter()
                    .all(|index| { page.settings()[*index].category == "general" }),
                "no setting of another kind is shown"
            );
        }

        #[test]
        fn the_pick_stays_inside_the_list() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            page.move_selection(-1);
            assert_eq!(page.selected_index(), Some(0));
            page.move_selection(9);
            assert_eq!(page.selected_index(), Some(9));
        }

        #[test]
        fn a_switch_is_flipped_and_says_what_it_is_now() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, TRIM_TRAILING_WHITESPACE);
            let (id, value) = page.toggle_selected().expect("the switch is flipped");
            assert_eq!(id, TRIM_TRAILING_WHITESPACE);
            assert_eq!(value, Value::Flag(true));
            assert_eq!(
                page.value_of(TRIM_TRAILING_WHITESPACE),
                Some(Value::Flag(true))
            );
        }

        #[test]
        fn a_number_stays_inside_its_range() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, FONT_SIZE);
            assert!(page.change_number(-1).is_some());
            assert_eq!(page.value_of(FONT_SIZE), Some(Value::Number(13.0)));
            for _ in 0..50 {
                page.change_number(-1);
            }
            assert_eq!(page.value_of(FONT_SIZE), Some(Value::Number(8.0)));
            assert!(page.change_number(-1).is_none(), "8 is the smallest");
        }

        #[test]
        fn a_value_that_is_outside_the_range_is_not_taken() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            assert!(!page.set_value(FONT_SIZE, &Value::Number(400.0)));
            assert_eq!(page.value_of(FONT_SIZE), Some(Value::Number(14.0)));
        }

        #[test]
        fn the_list_of_choices_opens_and_the_choice_is_taken() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, COLOR_THEME);
            assert!(page.open_choices(), "the theme is a list of choices");
            page.move_in_choices(1);
            let (id, value) = page.pick_choice().expect("the choice is taken");
            assert_eq!(id, COLOR_THEME);
            assert_eq!(value, Value::Text("CodeWeaver Dark".to_owned()));
        }

        #[test]
        fn a_dropdown_opens_on_its_current_value() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, COLOR_THEME);
            assert!(page.set_value(COLOR_THEME, &Value::Text("CodeWeaver Dark".to_owned())));
            assert!(page.open_choices());
            assert_eq!(page.open().unwrap().choice, 1);
        }

        #[test]
        fn clicking_a_dropdown_row_picks_the_row_under_the_pointer() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, COLOR_THEME);
            assert!(page.open_choices());
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            let popup = choice_rect(&page, &layout, page.open().unwrap()).unwrap();
            let second_row = Point {
                x: popup.origin.x + 20.0,
                y: popup.origin.y + CHOICE_HEIGHT * 1.5,
            };
            assert_eq!(hit(&page, &layout, second_row), Hit::Choice(1));
        }

        #[test]
        fn an_open_dropdown_is_drawn_above_the_settings_text() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, COLOR_THEME);
            assert!(page.open_choices());
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            let registry = crate::theme::builtin::registry();
            let colors = colors(&registry.default_theme().palette);
            let mut scene = FrameScene::default();

            draw_choices(&mut scene, body, &layout, &page, &colors);

            assert!(
                !scene.overlay_quads.is_empty(),
                "the popup covers normal text"
            );
            assert!(
                !scene.overlay_glyph_runs.is_empty(),
                "the popup labels are in the same overlay round"
            );
            assert!(scene.quads.is_empty());
            assert!(scene.glyph_runs.is_empty());
        }

        #[test]
        fn a_setting_that_is_not_a_list_has_no_list_to_open() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            select(&mut page, FONT_SIZE);
            assert!(!page.open_choices());
        }

        #[test]
        fn the_search_box_can_be_emptied() {
            let mut page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            page.type_text("字号");
            page.clear_search();
            assert_eq!(page.visible().len(), 36);
        }

        #[test]
        fn the_page_is_drawn_with_a_search_box_and_a_tree() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            assert!(layout.search.contains(Point { x: 40.0, y: 20.0 }));
            assert!(layout.tree.contains(Point { x: 40.0, y: 100.0 }));
            assert!(layout.list.contains(Point { x: 600.0, y: 100.0 }));
            // The search box is above the tree, not inside it.
            assert!(layout.search.max_y() <= layout.tree.origin.y);
            assert_eq!(
                page.categories().len(),
                7,
                "the tree has the kinds of settings"
            );
        }

        #[test]
        fn clicking_the_tree_picks_a_kind_of_settings() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            let hit = hit(
                &page,
                &layout,
                Point {
                    x: 40.0,
                    y: layout.tree.origin.y + 4.0,
                },
            );
            assert_eq!(hit, Hit::Category(0));
        }

        #[test]
        fn the_three_scopes_stand_next_to_each_other() {
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            // The user is on the left, the workspace on the right, and the
            // folder is between the two.
            assert!(layout.scope_user.max_x() <= layout.scope_folder.origin.x);
            assert!(layout.scope_folder.max_x() <= layout.scope_workspace.origin.x);
            assert!(layout.scope_workspace.max_x() <= body.max_x());
        }

        #[test]
        fn clicking_the_scope_of_the_folder_picks_it() {
            let page = Page::new(catalog(&values(), &crate::theme::builtin::registry()));
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            let middle = Point {
                x: layout.scope_folder.origin.x + layout.scope_folder.size.width / 2.0,
                y: layout.scope_folder.origin.y + layout.scope_folder.size.height / 2.0,
            };
            assert_eq!(hit(&page, &layout, middle), Hit::ScopeFolder);
        }

        #[test]
        fn the_scope_of_the_folder_has_a_name() {
            assert_eq!(Scope::Folder.title(), "文件夹");
            assert_eq!(Scope::User.title(), "用户");
            assert_eq!(Scope::Workspace.title(), "工作区");
        }
        #[test]
        fn the_settings_of_the_extensions_are_on_the_page() {
            let settings = vec![
                ExtensionSetting {
                    name: "one.check".to_owned(),
                    kind: "boolean".to_owned(),
                    default: Some(serde_json::Value::Bool(true)),
                    description: Some("要不要检查".to_owned()),
                    choices: Vec::new(),
                    extension: "One".to_owned(),
                },
                ExtensionSetting {
                    name: "one.mode".to_owned(),
                    kind: "string".to_owned(),
                    default: Some(serde_json::Value::String("fast".to_owned())),
                    description: None,
                    choices: vec![serde_json::Value::String("fast".to_owned())],
                    extension: "One".to_owned(),
                },
            ];
            let (page, refusals) = extension_settings(&settings);
            assert!(refusals.is_empty(), "got {refusals:?}");
            assert_eq!(page.len(), 2);
            assert_eq!(page[0].id, "one.check");
            assert_eq!(page[0].category, EXTENSIONS);
            assert_eq!(page[0].control.value(), Value::Flag(true));
            assert_eq!(page[1].control.value(), Value::Text("fast".to_owned()));
        }

        #[test]
        fn a_setting_the_editor_cannot_change_is_said_out_loud() {
            let settings = vec![ExtensionSetting {
                name: "one.list".to_owned(),
                kind: "array".to_owned(),
                default: None,
                description: None,
                choices: Vec::new(),
                extension: "One".to_owned(),
            }];
            let (page, refusals) = extension_settings(&settings);
            assert!(page.is_empty(), "the setting is not on the page");
            assert_eq!(refusals.len(), 1);
            assert!(
                refusals[0].contains("one.list"),
                "the setting that cannot be changed is named: {refusals:?}"
            );
        }
    }
}

pub(crate) mod shortcuts {
    //! The keys of the commands, and the page that shows them.
    //!
    //! The page is the way **VS Code** shows the keys of the commands: a search
    //! box at the top, and a list of the commands with the key each of them has.
    //! The key of a command is changed on the page: the person clicks the key,
    //! presses the new one, and the command has it from then on.
    //!
    //! The keys are not part of the settings of the editor. A setting says how
    //! the editor looks; a key says how it is driven. VS Code keeps them apart
    //! too — the keys live in `keybindings.json`, the settings in
    //! `settings.json` — and so does this editor.

    use mobius_render::{Color, FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::TextMeasurer;

    use crate::icons::{self, Icon};
    use crate::rename::RenameBox;

    /// One command of the list.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Row {
        /// The id of the command.
        pub command: String,
        /// The name of the command, for the person.
        pub title: String,
        /// The group the command is in.
        pub category: String,
        /// The key it has now, the way a person reads it.
        pub key: String,
    }

    /// The height of the row at the top of the page.
    pub const HEADER_HEIGHT: f32 = 44.0;
    /// The height of one command of the list.
    pub const ROW_HEIGHT: f32 = 30.0;
    /// The width of the chip that holds the key.
    pub const CHIP_WIDTH: f32 = 220.0;
    /// The height of the chip that holds the key.
    pub const CHIP_HEIGHT: f32 = 24.0;

    /// The page of the keys.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct Page {
        /// Every command of the editor.
        rows: Vec<Row>,
        /// The text that is written in the search box.
        search: RenameBox,
        /// The commands that are shown now, as places in `rows`.
        shown: Vec<usize>,
        /// Which of the shown commands is picked.
        selected: usize,
        /// Whether the page is waiting for the key that is to be given.
        recording: bool,
    }

    impl Page {
        /// The page, with the commands of the editor.
        pub fn new(rows: Vec<Row>) -> Self {
            let shown = (0..rows.len()).collect();
            Page {
                rows,
                search: RenameBox::message("搜索键位"),
                shown,
                selected: 0,
                recording: false,
            }
        }

        /// The commands that are shown now.
        pub fn rows(&self) -> Vec<&Row> {
            self.shown
                .iter()
                .filter_map(|index| self.rows.get(*index))
                .collect()
        }

        /// The command that is picked.
        pub fn selected(&self) -> Option<&Row> {
            let index = self.shown.get(self.selected)?;
            self.rows.get(*index)
        }

        /// The place of the command that is picked, in the list that is shown.
        pub fn selected_index(&self) -> usize {
            self.selected
        }

        /// The text that is written in the search box.
        pub fn search(&self) -> &str {
            self.search.text()
        }

        /// Writes a letter in the search box.
        pub fn type_text(&mut self, text: &str) {
            self.search.type_text(text);
            self.filter();
        }

        /// Takes a letter back out of the search box.
        pub fn backspace(&mut self) {
            self.search.backspace();
            self.filter();
        }

        /// Empties the search box.
        pub fn clear_search(&mut self) {
            self.search.set_text("");
            self.filter();
        }

        /// Keeps the commands that hold what is written.
        ///
        /// The name of the command, its group and its id are all looked at: the
        /// person may look for a command by any of the three.
        fn filter(&mut self) {
            let needle = self.search.text().trim().to_lowercase();
            self.shown = self
                .rows
                .iter()
                .enumerate()
                .filter(|(_, row)| {
                    if needle.is_empty() {
                        return true;
                    }
                    row.title.to_lowercase().contains(&needle)
                        || row.category.to_lowercase().contains(&needle)
                        || row.command.to_lowercase().contains(&needle)
                })
                .map(|(index, _)| index)
                .collect();
            self.selected = 0;
        }

        /// Moves the pick up or down.
        pub fn move_selection(&mut self, delta: isize) {
            if self.shown.is_empty() {
                self.selected = 0;
                return;
            }
            let count = self.shown.len() as isize;
            let next = self.selected as isize + delta;
            self.selected = next.clamp(0, count - 1) as usize;
        }

        /// Whether the page is waiting for the key that is to be given.
        pub fn recording(&self) -> bool {
            self.recording
        }

        /// Starts waiting for the key that goes to the command that is picked.
        pub fn begin_recording(&mut self) -> bool {
            if self.selected().is_none() {
                return false;
            }
            self.recording = true;
            true
        }

        /// Stops waiting for a key, and keeps the key the command had.
        pub fn cancel_recording(&mut self) {
            self.recording = false;
        }

        /// Gives the picked command the key that was pressed.
        pub fn set_key(&mut self, command: &str, key: &str) {
            for row in &mut self.rows {
                if row.command == command {
                    row.key = key.to_owned();
                }
            }
            self.recording = false;
        }
    }

    /// Where the parts of the page are.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Layout {
        /// The row at the top, with the search box.
        pub header: Rect,
        /// The box the letters are written in.
        pub search: Rect,
        /// The list of the commands.
        pub list: Rect,
    }

    /// Where the parts of the page are, for a page that is drawn in `body`.
    pub fn layout(body: Rect) -> Layout {
        let header = Rect::new(body.origin.x, body.origin.y, body.size.width, HEADER_HEIGHT);
        let search = Rect::new(
            body.origin.x + 24.0,
            body.origin.y + 9.0,
            (body.size.width * 0.5).clamp(240.0, 460.0),
            CHIP_HEIGHT,
        );
        let list = Rect::new(
            body.origin.x,
            header.max_y(),
            body.size.width,
            (body.max_y() - header.max_y()).max(1.0),
        );
        Layout {
            header,
            search,
            list,
        }
    }

    /// The row of one command of the list.
    pub fn row_rect(list: Rect, index: usize) -> Rect {
        Rect::new(
            list.origin.x,
            list.origin.y + index as f32 * ROW_HEIGHT,
            list.size.width,
            ROW_HEIGHT,
        )
    }

    /// The chip that holds the key of one command.
    pub fn chip_rect(list: Rect, index: usize) -> Rect {
        let row = row_rect(list, index);
        Rect::new(
            row.max_x() - 24.0 - CHIP_WIDTH,
            row.origin.y + (ROW_HEIGHT - CHIP_HEIGHT) / 2.0,
            CHIP_WIDTH,
            CHIP_HEIGHT,
        )
    }

    /// What is under the cursor.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Hit {
        /// The box the letters are written in.
        Search,
        /// The key of a command.
        Key(usize),
        /// Nothing.
        Nothing,
    }

    /// What is under the cursor.
    pub fn hit(page: &Page, layout: &Layout, point: Point) -> Hit {
        if layout.search.contains(point) {
            return Hit::Search;
        }
        if layout.list.contains(point) {
            let index = ((point.y - layout.list.origin.y) / ROW_HEIGHT) as usize;
            if index >= page.rows().len() {
                return Hit::Nothing;
            }
            if chip_rect(layout.list, index).contains(point) {
                return Hit::Key(index);
            }
        }
        Hit::Nothing
    }

    /// The colors the page is drawn with.
    ///
    /// The colors come from the theme that is in force, so that the page looks
    /// the way the editor looks.
    struct Colors {
        background: Color,
        foreground: Color,
        description: Color,
        input: Color,
        border: Color,
        placeholder: Color,
        picked: Color,
        accent: Color,
    }

    fn colors(theme: &crate::theme::Palette) -> Colors {
        let window = &theme.window;
        Colors {
            background: window.editor_background,
            foreground: window.foreground,
            description: window.description_foreground,
            input: window.input_background,
            border: window.input_border,
            placeholder: window.input_placeholder_foreground,
            picked: window.list_active_selection_background,
            accent: window.focus_border,
        }
    }

    /// Draws the page of the keys.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        body: Rect,
        page: &Page,
        measurer: &mut dyn TextMeasurer,
        theme: &crate::theme::Palette,
    ) {
        let layout = layout(body);
        let colors = colors(theme);
        scene.push_quad(body, colors.background, viewport);

        // The box the letters are written in.
        scene.push_quad(layout.search, colors.input, viewport);
        stroke(scene, viewport, layout.search, colors.border);
        let icon = Rect::new(
            layout.search.origin.x + 8.0,
            layout.search.origin.y + 5.0,
            14.0,
            14.0,
        );
        icons::draw(scene, viewport, icon, Icon::Search, colors.placeholder);
        let text = page.search();
        let shown = if text.is_empty() {
            "搜索键位"
        } else {
            text
        };
        let color = if text.is_empty() {
            colors.placeholder
        } else {
            colors.foreground
        };
        scene.push_text(
            shown.to_owned(),
            Rect::new(
                layout.search.origin.x + 30.0,
                layout.search.origin.y + 3.0,
                (layout.search.size.width - 36.0).max(1.0),
                CHIP_HEIGHT,
            ),
            TextStyle {
                clip: layout.search,
                color,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );

        let rows = page.rows();
        for (index, row) in rows.iter().enumerate() {
            let rect = row_rect(layout.list, index);
            if rect.origin.y > layout.list.max_y() {
                break;
            }
            if index == page.selected_index() {
                scene.push_quad(
                    Rect::new(
                        rect.origin.x,
                        rect.origin.y,
                        rect.size.width,
                        rect.size.height,
                    ),
                    colors.picked,
                    viewport,
                );
            }
            let group_width = if row.category.is_empty() {
                0.0
            } else {
                measurer.measure(&row.category, 12.0).width
            };
            if !row.category.is_empty() {
                scene.push_text(
                    row.category.clone(),
                    Rect::new(
                        rect.origin.x + 24.0,
                        rect.origin.y + 6.0,
                        group_width + 2.0,
                        18.0,
                    ),
                    TextStyle {
                        clip: viewport,
                        color: colors.description,
                        font_size: 12.0,
                        line_height: 16.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
            scene.push_text(
                row.title.clone(),
                Rect::new(
                    rect.origin.x + 24.0 + group_width + 6.0,
                    rect.origin.y + 5.0,
                    (rect.size.width * 0.55 - group_width).max(20.0),
                    20.0,
                ),
                TextStyle {
                    clip: viewport,
                    color: colors.foreground,
                    font_size: 13.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );

            // The key of the command is in a chip on the right, the way VS Code
            // shows it.
            let chip = chip_rect(layout.list, index);
            scene.push_quad(chip, colors.input, viewport);
            stroke(scene, viewport, chip, colors.border);
            let waiting = page.recording() && index == page.selected_index();
            let key = if waiting {
                "按新的键…".to_owned()
            } else if row.key.is_empty() {
                "（没有键）".to_owned()
            } else {
                row.key.clone()
            };
            scene.push_text(
                key,
                Rect::new(
                    chip.origin.x + 10.0,
                    chip.origin.y + 3.0,
                    (chip.size.width - 20.0).max(20.0),
                    CHIP_HEIGHT,
                ),
                TextStyle {
                    clip: chip,
                    color: if waiting {
                        colors.accent
                    } else {
                        colors.foreground
                    },
                    font_size: 13.0,
                    line_height: 18.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// Draws the border of a box.
    fn stroke(scene: &mut FrameScene, viewport: Rect, rect: Rect, color: Color) {
        let width = 1.0;
        scene.push_quad(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, width),
            color,
            viewport,
        );
        scene.push_quad(
            Rect::new(rect.origin.x, rect.max_y() - width, rect.size.width, width),
            color,
            viewport,
        );
        scene.push_quad(
            Rect::new(rect.origin.x, rect.origin.y, width, rect.size.height),
            color,
            viewport,
        );
        scene.push_quad(
            Rect::new(rect.max_x() - width, rect.origin.y, width, rect.size.height),
            color,
            viewport,
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn rows() -> Vec<Row> {
            vec![
                Row {
                    command: "editor.format".to_owned(),
                    title: "格式化文档".to_owned(),
                    category: "编辑".to_owned(),
                    key: "Alt+Shift+F".to_owned(),
                },
                Row {
                    command: "editor.rename".to_owned(),
                    title: "重命名".to_owned(),
                    category: "编辑".to_owned(),
                    key: "F2".to_owned(),
                },
                Row {
                    command: "terminal.open".to_owned(),
                    title: "打开终端".to_owned(),
                    category: "终端".to_owned(),
                    key: "Ctrl+`".to_owned(),
                },
            ]
        }

        #[test]
        fn the_page_lists_the_commands_of_the_editor() {
            let page = Page::new(rows());
            let titles: Vec<&str> = page.rows().iter().map(|row| row.title.as_str()).collect();
            assert_eq!(titles, vec!["格式化文档", "重命名", "打开终端"]);
        }

        #[test]
        fn writing_in_the_search_box_narrows_the_list_down() {
            let mut page = Page::new(rows());
            page.type_text("终端");
            let titles: Vec<&str> = page.rows().iter().map(|row| row.title.as_str()).collect();
            assert_eq!(titles, vec!["打开终端"]);
        }

        #[test]
        fn the_id_of_a_command_is_what_is_searched_for_too() {
            let mut page = Page::new(rows());
            page.type_text("editor.rename");
            assert_eq!(page.rows().len(), 1);
        }

        #[test]
        fn the_pick_walks_through_the_list() {
            let mut page = Page::new(rows());
            page.move_selection(1);
            assert_eq!(page.selected().unwrap().command, "editor.rename");
            page.move_selection(9);
            assert_eq!(page.selected().unwrap().command, "terminal.open");
        }

        #[test]
        fn the_key_of_the_picked_command_is_changed() {
            let mut page = Page::new(rows());
            page.begin_recording();
            assert!(page.recording());
            page.set_key("editor.rename", "F3");
            assert_eq!(page.rows()[1].key, "F3");
            assert!(!page.recording());
        }

        #[test]
        fn clicking_the_key_of_a_command_is_under_the_cursor() {
            let page = Page::new(rows());
            let body = Rect::new(0.0, 0.0, 1000.0, 700.0);
            let layout = layout(body);
            let chip = chip_rect(layout.list, 0);
            let point = Point {
                x: chip.origin.x + 10.0,
                y: chip.origin.y + 5.0,
            };
            assert_eq!(hit(&page, &layout, point), Hit::Key(0));
        }
    }
}
