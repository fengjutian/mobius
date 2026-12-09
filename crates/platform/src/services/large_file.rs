//! How the editor treats files that are too big.
//!
//! Past a certain size a file is not handled the way it usually is: the
//! language server takes it over and eats the memory of the whole machine;
//! semantic analysis, diagnostics and code lenses walk over it again and
//! again. That cost grows with the size of the file, so the first thing to
//! break on a huge file is the machine, not the editor.
//!
//! This module turns "is this file too big" into a single decision. The
//! result is a [`Classification`]: an ordinary file, or a large one; and for
//! a large one, which threshold had the say (bytes or lines). The interface
//! has to be able to name that reason, so that the person knows what to wait
//! for.
//!
//! Three decisions shape the design:
//!
//! - **Policy and decision are separate.** [`LargeFilePolicy`] holds nothing
//!   but the thresholds and the switches; the decision is made by
//!   [`classify`]. The caller gets a conclusion and does not have to restate
//!   the rules on its own.
//! - **Only std.** This module touches neither winit nor wgpu, and nothing of
//!   the editor either: it is plain logic and can be unit tested. The wiring
//!   (deciding when a file is opened, whether the language server starts,
//!   the read-only state, the hint in the status bar) belongs to other
//!   modules.
//! - **The edge is exact.** A file counts as large only when it is **over**
//!   the threshold (`>`, not `>=`): a file exactly at the threshold is still
//!   an ordinary file. A threshold of 0 means that this threshold does not
//!   apply (no limit), not that a file of 0 bytes is a large one.
//!
//! The names of the settings are the ones VS Code uses:
//!
//! | Setting | What it says | Default |
//! | --- | --- | --- |
//! | `files.maxMemoryForLargeFilesMB` | How big a file has to be to count as large (MB) | 50 |
//! | `files.maxMemoryForLargeFilesLines` | How many lines a file has to have to count as large | 200000 |
//! | `editor.largeFileOptimizations` | The switch for the large file optimizations | true |
//! | `editor.largeFileDisableLanguageServer` | Whether large files skip the language server | true |
//! | `editor.largeFileReadOnly` | Whether large files are read only | true |
//! | `editor.largeFileDisableHeavyFeatures` | Whether large files turn off semantic tokens, diagnostics and code lenses | true |

// The module is not wired into the editor yet; that is work for later. The
// allow below keeps the compiler from complaining about the unused code.
#![allow(dead_code)]

use serde_json::Value;

/// The setting that says how big a file has to be to count as large, in MB.
///
/// The name is the one VS Code uses: `files.maxMemoryForLargeFilesMB`.
pub const MAX_MEMORY_FOR_LARGE_FILES_MB: &str = "files.maxMemoryForLargeFilesMB";

/// The setting that says how many lines a file has to have to count as large.
///
/// VS Code has no such setting (it only has the memory one). This one was
/// added for CodeWeaver, and it follows the naming VS Code uses.
pub const MAX_MEMORY_FOR_LARGE_FILES_LINES: &str = "files.maxMemoryForLargeFilesLines";

/// The setting that turns the large file optimizations off and on.
///
/// With `editor.largeFileOptimizations` off the whole large file mode does
/// not apply: no file is treated as large, the language server takes over as
/// usual, and the file can be edited as usual.
pub const LARGE_FILE_OPTIMIZATIONS: &str = "editor.largeFileOptimizations";

/// The setting that says whether large files skip the language server.
///
/// `editor.largeFileDisableLanguageServer`.
pub const LARGE_FILE_DISABLE_LANGUAGE_SERVER: &str = "editor.largeFileDisableLanguageServer";

/// The setting that says whether large files are read only.
///
/// `editor.largeFileReadOnly`.
pub const LARGE_FILE_READ_ONLY: &str = "editor.largeFileReadOnly";

/// The setting that says whether large files turn off the heavy features
/// (semantic tokens, diagnostics, code lenses).
///
/// `editor.largeFileDisableHeavyFeatures`.
pub const LARGE_FILE_DISABLE_HEAVY_FEATURES: &str = "editor.largeFileDisableHeavyFeatures";

