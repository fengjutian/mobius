//! The integration between the editor and the shell.
//!
//! VS Code asks the shell to say when a command starts, when it is done
//! and how it went. The shell says it with escape codes that mean nothing
//! to a person: `OSC 633`. The editor reads them, takes them out of the
//! text on the screen, and keeps them apart.
//!
//! | Sequence | What it means |
//! |---|---|
//! | `OSC 633 ; A` | the shell is ready for a command |
//! | `OSC 633 ; B` | the command starts |
//! | `OSC 633 ; C` | the command is running, what comes out is its output |
//! | `OSC 633 ; D ; <code>` | the command is done, the code says how it went |
//! | `OSC 633 ; E ; <line>` | the line of the command |
//! | `OSC 633 ; P ; <key>=<value>` | a property, such as the folder |
//!
//! The parser is the one VS Code has in its agent host: it keeps the
//! order of the text and the events apart, and it holds the half of a
//! sequence that was cut in two by the end of a read.
//!
//! A shell that says nothing is still a shell: the editor shows its
//! output as it is, and simply does not know where one command ends and
//! the next one begins.

/// The escape that starts a sequence.
const ESC: u8 = 0x1b;
/// The bell, which ends a sequence.
const BEL: u8 = 0x07;
/// The two bytes that start a sequence.
const OSC_START: [u8; 2] = [ESC, b']'];

/// What the shell said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShellEvent {
    /// The shell is ready for a command.
    PromptStart,
    /// The command is about to run.
    CommandStart,
    /// The command is running: what comes out belongs to it.
    CommandExecuted,
    /// The command is done. The code says how it went.
    CommandFinished(Option<i32>),
    /// The line of the command.
    CommandLine(String),
    /// A property of the command, such as the folder it is in.
    Property(String, String),
}

/// A piece of what came out of the terminal.
///
/// The order matters: the text that came before an event belongs to the
/// command **before** the event, and the text that came after belongs to
/// the command after it.
#[derive(Clone, Debug, PartialEq, Eq)]
#[allow(dead_code)]
pub enum Segment {
    /// Text that is shown on the screen.
    Text(String),
    /// Something the shell said.
    Event(ShellEvent),
}

/// A piece of what came out of the terminal, with the bytes as they came.
///
/// The text of a terminal is bytes: a byte that is not text is not the
/// editor's business.
enum RawSegment {
    Text(Vec<u8>),
    Event(ShellEvent),
}

/// Reads the sequences of the shell out of what the terminal shows.
///
/// The parser is stateful: a sequence that is cut in two by the end of a
/// read is kept until the rest of it comes.
#[derive(Clone, Debug, Default)]
pub struct Osc633Parser {
    /// The half of a sequence that has come so far.
    pending: String,
    /// Whether a sequence is being read at the moment.
    inside: bool,
    /// Whether the last byte was an escape that may end the sequence.
    pending_escape: bool,
}

impl Osc633Parser {
    /// A parser that has not read anything yet.
    pub fn new() -> Self {
        Self::default()
    }

    /// Reads what came out of the terminal.
    ///
    /// The text is taken out of the sequences: the screen shows what the
    /// person wrote and what the commands said, and nothing else.
    #[allow(dead_code)]
    pub fn feed(&mut self, data: &[u8]) -> Vec<Segment> {
        self.feed_parts(data)
            .into_iter()
            .map(|part| match part {
                RawSegment::Text(text) => {
                    Segment::Text(String::from_utf8_lossy(&text).into_owned())
                }
                RawSegment::Event(event) => Segment::Event(event),
            })
            .collect()
    }

    /// Reads what came out of the terminal, keeping the bytes as they are.
    ///
    /// The text is given back as it came, and the events are given back
    /// in the order they came: the text that came before an event
    /// belongs to the command **before** the event.
    pub fn feed_raw(&mut self, data: &[u8]) -> (Vec<u8>, Vec<ShellEvent>) {
        let mut text = Vec::new();
        let mut events = Vec::new();
        for part in self.feed_parts(data) {
            match part {
                RawSegment::Text(bytes) => text.extend_from_slice(&bytes),
                RawSegment::Event(event) => events.push(event),
            }
        }
        (text, events)
    }

