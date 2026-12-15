//! The panel that finds the symbols of the project.
//!
//! The search finds text; this finds the things that are **defined** — the
//! functions, the classes, the types — so that a person can write a name and
//! land on the line where it is made.
//!
//! The index is built on a thread of its own: a project with many files
//! takes a while to be walked, and the window has to stay alive while it
//! happens. The answer comes in through a channel, and the window collects
//! it once per frame, the way the answer of the search comes in.
//!
//! The filtering is done in the memory of the panel: the index is already
//! there, so writing one more letter does not make the project be walked
//! again.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use mobius_render::{FrameScene, Rect, Size, TextFamily, TextStyle};
use mobius_ui::TextMeasurer;
use mobius_workspace::index::{IndexOptions, SymbolEntry, SymbolIndex, index_in};
use winit::keyboard::{Key, NamedKey};

use crate::rename::RenameBox;
use crate::theme::Palette;

/// The width of the box.
const BOX_WIDTH: f32 = 560.0;
/// The height of the line the name is typed into.
const INPUT_HEIGHT: f32 = 40.0;
/// The height of one row of the list.
const ROW_HEIGHT: f32 = 22.0;
/// How many rows of the list are drawn at once.
const VISIBLE_ROWS: usize = 12;
/// The width of the column that says what the symbol is.
const KIND_WIDTH: f32 = 72.0;
/// The width of the column that says where the symbol is.
const PLACE_WIDTH: f32 = 240.0;

/// The keys the panel takes.
pub const HINT: &str = "↑↓ 挑符号 · Enter 打开 · 写名字过滤 · Esc 关掉";

/// What the panel says to the window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SymbolCommand {
    /// Nothing happened.
    None,
    /// The panel is to be closed.
    Close,
    /// The symbol that is picked is to be opened.
    Open(SymbolEntry),
}

/// How the place of a symbol is written.
///
/// The symbols of the project are spread over many files, so the file is
/// what matters. The symbols of one file all stand in the same file, so the
/// line is what matters there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceStyle {
    /// The file the symbol is in.
    File,
    /// The line the symbol is on.
    Line,
}

/// Where the symbols of the panel come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// The panel looks for the symbols of the project itself.
    ///
    /// The language server is asked first today; the variant names the
    /// panel's own index, so that the two sources stay distinguishable.
    #[allow(dead_code)]
    Project,
    /// The language server is asked for the symbols of the workspace.
    Server,
    /// The language server was asked for the symbols of one file.
    Outline,
}

/// The panel that lists the symbols of the project.
pub struct SymbolPanel {
    /// The box the name is typed into.
    box_: RenameBox,
    /// The folders that are looked in.
    roots: Vec<PathBuf>,
    /// The index of the symbols, once it has come.
    index: SymbolIndex,
    /// The places of the symbols that pass the filter.
    shown: Vec<usize>,
    /// Which one of them is picked.
    selected: usize,
    /// Whether the index is being built.
    running: bool,
    /// The channel the index comes in.
    answers: Option<Receiver<SymbolIndex>>,
    /// What is said about it.
    status: String,
    /// How the place of a symbol is written.
    place: PlaceStyle,
    /// Where the symbols come from.
    ///
    /// The project looks for them itself, on a thread of its own; the server
    /// is asked for them as well, and its answer is the better one.
    server: bool,
}

impl SymbolPanel {
    /// A panel that looks in the given folders.
    ///
    /// The index is built on a thread of its own, so the panel is there right
    /// away and the symbols come in a moment later.
    pub fn new(roots: Vec<PathBuf>) -> Self {
        Self::looking_in(roots, false)
    }

    pub fn new_with_wake(roots: Vec<PathBuf>, wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        Self::looking_with_wake(roots, false, None, Some(wake))
    }

    /// A panel that asks the language server for the symbols as well.
    ///
    /// The panel is **never empty**: the index of the project is built on a
    /// thread of its own, and its symbols are there while the server is
    /// thinking. The server knows the code better than the index does, so its
    /// answer replaces them when it comes — but only when it found something:
    /// an empty answer is not a reason to throw the symbols away.
    pub fn from_the_server(roots: Vec<PathBuf>) -> Self {
        Self::looking_in(roots, true)
    }