/// The default limit in bytes: 50 MiB.
///
/// The default of VS Code for `files.maxMemoryForLargeFilesMB` is 4096 MB,
/// but that is meant for its own model: Monaco builds a model of the whole
/// file, counts tokens and tokenizes it, and every byte of that costs far
/// more than a byte of the rope that holds the text here. The limit is set
/// at 50 MiB: already an order of magnitude bigger than any file a person
/// writes by hand, while the cost of reading it in one go is still bearable.
pub const DEFAULT_MAX_BYTES: u64 = 50 * 1024 * 1024;

/// The default limit in lines: 200 thousand.
///
/// The number of lines is what decides how often the language server has to
/// walk the file — every line has to be parsed. 200 thousand lines are four
/// times the default limit of the syntax highlighting (50 thousand lines,
/// see `HighlightPolicy` in `mobius_syntax`), so this limit is about the
/// cost of the language server, not about highlighting.
pub const DEFAULT_MAX_LINES: usize = 200_000;

/// How the editor treats files that are too big.
///
/// The thresholds say how big "large" is, the switches say what is turned
/// off on a large file. Making the decision is the job of [`classify`]; this
/// struct only answers questions about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LargeFilePolicy {
    /// How many bytes a file may have before it counts as large.
    ///
    /// 0 means that this threshold does not apply (no limit).
    pub max_bytes: u64,
    /// How many lines a file may have before it counts as large.
    ///
    /// 0 means that this threshold does not apply (no limit).
    pub max_lines: usize,
    /// Whether large files skip the language server.
    ///
    /// With the language server off it does not take over the file, and no
    /// semantic analysis, diagnostics or code lenses are computed for it.
    pub disable_language_server: bool,
    /// Whether large files are read only.
    ///
    /// A read-only file cannot be opened for editing; the interface has to
    /// say that the file is too large to be edited.
    pub read_only: bool,
    /// Whether large files turn off the heavy features: semantic tokens,
    /// diagnostics, code lenses.
    ///
    /// These are the things that `editor.largeFileOptimizations` covers in
    /// VS Code. The master switch and this one are split into two here, so
    /// that a combination like "no language server, but still editable" can
    /// be said clearly.
    pub disable_heavy_features: bool,
}

impl Default for LargeFilePolicy {
    /// The default policy.
    ///
    /// The limits are [`DEFAULT_MAX_BYTES`] (50 MiB) and [`DEFAULT_MAX_LINES`]
    /// (200 thousand lines), and all three switches are on: a large file is
    /// not taken over, not edited and not analyzed in depth.
    fn default() -> Self {
        LargeFilePolicy {
            max_bytes: DEFAULT_MAX_BYTES,
            max_lines: DEFAULT_MAX_LINES,
            disable_language_server: true,
            read_only: true,
            disable_heavy_features: true,
        }
    }
}

impl LargeFilePolicy {
    /// Builds a policy from setting values.
    ///
    /// Every argument is one value from the settings; `None` means "the
    /// setting does not exist", and the default is used.
    ///
    /// - `max_memory_mb`: `files.maxMemoryForLargeFilesMB`, in MB.
    /// - `max_lines`: `files.maxMemoryForLargeFilesLines`.
    /// - `large_file_optimizations`: `editor.largeFileOptimizations`, the
    ///   master switch of the large file optimizations. With it off the whole
    ///   large file mode does not apply: both thresholds become "no limit"
    ///   and no file is treated as large.
    /// - `disable_language_server`: `editor.largeFileDisableLanguageServer`.
    /// - `read_only`: `editor.largeFileReadOnly`.
    /// - `disable_heavy_features`: `editor.largeFileDisableHeavyFeatures`.
    pub fn from_settings(
        max_memory_mb: Option<u64>,
        max_lines: Option<usize>,
        large_file_optimizations: Option<bool>,
        disable_language_server: Option<bool>,
        read_only: Option<bool>,
        disable_heavy_features: Option<bool>,
    ) -> Self {
        let default = LargeFilePolicy::default();
        let mut policy = LargeFilePolicy {
            max_bytes: max_memory_mb
                .map(|mb| mb.saturating_mul(1024 * 1024))
                .unwrap_or(default.max_bytes),
            max_lines: max_lines.unwrap_or(default.max_lines),
            disable_language_server: disable_language_server
                .unwrap_or(default.disable_language_server),
            read_only: read_only.unwrap_or(default.read_only),
            disable_heavy_features: disable_heavy_features
                .unwrap_or(default.disable_heavy_features),
        };
        if !large_file_optimizations.unwrap_or(true) {
            // The master switch is off: neither threshold applies and no file
            // is treated as large.
            policy.max_bytes = 0;
            policy.max_lines = 0;
        }
        policy
    }