    /// Reads what came out of the terminal, keeping the order.
    fn feed_parts(&mut self, data: &[u8]) -> Vec<RawSegment> {
        let mut segments = Vec::new();
        let mut text: Vec<u8> = Vec::new();
        let mut index = 0;
        while index < data.len() {
            if self.inside {
                match self.take_the_body(data, index) {
                    Body::Done { next, payload, terminator } => {
                        index = next;
                        self.inside = false;
                        self.take_it(&payload, &mut segments, &mut text, terminator);
                    }
                    Body::Waiting { next, payload } => {
                        index = next;
                        self.pending = payload;
                    }
                    Body::EscapeAtEnd { next, payload } => {
                        index = next;
                        self.pending = payload;
                        self.pending_escape = true;
                    }
                }
                continue;
            }
            // Not inside a sequence: look for the start of the next one.
            match find(&data[index..], &OSC_START) {
                Some(place) => {
                    text.extend_from_slice(&data[index..index + place]);
                    index += place + 2;
                    self.pending.clear();
                    self.inside = true;
                }
                None => {
                    text.extend_from_slice(&data[index..]);
                    index = data.len();
                }
            }
        }
        if !text.is_empty() {
            segments.push(RawSegment::Text(text));
        }
        segments
    }

    /// Takes one sequence out of the text, or puts it back.
    ///
    /// A sequence of ours is always taken out: the person must not see
    /// it. A sequence of somebody else goes back as it was.
    fn take_it(
        &self,
        payload: &str,
        segments: &mut Vec<RawSegment>,
        text: &mut Vec<u8>,
        terminator: Option<u8>,
    ) {
        let Some(rest) = payload.strip_prefix("633;") else {
            text.extend_from_slice(&OSC_START);
            text.extend_from_slice(payload.as_bytes());
            if let Some(terminator) = terminator {
                text.push(terminator);
            }
            return;
        };
        let Some(event) = the_event(rest) else {
            // It is one of ours, but it says nothing we know: it is taken
            // out of the screen all the same.
            return;
        };
        // The text that came before the event is pushed out first: the
        // order of the text and the events is the order of the stream.
        if !text.is_empty() {
            segments.push(RawSegment::Text(std::mem::take(text)));
        }
        segments.push(RawSegment::Event(event));
    }

    /// Reads the body of a sequence, up to its end.
    fn take_the_body(&self, data: &[u8], start: usize) -> Body {
        let mut payload = self.pending.clone();
        let mut index = start;
        while index < data.len() {
            let byte = data[index];
            if byte == BEL {
                payload.push_str(&String::from_utf8_lossy(&data[start..index]));
                return Body::Done {
                    next: index + 1,
                    payload,
                    terminator: Some(BEL),
                };
            }
            if byte == ESC {
                payload.push_str(&String::from_utf8_lossy(&data[start..index]));
                if index + 1 >= data.len() {
                    return Body::EscapeAtEnd {
                        next: data.len(),
                        payload,
                    };
                }
                if data[index + 1] == b'\\' {
                    return Body::Done {
                        next: index + 2,
                        payload,
                        terminator: Some(b'\\'),
                    };
                }
                // The escape is not the end of the sequence: the sequence
                // ends here anyway.
                return Body::Done {
                    next: index,
                    payload,
                    terminator: None,
                };
            }
            index += 1;
        }
        payload.push_str(&String::from_utf8_lossy(&data[start..]));
        Body::Waiting {
            next: data.len(),
            payload,
        }
    }
}

/// The end of a sequence.
enum Body {
    /// The sequence is complete.
    Done {
        next: usize,
        payload: String,
        terminator: Option<u8>,
    },
    /// The sequence is not complete yet.
    Waiting { next: usize, payload: String },
    /// The sequence ends with an escape that may be the end of it.
    EscapeAtEnd { next: usize, payload: String },
}

/// The place of a piece of bytes in a bigger piece.
fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.len() > haystack.len() {
        return None;
    }
    (0..=haystack.len() - needle.len()).find(|&place| &haystack[place..place + needle.len()] == needle)
}