    pub fn from_the_server_with_wake(
        roots: Vec<PathBuf>,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::looking_with_wake(roots, true, None, Some(wake))
    }

    /// A panel that looks for the symbols itself, and maybe asks the server
    /// too.
    fn looking_in(roots: Vec<PathBuf>, server: bool) -> Self {
        Self::looking_with(roots, server, None)
    }

    /// A panel that looks in the given folders, with an index that is already
    /// there.
    ///
    /// The index is **refreshed** instead of being built again: only the
    /// files that changed are read, and the files that did not change are
    /// left alone.
    pub fn with_index(roots: Vec<PathBuf>, index: SymbolIndex) -> Self {
        Self::looking_with(roots, false, Some(index))
    }

    pub fn with_index_and_wake(
        roots: Vec<PathBuf>,
        index: SymbolIndex,
        wake: Arc<dyn Fn() + Send + Sync>,
    ) -> Self {
        Self::looking_with_wake(roots, false, Some(index), Some(wake))
    }

    /// A panel that looks in the given folders, with or without an index that
    /// is already there.
    fn looking_with(roots: Vec<PathBuf>, server: bool, index: Option<SymbolIndex>) -> Self {
        Self::looking_with_wake(roots, server, index, None)
    }

    fn looking_with_wake(
        roots: Vec<PathBuf>,
        server: bool,
        index: Option<SymbolIndex>,
        wake: Option<Arc<dyn Fn() + Send + Sync>>,
    ) -> Self {
        let (sender, answers) = channel();
        let where_ = roots.clone();
        // The thread is left to finish on its own: the panel may be gone by
        // then, and the answer is dropped then.
        std::thread::spawn(move || {
            let index = match index {
                Some(index) => index.refresh_in(&where_, IndexOptions::default()),
                None => index_in(&where_, IndexOptions::default()),
            };
            let _ = sender.send(index);
            if let Some(wake) = wake {
                wake();
            }
        });
        SymbolPanel {
            box_: RenameBox::message("符号"),
            roots,
            index: SymbolIndex::default(),
            shown: Vec::new(),
            selected: 0,
            running: true,
            answers: Some(answers),
            status: if server {
                "写名字找符号".to_owned()
            } else {
                "正在找符号…".to_owned()
            },
            place: PlaceStyle::File,
            server,
        }
    }

    /// A panel over symbols that are already known.
    ///
    /// The language server says which symbols there are, so the panel does
    /// not have to look for them itself: the symbols are there from the
    /// start.
    pub fn with_symbols(
        roots: Vec<PathBuf>,
        entries: Vec<SymbolEntry>,
        title: &str,
        source: Source,
        place: PlaceStyle,
    ) -> Self {
        let count = entries.len();
        let index = SymbolIndex {
            entries,
            ..SymbolIndex::default()
        };
        let mut panel = SymbolPanel {
            box_: RenameBox::message(title),
            roots,
            index,
            shown: Vec::new(),
            selected: 0,
            running: false,
            answers: None,
            status: String::new(),
            place,
            server: source == Source::Server,
        };
        panel.look_again();
        panel.status = format!("找到 {count} 个符号");
        panel
    }

    /// Whether the language server is the one that looks for the symbols.
    pub fn asks_the_server(&self) -> bool {
        self.server
    }

    /// The name that was typed into the panel.
    pub fn text(&self) -> &str {
        self.box_.text()
    }

    /// Puts the symbols the server found into the panel.
    ///
    /// The symbols of the server are the better ones: they replace the ones
    /// of the index. An empty answer does not replace them: the index may
    /// know symbols the server does not, and a list that is suddenly empty
    /// is worse than one that is a little old.
    ///
    /// An answer that has none of the name that is in the box does not
    /// replace them either. The server may not know the symbol that is
    /// being looked for — it may not know the project at all — and the
    /// person who wrote the name would see the list go empty and the symbol
    /// they are looking for with it.
    ///
    /// Returns whether the list changed, so that the window knows that it has
    /// to draw again.
    pub fn set_symbols(&mut self, entries: Vec<SymbolEntry>) -> bool {
        let count = entries.len();
        let name = self.box_.text().trim().to_owned();
        if !name.is_empty() && !has_the_name(&entries, &name) {
            // The answer does not have the name that is in the box: the
            // symbols that are there do have it, and they stay. The status
            // is not touched either: it says what the list holds.
            return false;
        }
        if count == 0 && !self.index.entries.is_empty() {
            self.status = "服务器没有找到符号".to_owned();
            return false;
        }
        self.index.entries = entries;
        self.look_again();
        if name.is_empty() {
            // With a name in the box the status of `look_again` is the one
            // that counts: it says how many of the symbols pass the filter.
            self.status = if count == 0 {
                "没有找到符号".to_owned()
            } else {
                format!("找到 {count} 个符号")
            };
        }
        true
    }