    /// Builds a policy from a whole set of settings.
    ///
    /// The names are the ones above; a missing entry falls back to its
    /// default, and so does an entry of the wrong type (a string where a
    /// number belongs, a negative number): a broken setting must not take
    /// the editor down with it.
    pub fn from_json(settings: &Value) -> Self {
        let number = |name: &str| settings.get(name).and_then(Value::as_u64);
        let flag = |name: &str| settings.get(name).and_then(Value::as_bool);
        LargeFilePolicy::from_settings(
            number(MAX_MEMORY_FOR_LARGE_FILES_MB),
            number(MAX_MEMORY_FOR_LARGE_FILES_LINES).and_then(|lines| usize::try_from(lines).ok()),
            flag(LARGE_FILE_OPTIMIZATIONS),
            flag(LARGE_FILE_DISABLE_LANGUAGE_SERVER),
            flag(LARGE_FILE_READ_ONLY),
            flag(LARGE_FILE_DISABLE_HEAVY_FEATURES),
        )
    }

    /// Whether the large file mode applies at all.
    ///
    /// It does not apply when both thresholds are 0: no file is treated as
    /// large.
    pub fn enabled(&self) -> bool {
        self.max_bytes > 0 || self.max_lines > 0
    }

    /// Whether this file counts as large under this policy.
    pub fn classify(&self, size: FileSize) -> Classification {
        classify(size, self)
    }

    /// Whether this file (with both its size in bytes and its number of lines
    /// known) counts as large under this policy.
    pub fn classify_file(&self, bytes: u64, lines: usize) -> Classification {
        classify_file(bytes, lines, self)
    }

    /// Whether the language server may take over this file.
    ///
    /// An ordinary file is taken over as usual; a large one follows
    /// `disable_language_server`.
    pub fn allows_language_server(&self, classification: &Classification) -> bool {
        disabled_features(classification, self).language_server
    }

    /// Whether this file is read only.
    ///
    /// An ordinary file is not; a large one follows `read_only`.
    pub fn is_read_only(&self, classification: &Classification) -> bool {
        !disabled_features(classification, self).editing
    }

    /// Which capabilities are still available on this file.
    pub fn disabled_features(&self, classification: &Classification) -> DisabledFeatures {
        disabled_features(classification, self)
    }
}

/// How big a file is: in bytes, or in lines.
///
/// When both numbers are known, use [`classify_file`]; it can say that both
/// thresholds were hit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSize {
    /// How many bytes the file has.
    Bytes(u64),
    /// How many lines the file has.
    Lines(usize),
}

/// Why a file counts as large.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LargeFileReason {
    /// The number of bytes is over the limit.
    Bytes {
        /// How many bytes the file has.
        bytes: u64,
        /// The limit in bytes.
        limit: u64,
    },
    /// The number of lines is over the limit.
    Lines {
        /// How many lines the file has.
        lines: usize,
        /// The limit in lines.
        limit: usize,
    },
    /// Both thresholds were hit.
    Both {
        /// How many bytes the file has.
        bytes: u64,
        /// The limit in bytes.
        byte_limit: u64,
        /// How many lines the file has.
        lines: usize,
        /// The limit in lines.
        line_limit: usize,
    },
}

/// Whether a file is an ordinary file or a large one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Classification {
    /// An ordinary file: nothing has to be turned off.
    Normal,
    /// A large file: which threshold was hit comes with it.
    Large {
        /// The threshold that had the say.
        reason: LargeFileReason,
    },
}