/// The event of a sequence, when it says one.
fn the_event(payload: &str) -> Option<ShellEvent> {
    let (command, arguments) = match payload.find(';') {
        Some(place) => (&payload[..place], &payload[place + 1..]),
        None => (payload, ""),
    };
    // The command is one letter, the way VS Code writes it.
    if command.chars().count() != 1 {
        return None;
    }
    match command {
        "A" => Some(ShellEvent::PromptStart),
        "B" => Some(ShellEvent::CommandStart),
        "C" => Some(ShellEvent::CommandExecuted),
        "D" => Some(ShellEvent::CommandFinished(arguments.parse::<i32>().ok())),
        "E" => {
            let line = match arguments.find(';') {
                Some(place) => &arguments[..place],
                None => arguments,
            };
            Some(ShellEvent::CommandLine(the_text(line)))
        }
        "P" => {
            let property = match arguments.find(';') {
                Some(place) => &arguments[..place],
                None => arguments,
            };
            let property = the_text(property);
            let place = property.find('=')?;
            Some(ShellEvent::Property(
                property[..place].to_owned(),
                property[place + 1..].to_owned(),
            ))
        }
        _ => None,
    }
}

/// Reads the text of a sequence, where `\\` is a backslash and `\xAB`
/// is the character with that code.
fn the_text(text: &str) -> String {
    if !text.contains('\\') {
        return text.to_owned();
    }
    let mut result = String::new();
    let mut characters = text.chars().peekable();
    while let Some(character) = characters.next() {
        if character != '\\' {
            result.push(character);
            continue;
        }
        match characters.peek() {
            Some('\\') => {
                characters.next();
                result.push('\\');
            }
            Some('x') | Some('X') => {
                characters.next();
                let mut digits = String::new();
                for _ in 0..2 {
                    match characters.peek() {
                        Some(digit) if digit.is_ascii_hexdigit() => {
                            digits.push(*digit);
                            characters.next();
                        }
                        _ => break,
                    }
                }
                match u8::from_str_radix(&digits, 16) {
                    Ok(code) if digits.len() == 2 => result.push(code as char),
                    _ => {
                        result.push('\\');
                        result.push('x');
                        result.push_str(&digits);
                    }
                }
            }
            _ => result.push('\\'),
        }
    }
    result
}

/// The shell of a profile.
///
/// The two PowerShells of Windows are one thing here: the script is the
/// same for both, and so are the arguments it is started with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShellKind {
    Bash,
    Zsh,
    Pwsh,
}

impl ShellKind {
    /// The shell of that program.
    ///
    /// The name of the program is what is looked at: a path of Git Bash
    /// ends with `bash.exe`, and that is a bash.
    pub fn of(path: &str) -> Option<Self> {
        let name = path
            .rsplit(['\\', '/'])
            .next()
            .unwrap_or(path)
            .to_lowercase();
        if name.contains("bash") {
            return Some(ShellKind::Bash);
        }
        if name.contains("zsh") {
            return Some(ShellKind::Zsh);
        }
        if name.contains("pwsh") || name.contains("powershell") {
            return Some(ShellKind::Pwsh);
        }
        None
    }

    /// The name of the file the script of the shell is written in.
    pub fn the_suffix(self) -> &'static str {
        match self {
            ShellKind::Bash | ShellKind::Zsh => "sh",
            ShellKind::Pwsh => "ps1",
        }
    }

    /// The arguments the shell is started with, so that it reads the
    /// script.
    ///
    /// The way VS Code starts them is the way they are started here: bash
    /// reads a file of its own, and PowerShell is told to read a script —
    /// **inside a try and a catch**, because the execution policy of
    /// Windows may refuse it. A shell that starts and says nothing is
    /// worth more than a shell that does not start at all.
    pub fn the_arguments(self, script: &std::path::Path) -> Vec<String> {
        let place = script.display().to_string();
        match self {
            ShellKind::Bash => vec!["--init-file".to_owned(), place],
            // The integration of zsh needs a folder of its own to put the
            // files of the shell in: that is not done yet, and the shell
            // is started the ordinary way.
            ShellKind::Zsh => vec!["-i".to_owned()],
            ShellKind::Pwsh => vec![
                "-NoLogo".to_owned(),
                "-NoExit".to_owned(),
                "-Command".to_owned(),
                format!("try {{ . \"{place}\" }} catch {{}}"),
            ],
        }
    }

    /// Whether the shell reads a script of its own when it starts.
    pub fn takes_a_script(self) -> bool {
        !matches!(self, ShellKind::Zsh)
    }

    /// The script that tells the editor what the shell is doing.
    ///
    /// The script is run by the shell itself, at the start of every
    /// command: the way VS Code does it.
    pub fn the_script(self) -> &'static str {
        match self {
            ShellKind::Bash | ShellKind::Zsh => BASH_SCRIPT,
            ShellKind::Pwsh => POWERSHELL_SCRIPT,
        }
    }
}

