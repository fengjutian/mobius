//! The file picker opened by Ctrl+P.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant};
use mobius_workspace::ignore::{self, IgnoreRules};
use mobius_workspace::index::SymbolEntry;
use mobius_workspace::tree;
use mobius_workspace::worktree::Worktree;
use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
use mobius_ui::TextMeasurer;
use winit::keyboard::{Key, NamedKey};
use crate::command_palette::CommandPalette;
use crate::goto_line::GotoLine;
use crate::rename::RenameBox;
use crate::theme::Palette;

const ROW_HEIGHT: f32 = 24.0;
const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
const VISIBLE_ROWS: usize = 12;
/// The width of the picker.
const WIDTH: f32 = 640.0;
/// The room the text that is written in is given before the list starts.
const HEADER_HEIGHT: f32 = 40.0;
/// The line between the text and the last row.
const BOTTOM_PADDING: f32 = 2.0;
/// How far below the top of the text the picker sits.
const TOP_GAP: f32 = 12.0;
/// The most files that are listed: a project that has more than this is not
/// made easier to search by listing all of them.
const MAX_FILES: usize = 5000;

/// What the picker shows now.
///
/// The first character of the box says: a `>` asks for the commands of the
/// editor, a `:` asks for a line, an `@` asks for a symbol in the open file, and anything else
/// asks for the files of the project. The character stays in the box, and
/// deleting it asks for the files again. This is what VS Code does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The files of the project.
    Files,
    /// The commands of the editor.
    Commands,
    /// A line of the file that is open.
    Line,
    Symbols,
}

/// What the picker wants the editor to do.
pub enum Command {
    /// Nothing.
    None,
    /// The picker is closed.
    Close,
    /// The file is opened.
    Open(PathBuf),
    /// The command with that id is run.
    Run(String),
    /// The caret goes to that line, and to that column of it when one is
    /// named.
    GoTo { line: u32, column: Option<u32> },
}

pub struct QuickOpen {
    input: RenameBox,
    roots: Vec<PathBuf>,
    files: Vec<PathBuf>,
    shown: Vec<usize>,
    selected: usize,
    worktree: Worktree,
    /// What git said is ignored, per root. Asking git is slower than walking
    /// the folders, so the answer is asked for once and kept: a refresh walks
    /// the folders again, it does not ask git again.
    git_ignored: Vec<Option<HashSet<String>>>,
    next_refresh: Instant,
    refresh: Option<Receiver<Vec<PathBuf>>>,
    /// The files that were opened lately, the newest first.
    ///
    /// They come before the others when nothing has been written: the person
    /// reaches for the same file every day.
    recent: Vec<PathBuf>,
    /// The commands of the editor, for the `>` in the box.
    ///
    /// It is the same list the command palette shows: the picker does not
    /// know about commands, it asks the panel of the commands for them.
    commands: Option<CommandPalette>,
    /// The lines of the file that is open, for the `:` in the box.
    line: Option<GotoLine>,
    symbols: Vec<SymbolEntry>,
    shown_symbols: Vec<usize>,
}

