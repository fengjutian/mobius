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

use codeweaver_context::{Piece, PieceKind, Span};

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
        assert!(question.question.contains("审查"), "got {}", question.question);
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
}