    /// The box the name is typed into.
    pub fn field(&self) -> &RenameBox {
        &self.box_
    }

    /// What is said about the panel.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// The symbols that pass the filter, in the order they are shown.
    pub fn shown(&self) -> Vec<&SymbolEntry> {
        self.shown
            .iter()
            .filter_map(|place| self.index.entries.get(*place))
            .collect()
    }

    /// The index the panel is holding.
    ///
    /// The window keeps it: the next look for symbols reads only the files
    /// that changed.
    pub fn index(&self) -> &SymbolIndex {
        &self.index
    }

    /// Which symbol is picked.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The symbol that is picked.
    pub fn selected_entry(&self) -> Option<&SymbolEntry> {
        self.shown
            .get(self.selected)
            .and_then(|place| self.index.entries.get(*place))
    }

    /// Picks the next symbol, going round to the first one.
    pub fn select_next(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = (self.selected + 1) % self.shown.len();
    }

    /// Picks the symbol before this one, going round to the last one.
    pub fn select_previous(&mut self) {
        if self.shown.is_empty() {
            return;
        }
        self.selected = if self.selected == 0 {
            self.shown.len() - 1
        } else {
            self.selected - 1
        };
    }

    /// Collects the index, if it has come.
    ///
    /// Returns whether something changed, so that the window knows that it
    /// has to draw again.
    pub fn pump(&mut self) -> bool {
        if !self.running {
            return false;
        }
        let Some(answers) = self.answers.as_ref() else {
            return false;
        };
        let Ok(index) = answers.try_recv() else {
            return false;
        };
        self.running = false;
        // The index of the panel may know less than the symbols that are
        // already there: the server knows the symbols of the file that is
        // open, the index knows the ones of the whole project. An index that
        // found nothing does not throw away the symbols that are already
        // there: the person who wrote a name would see the list empty, and
        // the symbol they are looking for would be gone.
        if index.entries.is_empty() && !self.index.entries.is_empty() {
            self.look_again();
            self.status = "没有找到别的符号".to_owned();
            return true;
        }
        self.index = index;
        self.look_again();
        self.status = if self.index.truncated {
            format!(
                "在 {} 个文件里找到 {} 个符号（太多了，只看前面这些）",
                self.index.files,
                self.index.entries.len()
            )
        } else if self.index.entries.is_empty() {
            format!("在 {} 个文件里没有找到符号", self.index.files)
        } else {
            format!(
                "在 {} 个文件里找到 {} 个符号",
                self.index.files,
                self.index.entries.len()
            )
        };
        true
    }

    /// The symbols that pass the filter are looked at again.
    fn look_again(&mut self) {
        self.shown = self.index.matching(self.box_.text());
        self.selected = 0;
        // The status says how many of the symbols pass the filter: the
        // person who wrote a name wants to know whether it found anything.
        let name = self.box_.text().trim();
        if name.is_empty() {
            return;
        }
        self.status = if self.shown.is_empty() {
            format!("没有找到叫 {name} 的符号")
        } else {
            format!("找到 {} 个叫 {name} 的符号", self.shown.len())
        };
    }