/// The script of bash and of zsh.
///
/// The prompt of the shell is where the editor is told that a command is
/// done: the exit code of the command is still there at that moment.
const BASH_SCRIPT: &str = r#"
# The editor needs to know when a command is done and how it went.
# The sequences are the ones VS Code uses.
__codeweaver_status=0
__codeweaver_prompt_end() {
  __codeweaver_status=$?
  printf '\033]633;D;%s\007' "$__codeweaver_status"
}
__codeweaver_prompt_start() {
  printf '\033]633;A\007'
  printf '\033]633;P;Cwd=%s\007' "$PWD"
}
PROMPT_COMMAND="__codeweaver_prompt_end;__codeweaver_prompt_start"
"#;

/// The script of PowerShell.
const POWERSHELL_SCRIPT: &str = r#"
# The editor needs to know when a command is done and how it went.
# The sequences are the ones VS Code uses.
function global:prompt {
    $codeweaverExitCode = $global:?
    $global:LASTEXITCODE = $global:?
    $escape = [char]27
    $bell = [char]7
    "$escape]633;D;$codeweaverExitCode$bell" +
    "$escape]633;A$bell" +
    "$escape]633;P;Cwd=$($pwd.Path)$bell" +
    $prompt
}
"#;

/// What the editor knows about the shell of a terminal.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShellState {
    /// Whether the shell has said anything at all: a shell that says
    /// nothing is a shell the editor does not understand.
    pub integrated: bool,
    /// The line of the command that is running.
    pub current_command: Option<String>,
    /// The code the last command finished with.
    pub last_exit_code: Option<i32>,
    /// The folder the shell is in.
    pub cwd: Option<String>,
    /// The commands that ran, and how they went.
    pub runs: Vec<CommandRun>,
}

/// A command that ran in the shell.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandRun {
    /// The line of the command.
    pub line: String,
    /// The code it finished with, when the shell said one.
    pub exit_code: Option<i32>,
}

impl ShellState {
    /// A state that knows nothing.
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes what the shell said.
    pub fn take(&mut self, event: &ShellEvent) {
        self.integrated = true;
        match event {
            ShellEvent::PromptStart => {
                self.current_command = None;
            }
            ShellEvent::CommandStart => {}
            ShellEvent::CommandExecuted => {}
            ShellEvent::CommandFinished(code) => {
                self.last_exit_code = *code;
                let line = self.current_command.clone().unwrap_or_default();
                self.runs.push(CommandRun {
                    line,
                    exit_code: *code,
                });
                // Only the last few commands are kept: the terminal is a
                // place for the last thing that happened.
                if self.runs.len() > 50 {
                    self.runs.remove(0);
                }
            }
            ShellEvent::CommandLine(line) => {
                self.current_command = Some(line.clone());
            }
            ShellEvent::Property(key, value) => {
                if key == "Cwd" {
                    self.cwd = Some(value.clone());
                }
            }
        }
    }

    /// Takes everything the parser found.
    pub fn take_all(&mut self, segments: &[Segment]) {
        for segment in segments {
            if let Segment::Event(event) = segment {
                self.take(event);
            }
        }
    }

    /// Whether the last command went well.
    pub fn the_last_one_went_well(&self) -> Option<bool> {
        self.last_exit_code.map(|code| code == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn the_text_of(segments: &[Segment]) -> String {
        segments
            .iter()
            .filter_map(|segment| match segment {
                Segment::Text(text) => Some(text.as_str()),
                Segment::Event(_) => None,
            })
            .collect()
    }

    fn the_events_of(segments: &[Segment]) -> Vec<ShellEvent> {
        segments
            .iter()
            .filter_map(|segment| match segment {
                Segment::Event(event) => Some(event.clone()),
                Segment::Text(_) => None,
            })
            .collect()
    }

    #[test]
    fn a_sequence_is_taken_out_of_the_text() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"hello \x1b]633;A\x07 world");
        assert_eq!(the_text_of(&segments), "hello  world");
        assert_eq!(the_events_of(&segments), vec![ShellEvent::PromptStart]);
    }