impl QuickOpen {
    #[cfg(test)]
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self::with_worktree_and_recent(roots, &Worktree::default(), Vec::new(), None)
    }

    pub fn with_worktree_and_recent(
        roots: Vec<PathBuf>,
        worktree: &Worktree,
        recent: Vec<PathBuf>,
        commands: Option<CommandPalette>,
    ) -> Self {
        let git_ignored: Vec<_> = roots
            .iter()
            .map(|root| ignore::ignored_by_git(root))
            .collect();
        let files = list_files(worktree, &roots, &git_ignored);
        let mut picker = Self {
            input: RenameBox::message("快速打开"),
            roots,
            files,
            shown: Vec::new(),
            selected: 0,
            worktree: worktree.clone(),
            git_ignored,
            next_refresh: Instant::now() + REFRESH_INTERVAL,
            refresh: None,
            recent,
            commands,
            line: None,
            symbols: Vec::new(),
            shown_symbols: Vec::new(),
        };
        // The files that were opened lately come first.
        picker.shown = picker.in_the_order_of_use();
        picker
    }

    /// Polls the background directory refresh. Returns true when the picker changed.
    pub fn poll_refresh(&mut self, now: Instant) -> bool {
        if let Some(refresh) = &self.refresh {
            let result = match refresh.try_recv() {
                Ok(files) => Some(files),
                Err(TryRecvError::Empty) => return false,
                Err(TryRecvError::Disconnected) => None,
            };
            self.refresh = None;
            self.next_refresh = now + REFRESH_INTERVAL;
            return result.is_some_and(|files| self.replace_files(files));
        }
        if now >= self.next_refresh {
            let roots = self.roots.clone();
            let worktree = self.worktree.clone();
            let git_ignored = self.git_ignored.clone();
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(list_files(&worktree, &roots, &git_ignored));
            });
            self.refresh = Some(receiver);
        }
        false
    }

    fn replace_files(&mut self, files: Vec<PathBuf>) -> bool {
        if files == self.files {
            return false;
        }
        let old_row = self.selected;
        let selected_path = self.shown().nth(old_row).cloned();
        self.files = files;
        if self.mode() != Mode::Files {
            return false;
        }
        self.filter();
        let restored_row = selected_path
            .and_then(|path| self.shown().position(|candidate| *candidate == path));
        self.selected = restored_row.unwrap_or_else(|| old_row.min(self.shown.len().saturating_sub(1)));
        true
    }

    pub fn shown(&self) -> impl Iterator<Item=&PathBuf> { self.shown.iter().filter_map(|i| self.files.get(*i)) }
    pub fn selected(&self) -> usize { self.selected }
    pub fn input(&self) -> &RenameBox { &self.input }

    /// What the box asks for now.
    ///
    /// The first character of the box says it: a `>` asks for the commands,
    /// a `:` for a line of the file that is open.
    pub fn mode(&self) -> Mode {
        match self.input.text().chars().next() {
            Some('>') => Mode::Commands,
            Some(':') => Mode::Line,
            Some('@') => Mode::Symbols,
            _ => Mode::Files,
        }
    }

    /// The name of the box, which says what it is asking for.
    pub fn label(&self) -> &'static str {
        match self.mode() {
            Mode::Files => "快速打开",
            Mode::Commands => "命令",
            Mode::Line => "跳到行",
            Mode::Symbols => "文件符号",
        }
    }

    /// The text the list is filtered by: the text **after** the prefix.
    ///
    /// The prefix stays in the box: the person sees what they asked for, and
    /// deleting it asks for something else.
    fn the_needle(&self) -> &str {
        let text = self.input.text();
        match self.mode() {
            Mode::Files => text,
            Mode::Commands => text.strip_prefix('>').unwrap_or(text),
            Mode::Line => text.strip_prefix(':').unwrap_or(text),
            Mode::Symbols => text.strip_prefix('@').unwrap_or(text),
        }
    }

    /// How many files the list has now.
    pub fn len(&self) -> usize {
        match self.mode() {
            Mode::Files => self.shown.len(),
            Mode::Commands => self
                .commands
                .as_ref()
                .map_or(0, |commands| commands.rows().len()),
            Mode::Line => self.line.as_ref().map_or(0, |line| line.len()),
            Mode::Symbols => self.shown_symbols.len(),
        }
    }

    /// Puts other text into the box.
    ///
    /// The first character says what the list shows: a `:` at the start asks
    /// for a line of the file that is open. The box of the jump to a line
    /// opens with it, so that the person is asked for a number and not for a
    /// file.
    pub fn set_the_text(&mut self, text: &str) {
        self.input.set_text(text);
        self.filter();
    }

    /// Whether the list has nothing to show.
    pub fn is_empty(&self) -> bool { self.len() == 0 }

    /// Puts the lines of the file that is open in the box.
    ///
    /// The lines are read by the editor: the picker knows nothing about the
    /// file, only about the numbers.
    pub fn set_the_lines(&mut self, lines: Vec<String>) {
        self.line = Some(GotoLine::new(lines));
        self.filter();
    }

    /// Whether the box has the lines of the file that is open.
    pub fn has_the_lines(&self) -> bool {
        self.line.is_some()
    }

    /// The file at that place in the list, counted from the top of the list.
    ///
    /// A click gives a place on the screen; the panel turns it into a place in
    /// the list with [`row_at`] and then asks for the path.
    pub fn path_at(&self, row: usize) -> Option<PathBuf> {
        self.shown.get(row).and_then(|index| self.files.get(*index)).cloned()
    }

    /// What is at that place in the list.
    ///
    /// It is a file, a command, or a line, according to what the box asks
    /// for.
    pub fn command_at(&self, row: usize) -> Command {
        match self.mode() {
            Mode::Files => self.path_at(row).map(Command::Open).unwrap_or(Command::None),
            Mode::Commands => self
                .commands
                .as_ref()
                .and_then(|commands| commands.command_at_row(row))
                .map(|command| Command::Run(command.id.clone()))
                .unwrap_or(Command::None),
            Mode::Line => self
                .line
                .as_ref()
                .and_then(|line| line.the_place_at(row))
                .map(|(line, column)| Command::GoTo { line, column })
                .unwrap_or(Command::None),
            Mode::Symbols => self.shown_symbols.get(row).map_or(Command::None, |&index| {
                let symbol = &self.symbols[index];
                Command::GoTo { line: symbol.line as u32, column: None }
            }),
        }
    }

    pub fn place(&self, path: &Path) -> String {
        self.roots.iter().find_map(|root| path.strip_prefix(root).ok())
            .unwrap_or(path).to_string_lossy().replace('\\', "/")
    }
    fn filter(&mut self) {
        match self.mode() {
            Mode::Files => self.filter_the_files(),
            Mode::Commands => {
                let needle = self.the_needle().to_owned();
                if let Some(commands) = self.commands.as_mut() {
                    commands.set_the_text(&needle);
                }
            }
            Mode::Line => {
                let needle = self.the_needle().to_owned();
                if let Some(line) = self.line.as_mut() {
                    line.set_the_text(&needle);
                }
            }
            Mode::Symbols => self.filter_symbols(),
        }
    }

    pub fn set_symbols(&mut self, symbols: Vec<SymbolEntry>) {
        self.symbols = symbols;
        self.filter_symbols();
    }

    fn filter_symbols(&mut self) {
        let needle = self.the_needle().trim().to_lowercase();
        self.shown_symbols = self.symbols.iter().enumerate()
            .filter(|(_, symbol)| symbol.name.to_lowercase().contains(&needle))
            .map(|(index, _)| index)
            .collect();
        self.selected = 0;
    }

    /// Keeps the files that hold what is written.
    fn filter_the_files(&mut self) {
        let query = self.input.text().trim();
        if query.is_empty() {
            // Nothing has been written: the files that were opened lately come
            // first, and the rest keep the order they were found in.
            self.shown = self.in_the_order_of_use();
            self.selected = 0;
            return;
        }
        let roots = &self.roots;
        let mut scored: Vec<(i32, usize)> = self
            .files
            .iter()
            .enumerate()
            .filter_map(|(index, path)| {
                let relative = roots
                    .iter()
                    .find_map(|root| path.strip_prefix(root).ok())
                    .unwrap_or(path);
                let relative = relative.to_string_lossy().replace('\\', "/");
                let score = crate::fuzzy::the_score_of(&relative, query)?;
                Some((score, index))
            })
            .collect();
        // The sort is stable: the files that match the word equally well keep
        // the order they were found in.
        scored.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
        self.shown = scored.into_iter().map(|(_, index)| index).collect();
        self.selected = 0;
    }

    /// The files in the order they are shown when nothing has been written.
    ///
    /// The files that were opened lately come first, the newest first. The
    /// rest keep the order they were found in.
    fn in_the_order_of_use(&self) -> Vec<usize> {
        let mut order: Vec<usize> = Vec::with_capacity(self.files.len());
        for path in &self.recent {
            if let Some(index) = self.files.iter().position(|file| file == path)
                && !order.contains(&index)
            {
                order.push(index);
            }
        }
        for index in 0..self.files.len() {
            if !order.contains(&index) {
                order.push(index);
            }
        }
        order
    }
    pub fn handle<T: AsRef<str>>(&mut self, key: &Key<T>, text: Option<&str>, control: bool) -> Command {
        match key {
            Key::Named(NamedKey::Escape) => return Command::Close,
            Key::Named(NamedKey::Enter) => return self.pick(),
            Key::Named(NamedKey::ArrowDown) => {
                self.move_down();
                return Command::None;
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.move_up();
                return Command::None;
            }
            _ => {}
        }
        self.input.handle_key(key, text, control);
        // The first character of the box says what the list shows, so the
        // list is filtered again: the person may have typed a `>` or a `:`.
        self.filter();
        Command::None
    }

    /// What the picked row means.
    fn pick(&self) -> Command {
        match self.mode() {
            Mode::Files => self
                .shown
                .get(self.selected)
                .and_then(|index| self.files.get(*index))
                .cloned()
                .map(Command::Open)
                .unwrap_or(Command::None),
            Mode::Commands => self
                .commands
                .as_ref()
                .and_then(|commands| commands.selected_command())
                .map(|command| Command::Run(command.id.clone()))
                .unwrap_or(Command::None),
            Mode::Line => self
                .line
                .as_ref()
                .and_then(|line| line.the_place())
                .map(|(line, column)| Command::GoTo { line, column })
                .unwrap_or(Command::None),
            Mode::Symbols => self.command_at(self.selected),
        }
    }

    /// Picks the row after this one.
    fn move_down(&mut self) {
        match self.mode() {
            Mode::Symbols => {
                if !self.shown_symbols.is_empty() {
                    self.selected = (self.selected + 1) % self.shown_symbols.len();
                }
            }
            Mode::Files => {
                if !self.shown.is_empty() {
                    self.selected = (self.selected + 1) % self.shown.len();
                }
            }
            Mode::Commands => {
                if let Some(commands) = self.commands.as_mut() {
                    commands.select_next();
                }
            }
            Mode::Line => {
                if let Some(line) = self.line.as_mut() {
                    line.select_next();
                }
            }
        }
    }

    /// Picks the row before this one.
    fn move_up(&mut self) {
        match self.mode() {
            Mode::Symbols => {
                if !self.shown_symbols.is_empty() {
                    self.selected = self.selected.checked_sub(1).unwrap_or(self.shown_symbols.len() - 1);
                }
            }
            Mode::Files => {
                if !self.shown.is_empty() {
                    self.selected = self.selected.checked_sub(1).unwrap_or(self.shown.len() - 1);
                }
            }
            Mode::Commands => {
                if let Some(commands) = self.commands.as_mut() {
                    commands.select_previous();
                }
            }
            Mode::Line => {
                if let Some(line) = self.line.as_mut() {
                    line.select_previous();
                }
            }
        }
    }
}