    /// Gives a key to the panel.
    ///
    /// The panel takes every key while it is open: a word that is typed into
    /// the document behind it is not a word the person is looking for.
    pub fn handle_key<T: AsRef<str>>(
        &mut self,
        key: &Key<T>,
        text: Option<&str>,
        control: bool,
    ) -> SymbolCommand {
        match key {
            Key::Named(NamedKey::Escape) => return SymbolCommand::Close,
            Key::Named(NamedKey::ArrowDown) => {
                self.select_next();
                return SymbolCommand::None;
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.select_previous();
                return SymbolCommand::None;
            }
            Key::Named(NamedKey::Enter) => {
                if self.running {
                    // The symbols that are there are the ones of the index
                    // that is still being built: opening one of them now
                    // would open the wrong place.
                    self.status = "还在找符号".to_owned();
                    return SymbolCommand::None;
                }
                return match self.selected_entry().cloned() {
                    Some(entry) => SymbolCommand::Open(entry),
                    None => {
                        let name = self.box_.text().trim().to_owned();
                        if name.is_empty() {
                            self.status = "还没有符号".to_owned();
                        } else {
                            self.status = format!("没有找到叫 {name} 的符号");
                        }
                        SymbolCommand::None
                    }
                };
            }
            Key::Named(NamedKey::Backspace) | Key::Named(NamedKey::Delete) => {
                self.box_.handle_key(key, text, control);
                self.look_again();
                return SymbolCommand::None;
            }
            Key::Character(character) if !control => {
                let character = character.as_ref();
                if character.chars().any(char::is_control) {
                    // The key did not produce text of its own; the text of
                    // the event is what the user typed.
                    match text.filter(|typed| !typed.chars().any(char::is_control)) {
                        Some(typed) => self.box_.type_text(typed),
                        None => return SymbolCommand::None,
                    }
                } else {
                    self.box_.type_text(character);
                }
                self.look_again();
                return SymbolCommand::None;
            }
            _ => {}
        }
        self.box_.handle_key(key, text, control);
        SymbolCommand::None
    }

    /// Where a symbol is, said the way the search says it: relative to the
    /// root it is in.
    pub fn place_of(&self, entry: &SymbolEntry) -> String {
        match self.place {
            PlaceStyle::Line => format!("第 {} 行", entry.line),
            PlaceStyle::File => {
                for root in &self.roots {
                    if let Ok(relative) = entry.path.strip_prefix(root) {
                        return relative.to_string_lossy().replace('\\', "/");
                    }
                }
                entry.path.to_string_lossy().replace('\\', "/")
            }
        }
    }
}

/// Whether one of the symbols has the name in it.
///
/// The rule is the rule of the index: a name that is at the start of the
/// name of a symbol matches it, and a name that is somewhere inside it
/// matches it too.
fn has_the_name(entries: &[SymbolEntry], name: &str) -> bool {
    let index = SymbolIndex {
        entries: entries.to_vec(),
        ..SymbolIndex::default()
    };
    !index.matching(name).is_empty()
}

/// The place of the box.
///
/// The box floats over the body of the document, so it is eight pixels from
/// the left of it and eight pixels below its top. It is not wider than the
/// body: the map of the document stands on the right of the body, and a box
/// that reaches over it covers the map.
fn box_rect(body: Rect, rows: usize) -> Rect {
    let width = BOX_WIDTH.min((body.size.width - 8.0).max(1.0));
    let height = INPUT_HEIGHT + rows.min(VISIBLE_ROWS) as f32 * ROW_HEIGHT + 8.0;
    Rect::new(body.origin.x + 8.0, body.origin.y + 8.0, width, height)
}