impl Classification {
    /// Whether this is a large file.
    pub fn is_large(&self) -> bool {
        matches!(self, Classification::Large { .. })
    }

    /// Whether this is an ordinary file.
    pub fn is_normal(&self) -> bool {
        matches!(self, Classification::Normal)
    }

    /// The threshold that was hit.
    ///
    /// An ordinary file has no reason, so `None` is returned.
    pub fn reason(&self) -> Option<LargeFileReason> {
        match self {
            Classification::Normal => None,
            Classification::Large { reason } => Some(*reason),
        }
    }
}

/// Decides whether a file counts as large under this policy.
///
/// The rules:
///
/// - A file counts as large only when it is **over** the threshold (`>`): a
///   file exactly at the threshold is still an ordinary file.
/// - A threshold of 0 does not apply (no limit).
/// - When the large file mode does not apply at all (both thresholds are 0),
///   no file is large.
pub fn classify(size: FileSize, policy: &LargeFilePolicy) -> Classification {
    match size {
        FileSize::Bytes(bytes) => {
            if policy.max_bytes > 0 && bytes > policy.max_bytes {
                Classification::Large {
                    reason: LargeFileReason::Bytes {
                        bytes,
                        limit: policy.max_bytes,
                    },
                }
            } else {
                Classification::Normal
            }
        }
        FileSize::Lines(lines) => {
            if policy.max_lines > 0 && lines > policy.max_lines {
                Classification::Large {
                    reason: LargeFileReason::Lines {
                        lines,
                        limit: policy.max_lines,
                    },
                }
            } else {
                Classification::Normal
            }
        }
    }
}

/// Decides whether a file (with both its size in bytes and its number of
/// lines known) counts as large under this policy.
///
/// The rules are the ones of [`classify`], but both numbers are looked at:
/// when both thresholds are hit, the reason is [`LargeFileReason::Both`].
pub fn classify_file(bytes: u64, lines: usize, policy: &LargeFilePolicy) -> Classification {
    if !policy.enabled() {
        return Classification::Normal;
    }
    let over_bytes = policy.max_bytes > 0 && bytes > policy.max_bytes;
    let over_lines = policy.max_lines > 0 && lines > policy.max_lines;
    match (over_bytes, over_lines) {
        (false, false) => Classification::Normal,
        (true, false) => Classification::Large {
            reason: LargeFileReason::Bytes {
                bytes,
                limit: policy.max_bytes,
            },
        },
        (false, true) => Classification::Large {
            reason: LargeFileReason::Lines {
                lines,
                limit: policy.max_lines,
            },
        },
        (true, true) => Classification::Large {
            reason: LargeFileReason::Both {
                bytes,
                byte_limit: policy.max_bytes,
                lines,
                line_limit: policy.max_lines,
            },
        },
    }
}

/// What is left of the capabilities in large file mode.
///
/// The name says `DisabledFeatures` while the fields say "still available": a
/// field of `true` means the capability is **still available**, `false` means
/// it has been turned off. The wiring only has to ask "can this file be
/// edited" and "does the language server start", and does not have to restate
/// the policy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DisabledFeatures {
    /// Whether the language server may take over this file.
    pub language_server: bool,
    /// Whether semantic tokens are still available.
    pub semantic_tokens: bool,
    /// Whether diagnostics are still available.
    pub diagnostics: bool,
    /// Whether code lenses are still available.
    pub code_lens: bool,
    /// Whether this file can still be edited (`false` when it is read only).
    pub editing: bool,
}