/// The files of the project that can be picked.
///
/// The list is the same project the explorer and the search see: the build
/// directories are left out, and so are the files that `.gitignore` (or git
/// itself) says are not part of the project. A picker that offered the logs of
/// the last check or the contents of `target` would hide the files a person is
/// looking for under things that are not source.
fn list_files(
    worktree: &Worktree,
    roots: &[PathBuf],
    git_ignored: &[Option<HashSet<String>>],
) -> Vec<PathBuf> {
    let mut ignored = tree::ignored_directories();
    // The directory is not part of the project, and it is big: walking it
    // would spend the walk on the history of the project instead of on the
    // project.
    ignored.push(".git".to_owned());
    let mut files = Vec::new();
    for (root, ignored_by_git) in roots.iter().zip(git_ignored) {
        collect(
            worktree,
            root,
            root,
            &IgnoreRules::new(),
            &ignored,
            ignored_by_git.as_ref(),
            &mut files,
        );
    }
    files.sort_by_cached_key(|path| (path.to_string_lossy().to_lowercase(), path.clone()));
    files.dedup();
    files
}

fn collect(
    worktree: &Worktree,
    root: &Path,
    folder: &Path,
    rules: &IgnoreRules,
    ignored: &[String],
    git_ignored: Option<&HashSet<String>>,
    out: &mut Vec<PathBuf>,
) {
    if out.len() >= MAX_FILES { return; }
    let mut rules = rules.clone();
    rules.read(folder);
    let Ok(entries) = worktree.entries(folder) else { return; };
    for entry in entries.iter() {
        let path = &entry.path;
        let relative = path
            .strip_prefix(root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        if entry.kind.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            let ignored_directory = format!("{relative}/");
            if tree::is_ignored_directory(name, ignored)
                || rules.is_ignored(path, true)
                || git_ignored.is_some_and(|set| set.contains(&ignored_directory))
            {
                continue;
            }
            collect(worktree, root, path, &rules, ignored, git_ignored, out);
        } else if entry.kind.is_file() {
            if git_ignored.is_some_and(|set| set.contains(&relative))
                || rules.is_ignored(path, false)
            {
                continue;
            }
            out.push(path.clone());
        }
        if out.len() >= MAX_FILES { break; }
    }
}