/// Draws the panel that lists the symbols.
pub fn draw_panel(
    scene: &mut FrameScene,
    _viewport: Rect,
    _size: Size,
    body: Rect,
    panel: &SymbolPanel,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The panel floats over the body of the document, and the body is what
    // it is cut against: the places of the panel are the places of the
    // window, and a cut that starts at the left of the window cuts the
    // panel short.
    let viewport = body;
    let shown = panel.shown();
    let rows = shown.len();
    let rect = box_rect(body, rows);

    // The ground of the panel, and the line on the top of it.
    scene.push_overlay_quad(rect, theme.window.list_background, viewport);
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );

    // The line the name is typed into.
    let label = panel.field().title();
    let label_width = measurer.measure(&label, 13.0).width;
    scene.push_overlay_text(
        label,
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 11.0,
            label_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            // The name of the box is said in the quiet colour of the theme.
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    let field = Rect::new(
        rect.origin.x + 16.0 + label_width,
        rect.origin.y + 8.0,
        (rect.size.width - label_width - 32.0).max(1.0),
        24.0,
    );
    scene.push_overlay_quad(field, theme.window.input_background, viewport);
    scene.push_overlay_quad(
        Rect::new(field.origin.x, field.origin.y, field.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );
    let text = panel.field().text();
    let before = text
        .get(..panel.field().caret().min(text.len()))
        .unwrap_or("");
    let width_before = measurer.measure(before, 14.0).width;
    scene.push_overlay_text(
        text.to_owned(),
        Rect::new(
            field.origin.x + 6.0,
            field.origin.y + 2.0,
            (field.size.width - 12.0).max(1.0),
            (field.size.height - 4.0).max(1.0),
        ),
        TextStyle {
            clip: field,
            color: theme.window.list_foreground,
            font_size: 14.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    // The caret: it stands after the text that was typed.
    scene.push_overlay_quad(
        Rect::new(
            field.origin.x + 6.0 + width_before + 1.0,
            field.origin.y + 4.0,
            1.5,
            (field.size.height - 8.0).max(1.0),
        ),
        theme.window.focus_border,
        field,
    );

    // The list of the symbols.
    let first = if rows > VISIBLE_ROWS {
        panel.selected().saturating_sub(VISIBLE_ROWS - 1)
    } else {
        0
    };
    for (row, entry) in shown.iter().enumerate().skip(first).take(VISIBLE_ROWS) {
        let y = rect.origin.y + INPUT_HEIGHT + 4.0 + row as f32 * ROW_HEIGHT;
        let picked = row == panel.selected();
        if picked {
            // The row that is picked is the one that stands out.
            scene.push_overlay_quad(
                Rect::new(
                    rect.origin.x + 4.0,
                    y,
                    (rect.size.width - 8.0).max(1.0),
                    ROW_HEIGHT,
                ),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        // A symbol that is inside another one is drawn a little to the
        // right: the shape of the file is the shape of the list.
        let indent = entry.depth as f32 * 14.0;
        scene.push_overlay_text(
            entry.name.clone(),
            Rect::new(
                rect.origin.x + 12.0 + indent,
                y + 1.0,
                (rect.size.width - KIND_WIDTH - PLACE_WIDTH - 24.0 - indent).max(1.0),
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The kind of the symbol is said in a softer colour: it is a detail
        // of the symbol, not the symbol itself.
        scene.push_overlay_text(
            entry.kind.name().to_owned(),
            Rect::new(
                rect.origin.x + 12.0 + rect.size.width - KIND_WIDTH - PLACE_WIDTH,
                y + 1.0,
                KIND_WIDTH,
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.text_soft,
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        scene.push_overlay_text(
            format!("{}:{}", panel.place_of(entry), entry.line),
            Rect::new(
                rect.origin.x + 12.0 + rect.size.width - PLACE_WIDTH,
                y + 1.0,
                PLACE_WIDTH,
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.description_foreground,
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel over a folder with a file in it.
    fn panel_of(name: &str) -> SymbolPanel {
        let folder = crate::testing::scratch_dir(name);
        std::fs::write(folder.join("a.rs"), "fn hello() {}\nfn goodbye() {}\n").expect("the file");
        SymbolPanel::new(vec![folder])
    }

    /// Waits for the index of the panel.
    fn wait(panel: &mut SymbolPanel) {
        for _ in 0..200 {
            if panel.pump() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the index came");
    }

    /// A key that is a character.
    fn character(letter: &str) -> Key<&'_ str> {
        Key::Character(letter)
    }

    /// A key that is a named key.
    fn named(key: NamedKey) -> Key<&'static str> {
        Key::Named(key)
    }

    #[test]
    fn the_panel_starts_with_the_index_being_built() {
        let panel = panel_of("symbol-panel-starting");
        assert!(panel.status().contains("正在找"), "got {}", panel.status());
    }

    #[test]
    fn a_finished_symbol_index_wakes_the_owner() {
        let folder = crate::testing::scratch_dir("symbol-panel-wake");
        std::fs::write(folder.join("a.rs"), "fn hello() {}\n").expect("the file");
        let (sender, receiver) = std::sync::mpsc::channel();
        let _panel = SymbolPanel::new_with_wake(
            vec![folder],
            Arc::new(move || {
                let _ = sender.send(());
            }),
        );

        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the symbol index wakes the owner");
    }

    #[test]
    fn the_symbols_of_the_project_are_in_the_panel() {
        let mut panel = panel_of("symbol-panel-found");
        wait(&mut panel);
        let names: Vec<&str> = panel
            .shown()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert!(names.contains(&"hello"), "{names:?}");
        assert!(names.contains(&"goodbye"), "{names:?}");
    }

    #[test]
    fn the_text_filters_the_symbols() {
        let mut panel = panel_of("symbol-panel-filter");
        wait(&mut panel);
        panel.handle_key(&character("g"), None, false);
        let names: Vec<&str> = panel
            .shown()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["goodbye"]);
    }

    /// A symbol of the answer of the server.
    fn symbol_of_the_server(name: &str) -> SymbolEntry {
        SymbolEntry {
            path: PathBuf::from("b.rs"),
            name: name.to_owned(),
            kind: mobius_syntax::SymbolKind::Function,
            line: 1,
            column: 1,
            depth: 0,
        }
    }

    #[test]
    fn the_answer_of_the_server_does_not_take_the_symbol_that_is_looked_for_away() {
        let mut panel = panel_of("symbol-panel-server");
        wait(&mut panel);
        panel.handle_key(&character("g"), None, false);

        // The server answers with a symbol that is not the one that is being
        // looked for: the symbol that is there stays.
        assert!(
            !panel.set_symbols(vec![symbol_of_the_server("alpha")]),
            "the list did not change"
        );
        let names: Vec<&str> = panel
            .shown()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(
            names,
            vec!["goodbye"],
            "the symbol that matches is still there"
        );
        assert!(
            panel.status().contains("找到 1 个"),
            "the status says what the list holds, got {}",
            panel.status()
        );
    }

    #[test]
    fn the_answer_of_the_server_takes_the_place_of_the_symbols_that_match() {
        let mut panel = panel_of("symbol-panel-server-match");
        wait(&mut panel);
        panel.handle_key(&character("g"), None, false);

        assert!(
            panel.set_symbols(vec![symbol_of_the_server("goodbye_again")]),
            "the list changed"
        );
        let names: Vec<&str> = panel
            .shown()
            .iter()
            .map(|entry| entry.name.as_str())
            .collect();
        assert_eq!(names, vec!["goodbye_again"]);
    }

    #[test]
    fn the_symbols_are_picked_one_after_the_other() {
        let mut panel = panel_of("symbol-panel-pick");
        wait(&mut panel);
        assert_eq!(panel.selected(), 0);
        panel.select_next();
        assert_eq!(panel.selected(), 1);
        panel.select_previous();
        assert_eq!(panel.selected(), 0);
    }

    #[test]
    fn the_enter_key_opens_the_symbol_that_is_picked() {
        let mut panel = panel_of("symbol-panel-enter");
        wait(&mut panel);
        let command = panel.handle_key(&named(NamedKey::Enter), None, false);
        match command {
            SymbolCommand::Open(entry) => assert_eq!(entry.line, 1),
            other => panic!("the symbol is opened, got {other:?}"),
        }
    }

    #[test]
    fn the_escape_key_closes_the_panel() {
        let mut panel = panel_of("symbol-panel-escape");
        wait(&mut panel);
        let command = panel.handle_key(&named(NamedKey::Escape), None, false);
        assert_eq!(command, SymbolCommand::Close);
    }

    #[test]
    fn a_name_that_is_not_there_is_said_out_loud() {
        let mut panel = panel_of("symbol-panel-not-found");
        wait(&mut panel);
        panel.handle_key(&character("z"), None, false);
        let command = panel.handle_key(&named(NamedKey::Enter), None, false);
        assert_eq!(command, SymbolCommand::None);
        assert!(
            panel.status().contains("没有找到"),
            "got {}",
            panel.status()
        );
    }

    #[test]
    fn the_panel_says_how_many_symbols_it_found() {
        let mut panel = panel_of("symbol-panel-status");
        wait(&mut panel);
        assert!(
            panel.status().contains("找到 2 个符号"),
            "got {}",
            panel.status()
        );
    }
}