/// Which capabilities are still available on this file.
///
/// An ordinary file: everything is available. A large file: the language
/// server follows `disable_language_server`, semantic tokens, diagnostics and
/// code lenses follow `disable_heavy_features`, editing follows `read_only`.
pub fn disabled_features(
    classification: &Classification,
    policy: &LargeFilePolicy,
) -> DisabledFeatures {
    if classification.is_normal() {
        return DisabledFeatures {
            language_server: true,
            semantic_tokens: true,
            diagnostics: true,
            code_lens: true,
            editing: true,
        };
    }
    DisabledFeatures {
        language_server: !policy.disable_language_server,
        semantic_tokens: !policy.disable_heavy_features,
        diagnostics: !policy.disable_heavy_features,
        code_lens: !policy.disable_heavy_features,
        editing: !policy.read_only,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An ordinary policy: both limits are small, so they are easy to reach.
    fn a_policy() -> LargeFilePolicy {
        LargeFilePolicy {
            max_bytes: 100,
            max_lines: 10,
            disable_language_server: true,
            read_only: true,
            disable_heavy_features: true,
        }
    }

    #[test]
    fn a_small_file_is_an_ordinary_one_and_nothing_is_turned_off() {
        let policy = a_policy();
        let classification = classify(FileSize::Bytes(10), &policy);
        assert!(classification.is_normal());
        assert!(classification.reason().is_none());
        let features = disabled_features(&classification, &policy);
        assert!(features.language_server);
        assert!(features.semantic_tokens);
        assert!(features.diagnostics);
        assert!(features.code_lens);
        assert!(features.editing);
        assert!(policy.allows_language_server(&classification));
        assert!(!policy.is_read_only(&classification));
    }

    #[test]
    fn a_file_that_is_too_big_says_that_the_bytes_are_the_reason() {
        let policy = a_policy();
        let classification = classify(FileSize::Bytes(101), &policy);
        assert!(classification.is_large());
        assert_eq!(
            classification.reason(),
            Some(LargeFileReason::Bytes {
                bytes: 101,
                limit: 100
            })
        );
    }

    #[test]
    fn a_file_with_too_many_lines_says_that_the_lines_are_the_reason() {
        let policy = a_policy();
        let classification = classify(FileSize::Lines(11), &policy);
        assert!(classification.is_large());
        assert_eq!(
            classification.reason(),
            Some(LargeFileReason::Lines {
                lines: 11,
                limit: 10
            })
        );
    }

    #[test]
    fn a_file_that_is_exactly_at_the_limit_is_still_an_ordinary_one() {
        let policy = a_policy();
        assert!(classify(FileSize::Bytes(100), &policy).is_normal());
        assert!(classify(FileSize::Lines(10), &policy).is_normal());
        assert!(classify(FileSize::Bytes(101), &policy).is_large());
        assert!(classify(FileSize::Lines(11), &policy).is_large());
    }

    #[test]
    fn a_limit_of_zero_does_not_make_every_file_a_large_one() {
        let mut policy = a_policy();
        policy.max_bytes = 0;
        policy.max_lines = 0;
        assert!(classify(FileSize::Bytes(0), &policy).is_normal());
        assert!(classify(FileSize::Bytes(1), &policy).is_normal());
        assert!(classify(FileSize::Lines(0), &policy).is_normal());
        assert!(classify(FileSize::Lines(1), &policy).is_normal());
        assert!(!policy.enabled());
    }

    #[test]
    fn a_limit_of_zero_leaves_the_other_limit_alone() {
        let mut policy = a_policy();
        policy.max_bytes = 0;
        assert!(classify(FileSize::Bytes(1_000_000), &policy).is_normal());
        assert!(classify(FileSize::Lines(11), &policy).is_large());
    }

    #[test]
    fn a_file_that_is_read_only_cannot_be_edited() {
        let policy = a_policy();
        let classification = classify(FileSize::Bytes(101), &policy);
        assert!(!disabled_features(&classification, &policy).editing);
        assert!(policy.is_read_only(&classification));

        let mut editable = policy;
        editable.read_only = false;
        assert!(disabled_features(&classification, &editable).editing);
        assert!(!editable.is_read_only(&classification));
    }

    #[test]
    fn the_language_server_is_turned_off_when_the_policy_says_so() {
        let policy = a_policy();
        let classification = classify(FileSize::Bytes(101), &policy);
        assert!(!disabled_features(&classification, &policy).language_server);
        assert!(!policy.allows_language_server(&classification));

        let mut with_server = policy;
        with_server.disable_language_server = false;
        assert!(disabled_features(&classification, &with_server).language_server);
        assert!(with_server.allows_language_server(&classification));
    }

    #[test]
    fn the_heavy_features_are_turned_off_together() {
        let policy = a_policy();
        let classification = classify(FileSize::Bytes(101), &policy);
        let features = disabled_features(&classification, &policy);
        assert!(!features.semantic_tokens);
        assert!(!features.diagnostics);
        assert!(!features.code_lens);

        let mut light = policy;
        light.disable_heavy_features = false;
        let features = disabled_features(&classification, &light);
        assert!(features.semantic_tokens);
        assert!(features.diagnostics);
        assert!(features.code_lens);
    }

    #[test]
    fn a_file_that_is_too_big_in_both_ways_says_both_reasons() {
        let policy = a_policy();
        let classification = classify_file(101, 11, &policy);
        assert_eq!(
            classification.reason(),
            Some(LargeFileReason::Both {
                bytes: 101,
                byte_limit: 100,
                lines: 11,
                line_limit: 10,
            })
        );
    }

    #[test]
    fn the_defaults_are_the_ones_that_were_chosen_on_purpose() {
        let policy = LargeFilePolicy::default();
        assert_eq!(policy.max_bytes, 52_428_800);
        assert_eq!(policy.max_lines, 200_000);
        assert!(policy.disable_language_server);
        assert!(policy.read_only);
        assert!(policy.disable_heavy_features);
        assert_eq!(policy.max_bytes, DEFAULT_MAX_BYTES);
        assert_eq!(policy.max_lines, DEFAULT_MAX_LINES);
    }

    #[test]
    fn settings_that_are_not_there_fall_back_to_the_defaults() {
        let policy = LargeFilePolicy::from_settings(None, None, None, None, None, None);
        let default = LargeFilePolicy::default();
        assert_eq!(policy, default);
    }

    #[test]
    fn the_settings_that_are_there_are_used() {
        let policy = LargeFilePolicy::from_settings(
            Some(2),
            Some(30),
            Some(true),
            Some(false),
            Some(false),
            Some(false),
        );
        assert_eq!(policy.max_bytes, 2 * 1024 * 1024);
        assert_eq!(policy.max_lines, 30);
        assert!(!policy.disable_language_server);
        assert!(!policy.read_only);
        assert!(!policy.disable_heavy_features);
    }

    #[test]
    fn the_switch_of_the_large_file_optimizations_turns_the_whole_mode_off() {
        let policy =
            LargeFilePolicy::from_settings(Some(2), Some(30), Some(false), None, None, None);
        assert!(!policy.enabled());
        assert!(classify(FileSize::Bytes(1024 * 1024 * 1024), &policy).is_normal());
        assert!(classify(FileSize::Lines(1_000_000), &policy).is_normal());
    }

    #[test]
    fn settings_that_are_written_wrongly_fall_back_to_the_defaults() {
        let settings = serde_json::json!({
            "files.maxMemoryForLargeFilesMB": "very large",
            "files.maxMemoryForLargeFilesLines": -1,
            "editor.largeFileOptimizations": "yes",
            "editor.largeFileDisableLanguageServer": 1,
        });
        let policy = LargeFilePolicy::from_json(&settings);
        let default = LargeFilePolicy::default();
        assert_eq!(policy, default);
    }

    #[test]
    fn the_settings_that_are_written_rightly_are_read_from_the_json() {
        let settings = serde_json::json!({
            "files.maxMemoryForLargeFilesMB": 4,
            "files.maxMemoryForLargeFilesLines": 500,
            "editor.largeFileOptimizations": true,
            "editor.largeFileDisableLanguageServer": false,
            "editor.largeFileReadOnly": false,
            "editor.largeFileDisableHeavyFeatures": false,
        });
        let policy = LargeFilePolicy::from_json(&settings);
        assert_eq!(policy.max_bytes, 4 * 1024 * 1024);
        assert_eq!(policy.max_lines, 500);
        assert!(!policy.disable_language_server);
        assert!(!policy.read_only);
        assert!(!policy.disable_heavy_features);
    }
}