/// The place of the picker on the screen.
///
/// The picker is the same width as the panel of the commands and sits at the
/// top of the text, centered over the window. It is not put against the left
/// edge: there it would read as a submenu of the menu of the bar that happened
/// to be open.
fn panel_rect(viewport: Rect, body: Rect, rows: usize) -> Rect {
    let width = WIDTH
        .min((viewport.size.width - 40.0).max(200.0))
        .min(viewport.size.width);
    let height = HEADER_HEIGHT + rows.clamp(1, VISIBLE_ROWS) as f32 * ROW_HEIGHT + BOTTOM_PADDING;
    Rect::new(
        viewport.origin.x + (viewport.size.width - width) / 2.0,
        body.origin.y + TOP_GAP,
        width,
        height,
    )
}

/// The place of the picker on the screen, for the checks and for the drawing.
pub(crate) fn panel_bounds(viewport: Rect, body: Rect, panel: &QuickOpen) -> Rect {
    panel_rect(viewport, body, panel.len())
}

/// The first row of the list that is drawn.
fn first_row(panel: &QuickOpen) -> usize {
    match panel.mode() {
        Mode::Files | Mode::Symbols => panel.selected().saturating_sub(VISIBLE_ROWS - 1),
        Mode::Commands => panel
            .commands
            .as_ref()
            .map_or(0, |commands| commands.selected().saturating_sub(VISIBLE_ROWS - 1)),
        Mode::Line => panel
            .line
            .as_ref()
            .map_or(0, |line| line.selected().saturating_sub(VISIBLE_ROWS - 1)),
    }
}

/// The row of the list under that point, as a place in the whole list.
pub fn row_at(viewport: Rect, body: Rect, panel: &QuickOpen, point: Point) -> Option<usize> {
    let rect = panel_bounds(viewport, body, panel);
    let first = first_row(panel);
    let shown = panel.len().saturating_sub(first).min(VISIBLE_ROWS);
    if !rect.contains(point) || shown == 0 {
        return None;
    }
    let y = point.y - (rect.origin.y + HEADER_HEIGHT);
    if y < 0.0 {
        return None;
    }
    let row = (y / ROW_HEIGHT) as usize;
    (row < shown).then_some(first + row)
}