    #[test]
    fn the_code_of_a_command_is_read() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"\x1b]633;D;127\x07");
        assert_eq!(
            the_events_of(&segments),
            vec![ShellEvent::CommandFinished(Some(127))]
        );
    }

    #[test]
    fn a_sequence_that_is_cut_in_two_is_read_all_the_same() {
        let mut parser = Osc633Parser::new();
        let first = parser.feed(b"text \x1b]633;D;");
        assert!(first.iter().all(|segment| matches!(segment, Segment::Text(_))));
        let second = parser.feed(b"0\x07 more");
        assert_eq!(
            the_events_of(&second),
            vec![ShellEvent::CommandFinished(Some(0))]
        );
        assert_eq!(the_text_of(&second), " more");
    }

    #[test]
    fn the_order_of_the_text_and_the_events_is_kept() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"before \x1b]633;B\x07 after");
        match &segments[..] {
            [Segment::Text(before), Segment::Event(ShellEvent::CommandStart), Segment::Text(after)] => {
                assert_eq!(before, "before ");
                assert_eq!(after, " after");
            }
            other => panic!("the order is not kept: {other:?}"),
        }
    }

    #[test]
    fn a_sequence_of_somebody_else_stays_on_the_screen() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"\x1b]0;title\x07");
        assert_eq!(the_text_of(&segments), "\x1b]0;title\x07");
        assert!(the_events_of(&segments).is_empty());
    }

    #[test]
    fn the_line_of_a_command_is_read() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"\x1b]633;E;cargo build\x07");
        assert_eq!(
            the_events_of(&segments),
            vec![ShellEvent::CommandLine("cargo build".to_owned())]
        );
    }

    #[test]
    fn the_folder_of_the_shell_is_read() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"\x1b]633;P;Cwd=/home/person\x07");
        assert_eq!(
            the_events_of(&segments),
            vec![ShellEvent::Property(
                "Cwd".to_owned(),
                "/home/person".to_owned()
            )]
        );
    }

    #[test]
    fn a_backslash_in_the_text_of_a_sequence_is_read_back() {
        let mut parser = Osc633Parser::new();
        let segments = parser.feed(b"\x1b]633;E;C:\\dir\\file\x07");
        assert_eq!(
            the_events_of(&segments),
            vec![ShellEvent::CommandLine("C:\\dir\\file".to_owned())]
        );
    }

    #[test]
    fn the_state_keeps_what_the_shell_said() {
        let mut state = ShellState::new();
        state.take(&ShellEvent::CommandLine("cargo build".to_owned()));
        state.take(&ShellEvent::CommandFinished(Some(0)));
        state.take(&ShellEvent::Property("Cwd".to_owned(), "/tmp".to_owned()));
        assert_eq!(state.last_exit_code, Some(0));
        assert_eq!(state.cwd.as_deref(), Some("/tmp"));
        assert_eq!(state.runs.len(), 1);
        assert_eq!(state.runs[0].line, "cargo build");
        assert_eq!(state.the_last_one_went_well(), Some(true));
    }

    #[test]
    fn a_command_that_failed_is_said_out_loud() {
        let mut state = ShellState::new();
        state.take(&ShellEvent::CommandFinished(Some(1)));
        assert_eq!(state.the_last_one_went_well(), Some(false));
    }

    #[test]
    fn the_shells_are_told_apart_by_their_program() {
        assert_eq!(ShellKind::of("C:\\bin\\bash.exe"), Some(ShellKind::Bash));
        assert_eq!(ShellKind::of("/bin/zsh"), Some(ShellKind::Zsh));
        assert_eq!(ShellKind::of("pwsh.exe"), Some(ShellKind::Pwsh));
        assert_eq!(ShellKind::of("cmd.exe"), None);
    }

    #[test]
    fn the_script_of_bash_says_the_sequences_of_vs_code() {
        let script = ShellKind::Bash.the_script();
        assert!(script.contains("633;A"), "{script}");
        assert!(script.contains("633;D"), "{script}");
        assert!(script.contains("PROMPT_COMMAND"), "{script}");
    }

    #[test]
    fn the_script_of_powershell_says_the_sequences_of_vs_code() {
        let script = ShellKind::Pwsh.the_script();
        assert!(script.contains("633;A"), "{script}");
        assert!(script.contains("633;D"), "{script}");
    }
}