/// Whether that point is anywhere on the picker, list or not.
pub fn contains(viewport: Rect, body: Rect, panel: &QuickOpen, point: Point) -> bool {
    panel_bounds(viewport, body, panel).contains(point)
}

pub fn draw(scene: &mut FrameScene, viewport: Rect, body: Rect, panel: &QuickOpen, measurer: &mut dyn TextMeasurer, theme: &Palette) {
    let first = first_row(panel);
    let empty = panel.is_empty();
    let rect = panel_bounds(viewport, body, panel);
    // The box of the picker, and the ground it stands on.
    scene.push_overlay_quad(rect, theme.window.quick_input_background, viewport);
    // A line around the box: the box is over the text, and its edge is what
    // says where it ends.
    let border = theme.window.widget_border;
    scene.push_overlay_quad(Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0), border, viewport);
    scene.push_overlay_quad(Rect::new(rect.origin.x, rect.max_y() - 1.0, rect.size.width, 1.0), border, viewport);
    scene.push_overlay_quad(Rect::new(rect.origin.x, rect.origin.y, 1.0, rect.size.height), border, viewport);
    scene.push_overlay_quad(Rect::new(rect.max_x() - 1.0, rect.origin.y, 1.0, rect.size.height), border, viewport);
    draw_query(scene, rect, panel, measurer, theme);
    match panel.mode() {
        Mode::Files => draw_the_files(scene, viewport, rect, panel, first, measurer, theme),
        Mode::Commands => draw_the_commands(scene, viewport, rect, panel, first, measurer, theme),
        Mode::Line => draw_the_lines(scene, viewport, rect, panel, first, measurer, theme),
        Mode::Symbols => {
            let rows: Vec<_> = panel.shown_symbols.iter().skip(first).take(VISIBLE_ROWS)
                .map(|&index| {
                    let symbol = &panel.symbols[index];
                    (symbol.line, symbol.name.as_str())
                })
                .collect();
            crate::goto_line::draw_rows(scene, viewport, rect, rect.origin.y + HEADER_HEIGHT,
                &rows, panel.selected().saturating_sub(first), measurer, theme);
        }
    }
    if empty {
        let hint = match panel.mode() {
            Mode::Files => "没有匹配的文件",
            Mode::Commands => "没有匹配的命令",
            Mode::Line => "写下行的号",
            Mode::Symbols => "没有可显示的文件符号",
        };
        scene.push_overlay_text(hint.to_owned(), Rect::new(rect.origin.x + 12.0, rect.origin.y + HEADER_HEIGHT + 2.0, rect.size.width - 24.0, 20.0), TextStyle { clip: rect, color: theme.window.description_foreground, font_size: 13.0, line_height: 19.0, family: TextFamily::SansSerif });
    }
}

fn draw_query(
    scene: &mut FrameScene,
    rect: Rect,
    panel: &QuickOpen,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let input = panel.input();
    let label = panel.label();
    let query = format!("{label}  {}", input.text());
    let font_size = 14.0;
    let metrics = measurer.measure(&query, font_size);
    let caret = metrics.offset_at(label.len() + 2 + input.caret());
    let width = rect.size.width - 24.0;
    if width <= 1.0 {
        return;
    }
    let clip = Rect::new(rect.origin.x + 12.0, rect.origin.y + 9.0, width, 24.0);
    let scroll = (caret - (width - 1.0)).max(0.0);
    let text_x = clip.origin.x - scroll;
    scene.push_overlay_text(
        query,
        Rect::new(text_x, clip.origin.y, metrics.width.max(width) + 1.0, clip.size.height),
        TextStyle {
            clip,
            color: theme.window.quick_input_foreground,
            font_size,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    scene.push_overlay_quad(
        Rect::new(text_x + caret, clip.origin.y + 3.0, 1.0, 16.0),
        theme.window.quick_input_foreground,
        clip,
    );
}

/// Draws the files of the list.
fn draw_the_files(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    panel: &QuickOpen,
    first: usize,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let shown: Vec<_> = panel.shown().skip(first).take(VISIBLE_ROWS).collect();
    for (row, path) in shown.into_iter().enumerate() {
        let y = rect.origin.y + HEADER_HEIGHT + row as f32 * ROW_HEIGHT;
        // The row that is picked is the one that stands out.
        if first + row == panel.selected() { scene.push_overlay_quad(Rect::new(rect.origin.x + 1.0, y, rect.size.width - 2.0, ROW_HEIGHT), theme.window.quick_input_list_focus_background, viewport); }
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("?");
        scene.push_overlay_text(name.to_owned(), Rect::new(rect.origin.x + 12.0, y + 2.0, rect.size.width * 0.4, 20.0), TextStyle { clip: rect, color: theme.window.quick_input_foreground, font_size: 13.0, line_height: 19.0, family: TextFamily::SansSerif });
        // The place of the file is said quietly: it is the detail of the file.
        let place = panel.place(path); let measured = measurer.measure(&place, 12.0).width;
        scene.push_overlay_text(place, Rect::new(rect.max_x() - measured - 12.0, y + 3.0, measured, 18.0), TextStyle { clip: rect, color: theme.window.description_foreground, font_size: 12.0, line_height: 17.0, family: TextFamily::SansSerif });
    }
}

/// Draws the commands of the list.
///
/// It is the list the command palette draws: the picker does not know about
/// commands, it asks the panel of the commands for them.
fn draw_the_commands(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    panel: &QuickOpen,
    first: usize,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let Some(commands) = panel.commands.as_ref() else { return; };
    let rows = commands.rows();
    let rows = rows.into_iter().skip(first).collect::<Vec<_>>();
    crate::command_palette::draw_rows(
        scene,
        viewport,
        rect,
        &rows,
        commands.selected().saturating_sub(first),
        rect.origin.y + HEADER_HEIGHT,
        measurer,
        theme,
    );
}

/// Draws the lines of the file that is open.
fn draw_the_lines(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    panel: &QuickOpen,
    first: usize,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let Some(line) = panel.line.as_ref() else { return; };
    let rows = line.rows();
    let rows = rows.into_iter().skip(first).collect::<Vec<_>>();
    crate::goto_line::draw_rows(
        scene,
        viewport,
        rect,
        rect.origin.y + HEADER_HEIGHT,
        &rows,
        line.selected().saturating_sub(first),
        measurer,
        theme,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{CommandRegistry, Context};
    use crate::i18n::{self, Translator};
    use crate::when::ContextKeys;
    use std::fs;

    #[test]
    fn quick_open_keeps_a_long_query_caret_inside_the_header() {
        let mut panel = QuickOpen::new(Vec::new());
        let query = "符号".repeat(20);
        panel.handle(&Key::Character(query.as_str()), Some(&query), false);

        let rect = Rect::new(20.0, 10.0, 160.0, 90.0);
        let themes = crate::theme::builtin::registry();
        let theme = &themes.default_theme().palette;
        let mut measurer = mobius_ui::MonospaceMeasurer::new(8.0);
        let mut scene = FrameScene::default();
        draw_query(&mut scene, rect, &panel, &mut measurer, theme);
        let run = &scene.overlay_glyph_runs[0];
        assert!(run.bounds.origin.x < run.clip.origin.x);
        assert_eq!(scene.overlay_quads[0].bounds.max_x(), run.clip.max_x());

        panel.handle::<&str>(&Key::Named(NamedKey::Home), None, false);
        panel.handle::<&str>(&Key::Named(NamedKey::ArrowRight), None, false);
        let mut scene = FrameScene::default();
        draw_query(&mut scene, rect, &panel, &mut measurer, theme);
        let run = &scene.overlay_glyph_runs[0];
        assert_eq!(run.bounds.origin.x, run.clip.origin.x);
        let before_caret = panel.label().chars().count() + 2 + 1;
        assert_eq!(scene.overlay_quads[0].bounds.origin.x, run.clip.origin.x + before_caret as f32 * 8.0);
    }

    /// The panel of the commands, with the commands the checks need.
    fn commands() -> CommandPalette {
        let mut registry = CommandRegistry::new();
        registry
            .register(crate::commands::Command::new(
                "editor.format",
                "格式化文档",
                "编辑",
            ))
            .expect("the command is added");
        registry
            .register(crate::commands::Command::new(
                "terminal.open",
                "打开终端",
                "终端",
            ))
            .expect("the command is added");
        CommandPalette::open(
            &registry,
            &Context::default(),
            &ContextKeys::new(),
            &Translator::new(i18n::Locale::ZhCn),
            &[],
        )
    }

    #[test]
    fn typing_filters_files_and_enter_opens_the_pick() {
        let root = crate::testing::scratch_dir("quick-open-filter");
        fs::write(root.join("alpha.rs"), "").unwrap();
        fs::write(root.join("beta.rs"), "").unwrap();
        let mut panel = QuickOpen::new(vec![root.clone()]);

        panel.handle(&Key::Character("b"), Some("b"), false);

        let shown: Vec<_> = panel.shown().cloned().collect();
        assert_eq!(shown, vec![root.join("beta.rs")]);
        match panel.handle::<&str>(&Key::Named(NamedKey::Enter), None, false) {
            Command::Open(path) => assert_eq!(path, root.join("beta.rs")),
            _ => panic!("the picked file was not opened"),
        }
    }

    #[test]
    fn an_open_picker_refreshes_and_preserves_the_selected_path() {
        let root = crate::testing::scratch_dir("quick-open-refresh");
        let selected = root.join("b.txt");
        let renamed = root.join("d.txt");
        fs::write(&selected, "").unwrap();
        fs::write(root.join("c.txt"), "").unwrap();
        let mut panel = QuickOpen::new(vec![root.clone()]);
        panel.handle(&Key::Character("txt"), Some("txt"), false);

        fs::rename(root.join("c.txt"), &renamed).unwrap();
        fs::write(root.join("a.txt"), "").unwrap();
        fs::write(root.join("ignored.md"), "").unwrap();
        refresh_now(&mut panel);
        assert_eq!(panel.shown().nth(panel.selected()), Some(&selected));
        assert_eq!(panel.shown().count(), 3);
        assert_eq!(panel.shown().last(), Some(&renamed));

        fs::remove_file(&selected).unwrap();
        refresh_now(&mut panel);
        assert_eq!(panel.shown().nth(panel.selected()), Some(&renamed));
        assert_eq!(panel.input().text(), "txt");
    }

    fn refresh_now(panel: &mut QuickOpen) {
        assert!(!panel.poll_refresh(panel.next_refresh));
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if panel.poll_refresh(Instant::now()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("the picker did not receive an updated file list");
    }

    #[test]
    fn build_products_are_not_listed() {
        let root = crate::testing::scratch_dir("quick-open-ignored");
        fs::create_dir_all(root.join("target")).unwrap();
        fs::write(root.join("target/generated.rs"), "").unwrap();
        fs::write(root.join("main.rs"), "").unwrap();

        let panel = QuickOpen::new(vec![root.clone()]);
        let shown: Vec<_> = panel.shown().cloned().collect();

        assert_eq!(shown, vec![root.join("main.rs")]);
    }

    #[test]
    fn the_files_the_project_ignores_are_not_listed() {
        let root = crate::testing::scratch_dir("quick-open-gitignored");
        fs::write(root.join(".gitignore"), ".dev-logs/\n").unwrap();
        fs::create_dir_all(root.join(".dev-logs")).unwrap();
        fs::write(root.join(".dev-logs/check.log"), "").unwrap();
        fs::write(root.join("main.rs"), "").unwrap();

        let panel = QuickOpen::new(vec![root.clone()]);
        let shown: Vec<_> = panel.shown().cloned().collect();

        assert!(shown.contains(&root.join("main.rs")), "the source file is listed");
        assert!(
            !shown.iter().any(|path| path.components().any(|part| part.as_os_str() == ".dev-logs")),
            "the files of an ignored folder are not listed: {shown:?}"
        );
    }

    #[test]
    fn a_click_on_a_row_names_the_file_at_that_row() {
        let root = crate::testing::scratch_dir("quick-open-row");
        fs::write(root.join("a.txt"), "").unwrap();
        fs::write(root.join("b.txt"), "").unwrap();
        let panel = QuickOpen::new(vec![root.clone()]);
        let body = Rect::new(0.0, 80.0, 800.0, 600.0);
        let viewport = Rect::new(0.0, 0.0, 1024.0, 768.0);
        let rect = panel_rect(viewport, body, panel.len());

        // The first row is under the text that is written in.
        let point = Point { x: rect.origin.x + 20.0, y: rect.origin.y + HEADER_HEIGHT + ROW_HEIGHT / 2.0 };
        let row = row_at(viewport, body, &panel, point).expect("the first row is there");
        assert_eq!(panel.path_at(row), Some(root.join("a.txt")));

        // A click above the list is on the box, not on a file.
        assert_eq!(row_at(viewport, body, &panel, Point { x: point.x, y: rect.origin.y + 4.0 }), None);
        // A click outside the box is outside the picker.
        assert!(!contains(viewport, body, &panel, Point { x: 2.0, y: 2.0 }));
    }

    #[test]
    fn the_picker_is_centered_over_the_window() {
        let body = Rect::new(300.0, 80.0, 700.0, 600.0);
        let viewport = Rect::new(0.0, 0.0, 1600.0, 900.0);
        let rect = panel_rect(viewport, body, 3);

        assert_eq!(rect.size.width, WIDTH);
        assert_eq!(rect.origin.x, (1600.0 - WIDTH) / 2.0);
        assert!(rect.origin.x > body.origin.x + 100.0, "it is not glued to the left edge of the text");
    }

    #[test]
    fn the_letters_of_the_word_may_stand_apart() {
        let root = crate::testing::scratch_dir("quick-open-fuzzy");
        fs::write(root.join("zeta.rs"), "").unwrap();
        fs::write(root.join("alpha.rs"), "").unwrap();
        let mut panel = QuickOpen::new(vec![root.clone()]);

        // `zrs` is in `zeta.rs`, spread over it: the file is found even though
        // the letters do not stand next to each other.
        panel.handle(&Key::Character("zrs"), Some("zrs"), false);

        let shown: Vec<_> = panel.shown().cloned().collect();
        assert_eq!(shown, vec![root.join("zeta.rs")]);
    }

    #[test]
    fn the_files_that_were_opened_lately_come_first() {
        let root = crate::testing::scratch_dir("quick-open-recent");
        fs::write(root.join("alpha.rs"), "").unwrap();
        fs::write(root.join("beta.rs"), "").unwrap();
        let panel = QuickOpen::with_worktree_and_recent(
            vec![root.clone()],
            &Worktree::default(),
            vec![root.join("beta.rs")],
            None,
        );

        let shown: Vec<_> = panel.shown().cloned().collect();
        assert_eq!(
            shown,
            vec![root.join("beta.rs"), root.join("alpha.rs")],
            "the file that was opened lately comes first, the rest keep the order they were found in"
        );
    }

    #[test]
    fn the_greater_than_sign_asks_for_the_commands() {
        let root = crate::testing::scratch_dir("quick-open-commands");
        fs::write(root.join("alpha.rs"), "").unwrap();
        let mut panel = QuickOpen::with_worktree_and_recent(
            vec![root.clone()],
            &Worktree::default(),
            Vec::new(),
            Some(commands()),
        );

        panel.handle(&Key::Character(">"), Some(">"), false);

        assert_eq!(panel.mode(), Mode::Commands, "the box asks for the commands");
        let titles: Vec<String> = panel
            .commands
            .as_ref()
            .expect("the commands are there")
            .rows()
            .iter()
            .map(|row| row.command.title.clone())
            .collect();
        assert!(
            titles.contains(&"格式化文档".to_owned()),
            "the commands are listed: {titles:?}"
        );
    }

    #[test]
    fn the_text_after_the_prefix_is_what_the_list_is_filtered_by() {
        let root = crate::testing::scratch_dir("quick-open-commands-filter");
        fs::write(root.join("alpha.rs"), "").unwrap();
        let mut panel = QuickOpen::with_worktree_and_recent(
            vec![root.clone()],
            &Worktree::default(),
            Vec::new(),
            Some(commands()),
        );

        panel.handle(&Key::Character(">"), Some(">"), false);
        for letter in ["格", "式"] {
            panel.handle(&Key::Character(letter), Some(letter), false);
        }

        let titles: Vec<String> = panel
            .commands
            .as_ref()
            .expect("the commands are there")
            .rows()
            .iter()
            .map(|row| row.command.title.clone())
            .collect();
        assert_eq!(titles, vec!["格式化文档".to_owned()], "only the command that matches is listed");
    }

    #[test]
    fn deleting_the_prefix_asks_for_the_files_again() {
        let root = crate::testing::scratch_dir("quick-open-back-to-files");
        fs::write(root.join("alpha.rs"), "").unwrap();
        let mut panel = QuickOpen::with_worktree_and_recent(
            vec![root.clone()],
            &Worktree::default(),
            Vec::new(),
            Some(commands()),
        );

        panel.handle(&Key::Character(">"), Some(">"), false);
        assert_eq!(panel.mode(), Mode::Commands);

        panel.handle::<&str>(&Key::Named(NamedKey::Backspace), None, false);
        assert_eq!(
            panel.mode(),
            Mode::Files,
            "the files are asked for again when the prefix is deleted"
        );
    }

    #[test]
    fn quick_open_filters_symbols_and_returns_to_files() {
        let mut panel = QuickOpen::new(Vec::new());
        panel.handle(&Key::Character("@"), Some("@"), false);
        panel.handle(&Key::Character("beta"), Some("beta"), false);
        panel.set_symbols(
            [("Alpha", 2), ("Beta", 9)].into_iter().map(|(name, line)| SymbolEntry {
                path: PathBuf::from("module.rs"),
                name: name.to_owned(),
                kind: mobius_syntax::SymbolKind::Function,
                line,
                column: 1,
                depth: 0,
            }).collect(),
        );
        assert_eq!(panel.mode(), Mode::Symbols);
        assert!(matches!(panel.command_at(0), Command::GoTo { line: 9, .. }));
        assert!(matches!(panel.command_at(1), Command::None));
        assert!(matches!(panel.handle::<&str>(&Key::Named(NamedKey::Enter), None, false),
            Command::GoTo { line: 9, .. }));
        for _ in 0..5 {
            panel.handle::<&str>(&Key::Named(NamedKey::Backspace), None, false);
        }
        assert_eq!(panel.mode(), Mode::Files);
    }

    #[test]
    fn the_colon_asks_for_a_line_of_the_file_that_is_open() {
        let root = crate::testing::scratch_dir("quick-open-line");
        fs::write(root.join("alpha.rs"), "").unwrap();
        let mut panel = QuickOpen::new(vec![root.clone()]);

        panel.handle(&Key::Character(":"), Some(":"), false);
        assert_eq!(panel.mode(), Mode::Line, "the box asks for a line");
        panel.set_the_lines((1..=30).map(|number| format!("the line {number}")).collect());

        for digit in ["1", "2"] {
            panel.handle(&Key::Character(digit), Some(digit), false);
        }
        match panel.handle::<&str>(&Key::Named(NamedKey::Enter), None, false) {
            Command::GoTo { line, column } => {
                assert_eq!(line, 12, "the caret goes to the twelfth line");
                assert_eq!(column, None, "no column was named");
            }
            _ => panic!("the caret did not go to the line"),
        }
    }
}
