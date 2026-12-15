//! The panel that finds text in the files of the project.
//!
//! The search runs on a thread of its own: a project with many files takes
//! a while to be walked, and the window has to stay alive while it happens.
//! The answer comes in through a channel, and the window collects it once
//! per frame, the way the output of the task is collected.
//!
//! The panel covers the window, the way the panel of the changes does: it is
//! a thing the user works in for a moment, and the text of the document is
//! not what they are looking at while it is open.

use std::{
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        mpsc::{Receiver, channel},
    },
};

use mobius_render::{FrameScene, Layer, Point, Rect, Size, TextFamily, TextStyle};
use mobius_ui::TextMeasurer;
use mobius_workspace::search::{SearchHit, SearchIndex, SearchOptions, SearchResults};
use mobius_workspace::semantic::SemanticIndex;
use winit::keyboard::{Key, NamedKey};

use crate::gpu_gate::GpuGate;
use crate::key_letter;
use crate::rename::RenameBox;
use crate::theme::Palette;

/// The index of the files of the project, shared with the window.
///
/// The window holds one of these and every panel of the search gets it: an
/// index that is made for one search is thrown away with the panel, and the
/// next search would read every file of the project all over again.
pub type SharedIndex = Arc<Mutex<Option<SearchIndex>>>;

/// The index of the project in vectors, shared with the window.
///
/// It is shared for the same reason as the index of the files: making it
/// takes a vector for every block of every file of the project, and that is
/// not worth doing twice.
///
/// It is also **written down**, so that the next run of the editor does not
/// have to read the whole project again. The index is written on a thread of
/// its own, so the reason it could not be written waits here until the
/// window asks for it.
#[derive(Clone, Default)]
pub struct SharedSemanticIndex {
    /// The index itself, when there is one.
    inner: Arc<Mutex<Option<SemanticIndex>>>,
    /// Why the index could not be written down, when it could not.
    problem: Arc<Mutex<Option<String>>>,
    /// The work that was done, for the telemetry.
    ///
    /// The index is built on a thread of its own, and the thread does not
    /// have the window: the facts of the work wait here until the window
    /// takes them and writes them down.
    works: Arc<Mutex<Vec<crate::telemetry::Work>>>,
}

impl SharedSemanticIndex {
    /// The shared index, with an index in it or without one.
    pub fn of(index: Option<SemanticIndex>) -> Self {
        Self {
            inner: Arc::new(Mutex::new(index)),
            problem: Arc::new(Mutex::new(None)),
            works: Arc::new(Mutex::new(Vec::new())),
        }
    }

    /// The index, with the lock on it.
    pub fn lock(&self) -> std::sync::MutexGuard<'_, Option<SemanticIndex>> {
        self.inner.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Says why the index could not be written down.
    pub fn say_the_problem(&self, problem: Option<String>) {
        let mut slot = self
            .problem
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *slot = problem;
    }

    /// The problem the index had, and forgets it.
    pub fn take_the_problem(&self) -> Option<String> {
        let mut slot = self
            .problem
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        slot.take()
    }

    /// Says that a piece of work was done.
    pub fn say_the_work(&self, work: crate::telemetry::Work) {
        let mut slot = self.works.lock().unwrap_or_else(|error| error.into_inner());
        slot.push(work);
    }

    /// The work that was done, and forgets it.
    pub fn take_the_works(&self) -> Vec<crate::telemetry::Work> {
        let mut slot = self.works.lock().unwrap_or_else(|error| error.into_inner());
        std::mem::take(&mut *slot)
    }
}

/// The place of the box, from the left of the window.
const BOX_LEFT: f32 = 16.0;

/// The GPU time of reading one file and turning it into vectors, in
/// milliseconds.
///
/// It is what the background layer is charged for every file of the project
/// that the index reads.
pub const INDEX_FILE_COST_MS: f32 = 1.0;
/// The place of the box, from the top of the window.
const BOX_TOP: f32 = 16.0;
/// The width of the box.
const BOX_WIDTH: f32 = 640.0;
/// The height of the box.
const BOX_HEIGHT: f32 = 40.0;
/// The place of the list of the places, from the top of the window.
const LIST_TOP: f32 = 66.0;
/// The place of the box of the replacement, from the top of the window.
const REPLACE_TOP: f32 = BOX_TOP + BOX_HEIGHT + 8.0;
/// The gap between the box of the text and the box of the replacement.
const BOX_GAP: f32 = 8.0;
/// How much lower the list is when the panel replaces as well as finds.
const REPLACE_ROOM: f32 = 48.0;
/// The height of one row of the list of the places.
const ROW_HEIGHT: f32 = 22.0;
/// The width of the column that says where the place is.
const PLACE_WIDTH: f32 = 300.0;

/// The width of one button that turns a rule on and off.
const TOGGLE_WIDTH: f32 = 34.0;
/// The gap between the buttons.
const TOGGLE_GAP: f32 = 6.0;

/// The keys the panel takes.
pub const HINT: &str = "↑↓ 选结果 · Enter 打开 · Alt+G 折叠 · Alt+C 大小写 · Alt+W 全词 · Alt+R 正则 · Alt+S 按意思找 · Alt+P 路径 · Alt+T 类型";

/// The keys the panel takes, when it replaces as well as finds.
pub const REPLACE_HINT: &str = "↑↓ 选结果 · Alt+G 折叠 · Alt+C 大小写 · Alt+W 全词 · Alt+R 正则 · Alt+S 按意思找 · Alt+P 路径 · Alt+T 类型 · 替换栏 Enter 预览";

/// Where the focus of the panel is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFocus {
    /// The text that is looked for is being written.
    Input,
    /// The list of the places is being picked from.
    Results,
    /// The text that replaces what was found is being written.
    Replace,
    Path,
    /// The kinds of file that are looked for are being written.
    Type,
}

/// What the panel wants the window to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SearchCommand {
    /// Nothing outside the panel has to happen.
    None,
    /// The panel is closed.
    Close,
    /// The file of the place that is picked is to be opened.
    Open(SearchHit),
    /// Everything that was found is to be replaced by something else.
    ReplaceAll {
        /// The text that was looked for.
        needle: String,
        /// The text that takes its place.
        replacement: String,
    },
}

/// The panel that finds text in the files of the project.
pub struct SearchPanel {
    /// The box the text is written in.
    box_: RenameBox,
    /// The box the replacement is written in.
    ///
    /// It is only shown when the panel replaces as well as finds.
    replace: RenameBox,
    /// Whether the panel replaces as well as finds.
    replacing: bool,
    /// Whether the case of the letters counts.
    ///
    /// It does not count by default: the person who looks for `needle` is
    /// looking for `Needle` too.
    case_sensitive: bool,
    /// Whether the panel looks for the meaning of the words and not for the
    /// words themselves.
    ///
    /// A sentence is turned into a vector, and the blocks of the project
    /// that are nearest to it are the ones that are shown. The rules of the
    /// text search do not apply to it: a sentence is neither a whole word
    /// nor a regular expression.
    semantic: bool,
    /// The name of the backend that answered the last search by meaning.
    ///
    /// It is said out loud, because a search by meaning is only as good as
    /// the model that answered it, and there is a backend that is not a model
    /// at all.
    semantic_backend: String,
    /// Where the model of the vectors is.
    ///
    /// The endpoints of the person come first: what the person wrote down in
    /// the settings of the editor is what they meant.
    configured: mobius_inference::Configured,
    /// Whether the text has to be a whole word.
    ///
    /// It does not have to be by default: `cat` is found in `catalog` too.
    whole_word: bool,
    regex: bool,
    show_path: bool,
    path: RenameBox,
    /// The kinds of file that are looked for.
    ///
    /// The filter is the ending of the files, separated by commas: `rs,md`
    /// keeps the Rust files and the Markdown files. The places of the other
    /// kinds of file are not shown, and they are not replaced either.
    type_filter: RenameBox,
    /// Whether the box of the kinds of file is shown.
    show_type: bool,
    /// The places the text was found, before the kinds of file are looked at.
    ///
    /// The filter of the kinds of file is put on the list that is shown, not
    /// on the search itself: changing the filter does not make the editor
    /// walk the project all over again.
    all_hits: Vec<SearchHit>,
    /// Whether a search has been made.
    ///
    /// The status of the panel is only talked about after a search: before
    /// that the panel says what is to be done, not what was found.
    searched: bool,
    /// Whether the last search stopped because there were too many places.
    truncated: bool,
    /// The error of the last search, if it had one.
    search_error: Option<String>,
    /// The roots of the project that is searched.
    ///
    /// A workspace can name more than one folder, and the search looks in all
    /// of them.
    roots: Vec<PathBuf>,
    /// The index of the files of the project.
    ///
    /// It is shared with the window: an index is worth more than one search.
    /// The second search of the same project reads the files that changed and
    /// leaves the others alone.
    index: SharedIndex,
    /// The index of the project in vectors.
    ///
    /// It is shared with the window for the same reason as the index of the
    /// files: making it takes a vector for every block of every file, and
    /// that is not worth doing twice.
    semantic_index: SharedSemanticIndex,
    /// The places the text was found.
    hits: Vec<SearchHit>,
    collapsed: std::collections::HashSet<PathBuf>,
    /// Which place is picked, counted from the first one.
    selected: usize,
    /// Where the focus is.
    focus: SearchFocus,
    /// What the panel says about the search.
    status: String,
    /// Whether a search is running.
    running: bool,
    text_query: Option<(String, SearchOptions)>,
    refresh_pending: Vec<mobius_workspace::dirwatch::TreeChange>,
    next_reconcile: Option<std::time::Instant>,
    /// Where the answer of the thread comes in.
    answers: Option<Receiver<Option<SearchResults>>>,
    /// The door between the index and the device.
    ///
    /// The index of the project is background work: it asks the scheduler of
    /// the device whether it may read another file, and it waits when the
    /// frame has no room.
    gate: GpuGate,
    /// Wakes the owner after a background search answer has been queued.
    wake: Option<Arc<dyn Fn() + Send + Sync>>,
}

impl SearchPanel {
    /// Opens the panel over the projects rooted at the given folders.
    ///
    /// A workspace can name more than one folder, and a search in it has to
    /// look in all of them. The text that was looked for last time is in the
    /// box already: the person who searches twice does not want to type it
    /// twice.
    pub fn new(roots: Vec<PathBuf>, needle: &str) -> Self {
        Self::open(roots, needle, false)
    }

    /// Opens the panel over the projects rooted at the given folders, to
    /// replace as well as to find.
    ///
    /// The box of the replacement is there from the start: the person who
    /// wants to replace knows what they want to replace it with.
    pub fn with_replace(roots: Vec<PathBuf>, needle: &str) -> Self {
        Self::open(roots, needle, true)
    }

    /// Opens the panel, with or without the box of the replacement.
    fn open(roots: Vec<PathBuf>, needle: &str, replacing: bool) -> Self {
        let mut box_ = RenameBox::message("查找");
        if !needle.is_empty() {
            box_.set_text(needle);
        }
        SearchPanel {
            box_,
            replace: RenameBox::message("替换"),
            replacing,
            case_sensitive: false,
            semantic: false,
            semantic_backend: String::new(),
            configured: mobius_inference::Configured::default(),
            whole_word: false,
            regex: false,
            show_path: false,
            path: RenameBox::message("路径包含"),
            type_filter: RenameBox::message("类型"),
            show_type: false,
            all_hits: Vec::new(),
            searched: false,
            truncated: false,
            search_error: None,
            roots,
            index: SharedIndex::default(),
            semantic_index: SharedSemanticIndex::default(),
            gate: GpuGate::open(),
            hits: Vec::new(),
            collapsed: Default::default(),
            selected: 0,
            focus: SearchFocus::Input,
            status: if replacing {
                "写要找的文字，回车开始找；Tab 换到替换那一栏".to_owned()
            } else {
                "写要找的文字，回车开始找".to_owned()
            },
            running: false,
            text_query: None,
            refresh_pending: Vec::new(),
            next_reconcile: None,
            answers: None,
            wake: None,
        }
    }

    /// Installs the callback that wakes the owner when search results arrive.
    pub fn set_wake(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        self.wake = Some(wake);
    }

    /// The text that replaces what was found.
    pub fn replacement(&self) -> &str {
        self.replace.text()
    }

    /// The box the replacement is written in, for the window to draw.
    pub fn replace_field(&self) -> &RenameBox {
        &self.replace
    }

    /// Whether the panel replaces as well as finds.
    pub fn is_replacing(&self) -> bool {
        self.replacing
    }

    /// Whether a search has been made.
    ///
    /// The places that are shown are only about the search that was made: the
    /// window keeps them when the panel is closed, and it does not throw
    /// away the places of another kind of search.
    pub fn has_searched(&self) -> bool {
        self.searched
    }

    /// Whether the case of the letters counts.
    pub fn is_case_sensitive(&self) -> bool {
        self.case_sensitive
    }

    /// Whether the text has to be a whole word.
    pub fn is_whole_word(&self) -> bool {
        self.whole_word
    }

    pub fn is_regex(&self) -> bool {
        self.regex
    }

    /// Turns the case sensitivity on or off, and looks for the text again.
    ///
    /// The search runs again: the places that were found with the other rule
    /// are not the places of this one.
    pub fn toggle_case_sensitive(&mut self) {
        self.case_sensitive = !self.case_sensitive;
        self.look_again();
    }

    /// Turns the whole word rule on or off, and looks for the text again.
    pub fn toggle_whole_word(&mut self) {
        self.whole_word = !self.whole_word;
        self.look_again();
    }

    /// Whether the panel looks for the meaning of the words.
    pub fn is_semantic(&self) -> bool {
        self.semantic
    }

    /// Turns the search by meaning on or off, and looks again.
    ///
    /// The rules of the text search do not apply to a search by meaning: a
    /// sentence is neither a whole word nor a regular expression. They are
    /// put aside while it is on, and they come back when it is off again.
    pub fn toggle_semantic(&mut self) {
        self.semantic = !self.semantic;
        self.look_again();
    }

    /// Looks for the text again, when there is text to look for.
    ///
    /// The rule is remembered even when there is nothing to look for: the
    /// next search uses it.
    fn look_again(&mut self) {
        if self.box_.text().trim().is_empty() {
            return;
        }
        self.start_search();
    }

    /// What the rules of the search are, in words.
    ///
    /// The rules that are in force are said out loud: a search that finds
    /// less than the person expects is because of a rule they did not see.
    fn rules_of(&self) -> String {
        let mut rules: Vec<String> = Vec::new();
        if self.semantic {
            // A search by meaning has no rules of the text search: the
            // sentence in the box is the whole of what was asked for.
            rules.push("按意思找".to_owned());
        } else {
            if self.case_sensitive {
                rules.push("区分大小写".to_owned());
            }
            if self.whole_word {
                rules.push("全字".to_owned());
            }
            if self.regex {
                rules.push("正则".to_owned());
            }
        }
        let kinds = self.wanted_kinds();
        if !kinds.is_empty() {
            rules.push(format!("类型 {kinds}"));
        }
        if rules.is_empty() {
            return String::new();
        }
        format!("（{}）", rules.join(" · "))
    }

    /// Keeps the places that are in a file of a kind the person wants.
    ///
    /// The filter is put on the list that is shown, not on the search: a
    /// person who changes the kinds of file does not make the editor walk the
    /// project all over again.
    fn filter_the_hits(&mut self) {
        let wanted = self.wanted_kinds();
        self.hits = self
            .all_hits
            .iter()
            .filter(|hit| keeps_the_kind(&wanted, hit))
            .cloned()
            .collect();
        self.selected = 0;
        if self.searched {
            // The number of places that are shown changed: the person is told
            // how many are left, or that there are none.
            self.tell_what_was_found();
        }
    }

    /// The kinds of file that are kept, if the box of them is shown.
    ///
    /// A box that is hidden keeps nothing: the filter is only in force while
    /// the person can see it.
    fn wanted_kinds(&self) -> String {
        if !self.show_type {
            return String::new();
        }
        self.type_filter.text().trim().to_owned()
    }

    /// Puts the kinds of file on the places that were found.
    ///
    /// Nothing happens unless the box of the kinds of file is the one being
    /// written in: the list of the places is not touched by anything else.
    fn filter_the_hits_if_the_kinds_are_being_written(&mut self) {
        if self.focus == SearchFocus::Type {
            self.filter_the_hits();
        }
    }

    /// The keys the panel takes, said at the bottom of it.
    pub fn hint(&self) -> &'static str {
        if self.replacing { REPLACE_HINT } else { HINT }
    }

    /// The text that is looked for.
    pub fn needle(&self) -> &str {
        self.box_.text()
    }

    /// The box the text is written in, for the window to draw.
    pub fn field(&self) -> &RenameBox {
        &self.box_
    }

    /// Adds text at the caret of the text that is being written.
    ///
    /// The text that an input method composes goes into the box that has the
    /// focus, not into the document behind it.
    pub fn type_text(&mut self, text: &str) {
        match self.focus {
            SearchFocus::Replace => self.replace.type_text(text),
            SearchFocus::Path => self.path.type_text(text),
            SearchFocus::Type => self.type_filter.type_text(text),
            _ => self.box_.type_text(text),
        }
        // The kinds of file are written one letter at a time: the list of the
        // places follows the letters as they are written.
        self.filter_the_hits_if_the_kinds_are_being_written();
    }

    /// The box that has the focus.
    fn focused(&mut self) -> &mut RenameBox {
        match self.focus {
            SearchFocus::Replace => &mut self.replace,
            SearchFocus::Path => &mut self.path,
            SearchFocus::Type => &mut self.type_filter,
            _ => &mut self.box_,
        }
    }

    /// The root the file is in, if it is in one of the roots.
    ///
    /// The root that holds the file the longest is the one that is named: a
    /// folder inside another folder of the same workspace is shown with the
    /// path inside the folder that is inside.
    pub fn root_of(&self, path: &Path) -> Option<&Path> {
        self.roots
            .iter()
            .filter(|root| is_inside(root, path))
            .max_by_key(|root| root.components().count())
            .map(|root| root.as_path())
    }

    /// Shares the index of the files with the window.
    ///
    /// The index is worth more than one search: the second search of the same
    /// project reads the files that changed and leaves the others alone.
    pub fn share_the_index(&mut self, index: SharedIndex) {
        self.index = index;
    }

    /// Shares the index of the project in vectors with the window.
    ///
    /// The index is worth more than one search: making it takes a vector for
    /// every block of every file of the project.
    pub fn share_the_semantic_index(&mut self, index: SharedSemanticIndex) {
        self.semantic_index = index;
    }

    /// Puts the door of the device in.
    ///
    /// The index of the project is background work: it asks the scheduler
    /// before it reads another file, and it waits when the frame has no room
    /// for it.
    pub fn set_gate(&mut self, gate: GpuGate) {
        self.gate = gate;
    }

    /// Says where the model of the vectors is.
    ///
    /// The endpoints of the person come first: what the person wrote down in
    /// the settings of the editor is what they meant.
    pub fn set_the_configured_endpoints(&mut self, configured: mobius_inference::Configured) {
        self.configured = configured;
    }

    /// The places the text was found.
    pub fn hits(&self) -> &[SearchHit] {
        &self.hits
    }

    /// Clears the visible answer without throwing away the project indexes or
    /// the query. This mirrors VS Code's "Clear Search Results" action: the
    /// same query can be run again without rebuilding the index.
    pub fn clear_results(&mut self) {
        self.all_hits.clear();
        self.hits.clear();
        self.selected = 0;
        self.searched = false;
        self.truncated = false;
        self.search_error = None;
        self.status = "按 Enter 搜索".to_owned();
    }

    /// Which place is picked.
    pub fn selected(&self) -> usize {
        self.selected
    }

    /// The place that is picked.
    pub fn selected_hit(&self) -> Option<&SearchHit> {
        self.hits.get(self.selected)
    }

    /// Where the focus is.
    pub fn focus(&self) -> SearchFocus {
        self.focus
    }

    /// What the panel says about the search.
    pub fn status(&self) -> &str {
        &self.status
    }

    /// Whether a search is running.
    pub fn is_running(&self) -> bool {
        self.running
    }

    /// Where the place is, in words: the path inside the project, and the line.
    pub fn place_of(&self, hit: &SearchHit) -> String {
        let path = match self.root_of(&hit.path) {
            Some(root) => hit.path.strip_prefix(root).unwrap_or(&hit.path),
            None => hit.path.as_path(),
        };
        format!("{}:{}", path.display(), hit.line)
    }

    /// Picks the next place, going round to the first one.
    pub fn select_next(&mut self) {
        let visible = self.visible_hits();
        if let Some(position) = visible.iter().position(|index| *index == self.selected) {
            self.selected = visible[(position + 1) % visible.len()];
        }
    }

    /// Picks the place before this one, going round to the last one.
    pub fn select_previous(&mut self) {
        let visible = self.visible_hits();
        if let Some(position) = visible.iter().position(|index| *index == self.selected) {
            self.selected = visible[(position + visible.len() - 1) % visible.len()];
        }
    }

    fn visible_hits(&self) -> Vec<usize> {
        let mut seen = std::collections::HashSet::new();
        self.hits
            .iter()
            .enumerate()
            .filter_map(|(index, hit)| {
                (!self.collapsed.contains(&hit.path) || seen.insert(&hit.path)).then_some(index)
            })
            .collect()
    }

    fn toggle_selected_file(&mut self) {
        let Some(path) = self.selected_hit().map(|hit| hit.path.clone()) else {
            return;
        };
        if !self.collapsed.remove(&path) {
            self.selected = self
                .hits
                .iter()
                .position(|hit| hit.path == path)
                .unwrap_or(self.selected);
            self.collapsed.insert(path);
        }
    }

    /// Starts the search.
    ///
    /// The search runs on a thread of its own; the answer comes in later.
    /// Returns whether the search was started: an empty text is not searched
    /// for.
    pub fn start_search(&mut self) -> bool {
        self.refresh_pending.clear();
        self.start_search_with(None, false)
    }

    pub(crate) fn has_no_roots(&self) -> bool {
        self.roots.is_empty()
    }

    pub(crate) fn set_initial_roots(&mut self, roots: Vec<PathBuf>) {
        debug_assert!(self.has_no_roots());
        self.roots = roots;
    }

    fn start_search_with(&mut self, modified: Option<Vec<PathBuf>>, automatic: bool) -> bool {
        if self.has_no_roots() {
            return false;
        }
        let needle = self.box_.text().trim().to_owned();
        if needle.is_empty() {
            self.status = "要找的文字不能是空的".to_owned();
            return false;
        }
        if self.semantic {
            self.text_query = None;
            self.next_reconcile = None;
            return self.start_the_search_by_meaning(needle);
        }
        let roots = self.roots.clone();
        let shared = Arc::clone(&self.index);
        let (sender, answers) = channel();
        // The thread is left to finish on its own: the panel may be gone by
        // then, and the answer is dropped then.
        let options = self.text_search_options();
        let query = (needle.clone(), options.clone());
        let wake = self.wake.clone();
        let refreshing = self.text_query.as_ref() == Some(&query) && self.searched;
        if !automatic {
            self.status = format!("正在找 {needle}…");
        }
        self.text_query = Some(query);
        if modified.is_none() {
            self.next_reconcile =
                Some(std::time::Instant::now() + std::time::Duration::from_secs(10));
        }
        std::thread::spawn(move || {
            let results = {
                let mut shared = shared.lock().unwrap_or_else(|error| error.into_inner());
                // An index of another project is of no use here: the project
                // the panel searches is the one the index is made of.
                let stale = shared
                    .as_ref()
                    .map(|index| index.roots() != roots.as_slice())
                    .unwrap_or(true);
                let mut changed = true;
                if stale {
                    *shared = Some(SearchIndex::build_in(&roots));
                } else if let Some(index) = shared.as_mut() {
                    // The files that did not change are not read again.
                    if !modified
                        .as_deref()
                        .is_some_and(|paths| index.refresh_modified(paths))
                    {
                        let changes = index.refresh();
                        changed = changes.read > 0 || changes.removed > 0;
                    }
                }
                let index = shared.as_mut().expect("the index is there");
                (!automatic || changed).then(|| index.search(&needle, options))
            };
            let _ = sender.send(results);
            if let Some(wake) = wake {
                wake();
            }
        });
        self.answers = Some(answers);
        self.running = true;
        if refreshing {
            return true;
        }
        self.hits.clear();
        // The places of the last search are gone: they are of another text,
        // and a person who filters them would see places that do not match.
        self.all_hits.clear();
        self.searched = false;
        self.selected = 0;
        true
    }

    fn text_search_options(&self) -> SearchOptions {
        SearchOptions {
            case_sensitive: self.case_sensitive,
            whole_word: self.whole_word,
            regex: self.regex,
            path_filter: if self.show_path {
                self.path.text().trim().to_owned()
            } else {
                String::new()
            },
            ..SearchOptions::default()
        }
    }

    pub(crate) fn refresh_after_tree_change(
        &mut self,
        changes: &[mobius_workspace::dirwatch::TreeChange],
    ) {
        if self.text_query.is_some() {
            self.refresh_pending.extend_from_slice(changes);
        }
    }

    /// Starts a search for the meaning of the sentence.
    ///
    /// The sentence is turned into a vector, and the blocks of the project
    /// that are nearest to it are the ones that are shown. The index of the
    /// project in vectors is made on the same thread: it is shared with the
    /// window, and the files that did not change keep the vectors they had.
    fn start_the_search_by_meaning(&mut self, needle: String) -> bool {
        let roots = self.roots.clone();
        let shared = self.semantic_index.clone();
        let (sender, answers) = channel();
        let backend = mobius_inference::the_backend_for_with(
            &self.configured,
            mobius_inference::Privacy::MayLeave,
        );
        // The index of the project is background work: the thread asks the
        // scheduler of the device before it reads another file, and waits
        // when the frame has no room for it.
        let gate = self.gate.clone();
        let wake = self.wake.clone();
        self.semantic_backend = backend.name().to_owned();
        self.status = format!("正在按意思找 {needle}…");
        std::thread::spawn(move || {
            let results = {
                let mut shared = shared.lock();
                // An index of another project is of no use here: the project
                // the panel searches is the one the index is made of. The
                // same goes for an index of another model.
                let stale = shared
                    .as_ref()
                    .map(|index| {
                        index.roots() != roots.as_slice()
                            || (backend.dimensions() > 0
                                && index.dimensions() != backend.dimensions())
                    })
                    .unwrap_or(true);
                let mut ask = || {
                    gate.wait_for(Layer::Background, INDEX_FILE_COST_MS);
                    true
                };
                if stale {
                    *shared = Some(SemanticIndex::build_with_gate(
                        &roots,
                        backend.as_ref(),
                        &mut ask,
                    ));
                }
                let index = shared.as_mut().expect("the index is there");
                // The files that did not change are not read again.
                index.refresh_with_gate(&roots, backend.as_ref(), &mut ask);
                let mut results = SearchResults {
                    files: index.files(),
                    ..SearchResults::default()
                };
                match backend.embed_one(&needle) {
                    Ok(query) => {
                        results.hits = index.search(&query, mobius_workspace::semantic::MAX_HITS);
                    }
                    Err(error) => results.error = Some(error.to_string()),
                }
                results
            };
            let _ = sender.send(Some(results));
            if let Some(wake) = wake {
                wake();
            }
        });
        self.answers = Some(answers);
        self.running = true;
        self.hits.clear();
        self.all_hits.clear();
        self.searched = false;
        self.selected = 0;
        true
    }

    /// Collects the answer of the search, if it has come.
    ///
    /// Returns whether something changed, so that the window knows that it
    /// has to draw again.
    pub fn pump(&mut self) -> bool {
        if !self.running {
            let changes = std::mem::take(&mut self.refresh_pending);
            let reconcile = self
                .next_reconcile
                .is_some_and(|at| std::time::Instant::now() >= at);
            if (reconcile || !changes.is_empty())
                && !self.semantic
                && self.search_error.is_none()
                && self.text_query.as_ref().is_some_and(|(needle, options)| {
                    needle == self.box_.text().trim() && *options == self.text_search_options()
                })
            {
                use mobius_workspace::dirwatch::TreeChange;
                let modified = if reconcile {
                    None
                } else {
                    changes
                        .into_iter()
                        .map(|change| match change {
                            TreeChange::Modified(path) => Some(path),
                            _ => None,
                        })
                        .collect()
                };
                return self.start_search_with(modified, true);
            }
            return false;
        }
        let Some(answers) = self.answers.as_ref() else {
            return false;
        };
        let Ok(results) = answers.try_recv() else {
            return false;
        };
        self.running = false;
        self.answers = None;
        let Some(results) = results else {
            return true;
        };
        let selected = self.selected_hit().cloned();
        self.hits = results.hits;
        self.all_hits = self.hits.clone();
        self.searched = true;
        self.truncated = results.truncated;
        self.search_error = results.error;
        self.filter_the_hits();
        if let Some(selected) = selected {
            self.selected = self
                .visible_hits()
                .into_iter()
                .find(|&index| self.hits[index] == selected)
                .unwrap_or(0);
        }
        true
    }

    /// Says what the last search found.
    ///
    /// The kinds of file are said out loud too: a search that finds less than
    /// the person expects is because of a rule they did not see.
    fn tell_what_was_found(&mut self) {
        let rules = self.rules_of();
        if self.semantic {
            self.status = if let Some(error) = &self.search_error {
                format!("按意思找失败：{error}")
            } else if self.hits.is_empty() {
                format!("按意思没找到（后端：{}）{rules}", self.semantic_backend)
            } else {
                format!(
                    "按意思找到 {} 处（后端：{}）{rules}",
                    self.hits.len(),
                    self.semantic_backend
                )
            };
            return;
        }
        self.status = if let Some(error) = &self.search_error {
            format!("正则表达式无效：{}", error.lines().last().unwrap_or(error))
        } else if self.truncated {
            format!("找到 {} 处（太多了，只看前面这些）{rules}", self.hits.len())
        } else if self.hits.is_empty() {
            format!("没有找到{rules}")
        } else {
            // The files are the ones the places that are shown are in: the
            // kinds of file may have taken some of them out.
            let mut files: std::collections::HashSet<&Path> = std::collections::HashSet::new();
            for hit in &self.hits {
                files.insert(hit.path.as_path());
            }
            format!(
                "在 {} 个文件里找到 {} 处{rules}",
                files.len(),
                self.hits.len()
            )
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
        alt: bool,
    ) -> SearchCommand {
        // The rules of the search have their own keys: Alt+C for the case
        // and Alt+W for the whole word.
        //
        // Nothing else is written into the box while Alt is held: a word
        // that is typed with Alt held is not a word the person is looking
        // for.
        if alt {
            if let Some(letter) = key_letter(key) {
                if letter.eq_ignore_ascii_case(&'c') {
                    self.toggle_case_sensitive();
                } else if letter.eq_ignore_ascii_case(&'w') {
                    self.toggle_whole_word();
                } else if letter.eq_ignore_ascii_case(&'g') {
                    self.toggle_selected_file();
                } else if letter.eq_ignore_ascii_case(&'r') {
                    self.regex = !self.regex;
                    self.look_again();
                } else if letter.eq_ignore_ascii_case(&'p') {
                    self.show_path = !self.show_path;
                    self.focus = if self.show_path {
                        SearchFocus::Path
                    } else {
                        SearchFocus::Input
                    };
                    if !self.show_path {
                        self.look_again();
                    }
                } else if letter.eq_ignore_ascii_case(&'t') {
                    // The kinds of file are a filter on the places that were
                    // found: they are put on the list, not on the search.
                    self.show_type = !self.show_type;
                    self.focus = if self.show_type {
                        SearchFocus::Type
                    } else {
                        SearchFocus::Input
                    };
                    self.filter_the_hits();
                } else if letter.eq_ignore_ascii_case(&'s') {
                    // The search by meaning: the sentence in the box is
                    // turned into a vector, and the blocks of the project
                    // that are nearest to it are the ones that are shown.
                    self.toggle_semantic();
                }
            }
            return SearchCommand::None;
        }
        match key {
            Key::Named(NamedKey::Escape) => return SearchCommand::Close,
            Key::Named(NamedKey::Tab) => {
                self.focus = match self.focus {
                    SearchFocus::Input => SearchFocus::Results,
                    SearchFocus::Results => {
                        if self.replacing {
                            SearchFocus::Replace
                        } else if self.show_path {
                            SearchFocus::Path
                        } else if self.show_type {
                            SearchFocus::Type
                        } else {
                            SearchFocus::Input
                        }
                    }
                    SearchFocus::Replace => {
                        if self.show_path {
                            SearchFocus::Path
                        } else if self.show_type {
                            SearchFocus::Type
                        } else {
                            SearchFocus::Input
                        }
                    }
                    SearchFocus::Path => {
                        if self.show_type {
                            SearchFocus::Type
                        } else {
                            SearchFocus::Input
                        }
                    }
                    SearchFocus::Type => SearchFocus::Input,
                };
                return SearchCommand::None;
            }
            Key::Named(NamedKey::ArrowDown) => {
                self.select_next();
                return SearchCommand::None;
            }
            Key::Named(NamedKey::ArrowUp) => {
                self.select_previous();
                return SearchCommand::None;
            }
            Key::Named(NamedKey::Enter) => {
                return match self.focus {
                    SearchFocus::Input | SearchFocus::Path => {
                        if self.start_search() {
                            // The places that were found are what the person
                            // looks at now.
                            self.focus = SearchFocus::Results;
                        }
                        SearchCommand::None
                    }
                    SearchFocus::Type => {
                        // The kinds of file are a filter on the places that
                        // were found: the search is not made again, the list
                        // is filtered and the person looks at it.
                        self.filter_the_hits();
                        self.focus = SearchFocus::Results;
                        SearchCommand::None
                    }
                    SearchFocus::Results => {
                        if self.is_running() {
                            // The places that are there are the ones of the
                            // search that is still running: opening one of
                            // them now would open the wrong place.
                            self.status = "还在找".to_owned();
                            return SearchCommand::None;
                        }
                        match self.selected_hit().cloned() {
                            Some(hit) if self.collapsed.remove(&hit.path) => SearchCommand::None,
                            Some(hit) => SearchCommand::Open(hit),
                            None => SearchCommand::None,
                        }
                    }
                    SearchFocus::Replace => {
                        let needle = self.box_.text().trim().to_owned();
                        if needle.is_empty() {
                            self.status = "要找的文字不能是空的".to_owned();
                            return SearchCommand::None;
                        }
                        if self.is_running() {
                            self.status = "还在找".to_owned();
                            return SearchCommand::None;
                        }
                        if self.hits.is_empty() {
                            self.status = "没有找到可以替换的地方".to_owned();
                            return SearchCommand::None;
                        }
                        let replacement = self.replace.text().to_owned();
                        SearchCommand::ReplaceAll {
                            needle,
                            replacement,
                        }
                    }
                };
            }
            Key::Named(NamedKey::Backspace) | Key::Named(NamedKey::Delete) => {
                // A key that changes the text belongs to the text.
                if self.focus == SearchFocus::Results {
                    self.focus = SearchFocus::Input;
                }
                self.focused().handle_key(key, text, control);
                self.filter_the_hits_if_the_kinds_are_being_written();
                return SearchCommand::None;
            }
            Key::Character(character) if !control => {
                let character = character.as_ref();
                if character.chars().any(char::is_control) {
                    // The key did not produce text of its own; the text of
                    // the event is what the user typed.
                    if let Some(typed) = text.filter(|typed| !typed.chars().any(char::is_control)) {
                        if self.focus == SearchFocus::Results {
                            self.focus = SearchFocus::Input;
                        }
                        self.type_text(typed);
                    }
                } else {
                    if self.focus == SearchFocus::Results {
                        self.focus = SearchFocus::Input;
                    }
                    self.focused().type_text(character);
                }
                self.filter_the_hits_if_the_kinds_are_being_written();
                return SearchCommand::None;
            }
            _ => {}
        }
        self.focused().handle_key(key, text, control);
        self.filter_the_hits_if_the_kinds_are_being_written();
        SearchCommand::None
    }
}

/// Whether a place is in a file of a kind the person wants.
///
/// The kinds are the endings of the files, separated by commas: `rs,md`
/// keeps the Rust files and the Markdown files. A file without an ending is
/// kept when the list does not say anything about it.
fn keeps_the_kind(wanted: &str, hit: &SearchHit) -> bool {
    let wanted = wanted.trim();
    if wanted.is_empty() {
        return true;
    }
    let ending = hit
        .path
        .extension()
        .and_then(|ending| ending.to_str())
        .unwrap_or_default();
    wanted
        .split(',')
        .map(|kind| kind.trim().trim_start_matches('.'))
        .filter(|kind| !kind.is_empty())
        .any(|kind| kind.eq_ignore_ascii_case(ending))
}

/// The ground the panel of the search stands on.
pub fn draw_background(scene: &mut FrameScene, viewport: Rect, theme: &Palette) {
    scene.push_quad(viewport, theme.window.panel_background, viewport);
}

/// How much room the boxes of the search take in the side bar.
///
/// The box the text is looked for in is always there; the box the replacement
/// is written in is there when the panel replaces as well as finds, and the
/// boxes of the path and of the kinds of file are there when they are shown.
const SIDEBAR_FIELD_HEIGHT: f32 = 28.0;
const SIDEBAR_FIELD_INSET: f32 = 8.0;
const SIDEBAR_CONTROL_HEIGHT: f32 = 22.0;
const SIDEBAR_DISCLOSURE_WIDTH: f32 = 18.0;
const SIDEBAR_INLINE_CONTROL_WIDTH: f32 = 22.0;
const SIDEBAR_AUXILIARY_CONTROLS: [&str; 3] = [
    "search.sidebar.semantic",
    "search.sidebar.path",
    "search.sidebar.type",
];

pub fn sidebar_input_column(area: Rect) -> Rect {
    let x = area.origin.x + SIDEBAR_FIELD_INSET + SIDEBAR_DISCLOSURE_WIDTH;
    Rect::new(
        x,
        area.origin.y,
        (area.max_x() - SIDEBAR_FIELD_INSET - x).max(0.0),
        area.size.height,
    )
}

pub fn sidebar_boxes_height(panel: &SearchPanel) -> f32 {
    2.0 * SIDEBAR_FIELD_INSET
        + SIDEBAR_FIELD_HEIGHT * panel.sidebar_field_count() as f32
        + BOX_GAP * (panel.sidebar_field_count().saturating_sub(1)) as f32
        + BOX_GAP
        + SIDEBAR_CONTROL_HEIGHT
}

impl SearchPanel {
    pub fn press_sidebar_field(&mut self, area: Rect, point: Point) -> bool {
        if sidebar_disclosure(area).contains(point) {
            self.replacing = !self.replacing;
            self.focus = if self.replacing {
                SearchFocus::Replace
            } else {
                SearchFocus::Input
            };
            return true;
        }
        if let Some(index) = sidebar_inline_controls(area)
            .iter()
            .position(|bounds| bounds.contains(point))
        {
            self.handle_key(&Key::Character(["c", "w", "r"][index]), None, false, true);
            return true;
        }
        if let Some(index) = sidebar_auxiliary_controls(self, area)
            .iter()
            .position(|bounds| bounds.contains(point))
        {
            self.handle_key(&Key::Character(["s", "p", "t"][index]), None, false, true);
            return true;
        }
        let focus = sidebar_fields(self, area)
            .into_iter()
            .find(|(_, _, bounds)| bounds.contains(point))
            .map(|(focus, _, _)| focus);
        let Some(focus) = focus else {
            return false;
        };
        self.focus = focus;
        true
    }

    /// How many boxes the panel has in the side bar.
    fn sidebar_field_count(&self) -> usize {
        1 + usize::from(self.replacing) + usize::from(self.show_path) + usize::from(self.show_type)
    }
}

fn sidebar_disclosure(area: Rect) -> Rect {
    Rect::new(
        area.origin.x + SIDEBAR_FIELD_INSET,
        area.origin.y + SIDEBAR_FIELD_INSET,
        SIDEBAR_DISCLOSURE_WIDTH,
        SIDEBAR_FIELD_HEIGHT,
    )
}

fn sidebar_inline_controls(area: Rect) -> [Rect; 3] {
    let right = area.max_x() - SIDEBAR_FIELD_INSET - 3.0;
    std::array::from_fn(|index| {
        Rect::new(
            right - (3 - index) as f32 * SIDEBAR_INLINE_CONTROL_WIDTH,
            area.origin.y + SIDEBAR_FIELD_INSET + 3.0,
            SIDEBAR_INLINE_CONTROL_WIDTH,
            SIDEBAR_CONTROL_HEIGHT - 2.0,
        )
    })
}

fn sidebar_auxiliary_controls(panel: &SearchPanel, area: Rect) -> [Rect; 3] {
    let fields_height = SIDEBAR_FIELD_HEIGHT * panel.sidebar_field_count() as f32
        + BOX_GAP * panel.sidebar_field_count().saturating_sub(1) as f32;
    let y = area.origin.y + SIDEBAR_FIELD_INSET + fields_height + BOX_GAP;
    let column = sidebar_input_column(area);
    let width = (column.size.width / 3.0).min(68.0);
    std::array::from_fn(|index| {
        Rect::new(
            column.origin.x + index as f32 * width,
            y,
            (width - 4.0).max(0.0),
            SIDEBAR_CONTROL_HEIGHT,
        )
    })
}

fn sidebar_fields(panel: &SearchPanel, area: Rect) -> Vec<(SearchFocus, &RenameBox, Rect)> {
    let column = sidebar_input_column(area);
    // The boxes that are there: the one the text is looked for in is always
    // there, the others are there when they are shown.
    let boxes = {
        let mut boxes = vec![(SearchFocus::Input, panel.field())];
        if panel.is_replacing() {
            boxes.push((SearchFocus::Replace, panel.replace_field()));
        }
        if panel.show_path {
            boxes.push((SearchFocus::Path, &panel.path));
        }
        if panel.show_type {
            boxes.push((SearchFocus::Type, &panel.type_filter));
        }
        boxes
    };
    boxes
        .into_iter()
        .enumerate()
        .map(|(index, (focus, text))| {
            let y = area.origin.y
                + SIDEBAR_FIELD_INSET
                + index as f32 * (SIDEBAR_FIELD_HEIGHT + BOX_GAP);
            (
                focus,
                text,
                Rect::new(column.origin.x, y, column.size.width, SIDEBAR_FIELD_HEIGHT),
            )
        })
        .collect()
}

/// The words that stand in for a box that has nothing written in it.
fn placeholder_of(focus: SearchFocus) -> &'static str {
    match focus {
        SearchFocus::Input => "search.sidebar.query",
        SearchFocus::Replace => "search.sidebar.replace",
        SearchFocus::Path => "find.path_includes",
        SearchFocus::Type => "search.sidebar.type_hint",
        SearchFocus::Results => "",
    }
}

/// Draws the boxes of the search at the top of the side bar.
///
/// The search lives in the side bar when the section of the search is the one
/// that is picked: the places that were found are rows of the side bar. The
/// boxes are still drawn, at the top of it: a person who wants to replace
/// something has to see the box the replacement is written in.
#[allow(clippy::too_many_arguments)]
pub fn draw_sidebar_boxes(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: &SearchPanel,
    area: Rect,
    caret_visible: bool,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
    translator: &crate::i18n::Translator,
) {
    let Some(clip) = area.intersection(viewport) else {
        return;
    };
    crate::icons::draw(
        scene,
        clip,
        crate::icons::centered_rect(sidebar_disclosure(area), 16.0),
        if panel.is_replacing() {
            crate::icons::Icon::ChevronDown
        } else {
            crate::icons::Icon::ChevronRight
        },
        theme.window.input_foreground,
    );
    for (focus, input, bounds) in sidebar_fields(panel, area) {
        let text = input.text();
        let focused = panel.focus() == focus;
        let border = if focused {
            theme.window.focus_border
        } else {
            theme.window.input_border
        };
        scene.push_quad(bounds, border, clip);
        scene.push_quad(
            Rect::new(
                bounds.origin.x + 1.0,
                bounds.origin.y + 1.0,
                (bounds.size.width - 2.0).max(0.0),
                bounds.size.height - 2.0,
            ),
            theme.window.input_background,
            clip,
        );
        let inline_room = if focus == SearchFocus::Input {
            3.0 * SIDEBAR_INLINE_CONTROL_WIDTH + 4.0
        } else {
            0.0
        };
        let field = Rect::new(
            bounds.origin.x + 8.0,
            bounds.origin.y + 5.0,
            (bounds.size.width - 16.0 - inline_room).max(0.0),
            18.0,
        );
        let Some(field_clip) = field.intersection(clip) else {
            continue;
        };
        let placeholder = translator.t(placeholder_of(focus));
        let metrics = measurer.measure(text, 13.0);
        let layout = mobius_ui::single_line::SingleLineLayout::new(
            &metrics,
            input.caret(),
            field.size.width,
        );
        scene.push_text(
            if text.is_empty() { placeholder } else { text },
            Rect::new(
                field.origin.x + layout.text_x,
                field.origin.y,
                layout.text_width,
                18.0,
            ),
            TextStyle {
                clip: field_clip,
                color: if text.is_empty() {
                    theme.window.input_placeholder_foreground
                } else {
                    theme.window.input_foreground
                },
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        if focused && caret_visible {
            scene.push_quad(
                Rect::new(field.origin.x + layout.caret_x, field.origin.y, 1.0, 18.0),
                theme.window.editor_cursor_foreground,
                field_clip,
            );
        }
    }
    let inline = [
        (crate::icons::Icon::CaseSensitive, panel.is_case_sensitive()),
        (crate::icons::Icon::WholeWord, panel.is_whole_word()),
        (crate::icons::Icon::Regex, panel.is_regex()),
    ];
    for ((icon, active), bounds) in inline.into_iter().zip(sidebar_inline_controls(area)) {
        let Some(button_clip) = bounds.intersection(clip) else {
            continue;
        };
        if active {
            scene.push_quad(
                bounds,
                theme.window.list_active_selection_background,
                button_clip,
            );
        }
        crate::icons::draw(
            scene,
            button_clip,
            crate::icons::centered_rect(bounds, 16.0),
            icon,
            if active {
                theme.window.list_foreground
            } else {
                theme.window.input_foreground
            },
        );
    }
    let auxiliary_active = [panel.is_semantic(), panel.show_path, panel.show_type];
    for ((label, active), bounds) in SIDEBAR_AUXILIARY_CONTROLS
        .into_iter()
        .zip(auxiliary_active)
        .zip(sidebar_auxiliary_controls(panel, area))
    {
        let Some(button_clip) = bounds.intersection(clip) else {
            continue;
        };
        scene.push_rounded_quad(
            bounds,
            if active {
                theme.window.list_active_selection_background
            } else {
                theme.window.input_background
            },
            button_clip,
            4.0,
        );
        let label = translator.t(label);
        let width = measurer.measure(label, 12.0).width;
        scene.push_text(
            label,
            Rect::new(
                bounds.origin.x + ((bounds.size.width - width) / 2.0).max(0.0),
                bounds.origin.y + 2.0,
                width + 2.0,
                18.0,
            ),
            TextStyle {
                clip: button_clip,
                color: if active {
                    theme.window.list_foreground
                } else {
                    theme.window.side_bar_detail_foreground
                },
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// What is written in one of the boxes of the panel.
struct BoxText<'a> {
    /// The name of the box.
    label: &'a str,
    /// The text that is written in it.
    text: &'a str,
    /// Whether the box has the focus.
    focused: bool,
}

/// Draws one of the boxes of the panel.
///
/// The box has a name of its own, the text that is written in it, and a
/// caret when it has the focus: the person has to see where what they type
/// goes.
fn draw_box(
    scene: &mut FrameScene,
    viewport: Rect,
    box_: Rect,
    box_text: BoxText<'_>,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    let label = box_text.label;
    let text = box_text.text;
    let box_ = Rect::new(box_.origin.x, box_.origin.y, box_.size.width, BOX_HEIGHT);
    scene.push_quad(box_, theme.window.list_background, viewport);
    scene.push_quad(
        Rect::new(box_.origin.x, box_.origin.y, box_.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );

    // The name of the box.
    let label_width = measurer.measure(label, 13.0).width;
    scene.push_text(
        label.to_owned(),
        Rect::new(
            box_.origin.x + 12.0,
            box_.origin.y + 11.0,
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

    // The text that is written in the box.
    let field = Rect::new(
        box_.origin.x + 16.0 + label_width,
        box_.origin.y + 8.0,
        (box_.size.width - label_width - 32.0).max(1.0),
        24.0,
    );
    let empty = text.is_empty();
    let shown = if empty { "（还没写）" } else { text };
    scene.push_text(
        shown.to_owned(),
        Rect::new(
            field.origin.x + 6.0,
            field.origin.y + 2.0,
            (field.size.width - 12.0).max(1.0),
            (field.size.height - 4.0).max(1.0),
        ),
        TextStyle {
            clip: field,
            color: if empty {
                // The text that is not written yet is a hint, not a text.
                theme.window.input_placeholder_foreground
            } else {
                theme.window.list_foreground
            },
            font_size: 14.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    if box_text.focused {
        // The caret stands after the text that was typed.
        let width = measurer.measure(text, 14.0).width;
        scene.push_quad(
            Rect::new(
                field.origin.x + 6.0 + width + 1.0,
                field.origin.y + 4.0,
                1.5,
                (field.size.height - 8.0).max(1.0),
            ),
            theme.window.focus_border,
            field,
        );
    }
}

/// Draws one of the buttons that turn a rule of the search on and off.
///
/// The button that is on is drawn in the colour of the caret: the person
/// has to see which rules are in force.
fn draw_toggle(
    scene: &mut FrameScene,
    viewport: Rect,
    place: Rect,
    icon: crate::icons::Icon,
    on: bool,
    theme: &Palette,
) {
    scene.push_quad(place, theme.window.list_background, viewport);
    // The rule that is on is drawn in the colour of the caret, the rule that
    // is off in the quiet colour of the border.
    let border = if on {
        theme.window.focus_border
    } else {
        theme.window.input_border
    };
    scene.push_quad(
        Rect::new(place.origin.x, place.origin.y, place.size.width, 2.0),
        border,
        viewport,
    );
    scene.push_quad(
        Rect::new(
            place.origin.x,
            place.origin.y + place.size.height - 2.0,
            place.size.width,
            2.0,
        ),
        border,
        viewport,
    );
    scene.push_quad(
        Rect::new(place.origin.x, place.origin.y, 2.0, place.size.height),
        border,
        viewport,
    );
    scene.push_quad(
        Rect::new(
            place.origin.x + place.size.width - 2.0,
            place.origin.y,
            2.0,
            place.size.height,
        ),
        border,
        viewport,
    );

    crate::icons::draw(
        scene,
        viewport,
        crate::icons::centered_rect(place, 16.0),
        icon,
        if on {
            theme.window.list_foreground
        } else {
            theme.window.text_faint
        },
    );
}

/// Draws the box the text of the search is written in.
fn draw_the_text_box(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: &SearchPanel,
    width: f32,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    draw_box(
        scene,
        viewport,
        Rect::new(BOX_LEFT, BOX_TOP, width, BOX_HEIGHT),
        BoxText {
            label: &panel.field().title(),
            text: panel.needle(),
            focused: panel.focus() == SearchFocus::Input,
        },
        measurer,
        theme,
    );
}

/// Draws the buttons that turn the rules of the search on and off.
fn draw_the_toggles(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: &SearchPanel,
    width: f32,
    theme: &Palette,
) {
    let toggles = BOX_LEFT + width + 8.0;
    draw_toggle(
        scene,
        viewport,
        Rect::new(toggles, BOX_TOP, TOGGLE_WIDTH, BOX_HEIGHT),
        crate::icons::Icon::CaseSensitive,
        panel.is_case_sensitive(),
        theme,
    );
    draw_toggle(
        scene,
        viewport,
        Rect::new(
            toggles + TOGGLE_WIDTH + TOGGLE_GAP,
            BOX_TOP,
            TOGGLE_WIDTH,
            BOX_HEIGHT,
        ),
        crate::icons::Icon::WholeWord,
        panel.is_whole_word(),
        theme,
    );
}

/// Draws the boxes of the replacement, of the path and of the type.
fn draw_the_other_boxes(
    scene: &mut FrameScene,
    viewport: Rect,
    panel: &SearchPanel,
    width: f32,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    // The boxes stand one under the other: each of them takes a room of its
    // own, and the list of the places starts under the last one.
    let mut next_top = REPLACE_TOP;
    if panel.is_replacing() {
        draw_box(
            scene,
            viewport,
            Rect::new(BOX_LEFT, next_top, width, BOX_HEIGHT),
            BoxText {
                label: &panel.replace_field().title(),
                text: panel.replacement(),
                focused: panel.focus() == SearchFocus::Replace,
            },
            measurer,
            theme,
        );
        next_top += REPLACE_ROOM;
    }
    if panel.show_path {
        draw_box(
            scene,
            viewport,
            Rect::new(BOX_LEFT, next_top, width, BOX_HEIGHT),
            BoxText {
                label: "路径（逗号分隔，! 排除）",
                text: panel.path.text(),
                focused: panel.focus() == SearchFocus::Path,
            },
            measurer,
            theme,
        );
        next_top += REPLACE_ROOM;
    }
    if panel.show_type {
        draw_box(
            scene,
            viewport,
            Rect::new(BOX_LEFT, next_top, width, BOX_HEIGHT),
            BoxText {
                label: "类型（逗号分隔，如 rs,md）",
                text: panel.type_filter.text(),
                focused: panel.focus() == SearchFocus::Type,
            },
            measurer,
            theme,
        );
    }
}

/// Draws what the search says.
fn draw_the_status(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    panel: &SearchPanel,
    room: f32,
    theme: &Palette,
) {
    scene.push_text(
        panel.status().to_owned(),
        Rect::new(
            BOX_LEFT,
            LIST_TOP + room,
            (size.width - BOX_LEFT * 2.0).max(1.0),
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.text_quiet,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// Draws the places the text was found.
fn draw_the_places(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    panel: &SearchPanel,
    room: f32,
    theme: &Palette,
) {
    let list = Rect::new(
        BOX_LEFT,
        LIST_TOP + room + 24.0,
        (size.width - BOX_LEFT * 2.0).max(1.0),
        (size.height - LIST_TOP - room - 60.0).max(1.0),
    );
    let rows = (list.size.height / ROW_HEIGHT).floor().max(1.0) as usize;
    let visible = panel.visible_hits();
    let shown = visible.len().min(rows);
    let first = if shown == 0 {
        0
    } else {
        visible
            .iter()
            .position(|index| *index == panel.selected())
            .unwrap_or(0)
            .saturating_sub(shown - 1)
            .min(visible.len() - 1)
    };
    for (row, index) in visible.into_iter().skip(first).take(shown).enumerate() {
        let hit = &panel.hits()[index];
        let collapsed = panel.collapsed.contains(&hit.path);
        let y = list.origin.y + row as f32 * ROW_HEIGHT;
        if index == panel.selected() {
            // The place that is picked is the one that stands out.
            scene.push_quad(
                Rect::new(list.origin.x - 4.0, y, list.size.width, ROW_HEIGHT),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        // Where the place is.
        let place_inset = if collapsed {
            crate::icons::draw(
                scene,
                viewport,
                Rect::new(list.origin.x, y, 14.0, ROW_HEIGHT),
                crate::icons::Icon::ChevronRight,
                theme.window.text_soft,
            );
            16.0
        } else {
            0.0
        };
        scene.push_text(
            if collapsed {
                hit.path.display().to_string()
            } else {
                panel.place_of(hit)
            },
            Rect::new(
                list.origin.x + place_inset,
                y + 1.0,
                PLACE_WIDTH - place_inset,
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.text_soft,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The text of the line the place is on.
        scene.push_text(
            if collapsed {
                format!(
                    "{} 条结果已折叠",
                    panel
                        .hits()
                        .iter()
                        .filter(|other| other.path == hit.path)
                        .count()
                )
            } else {
                hit.text.clone()
            },
            Rect::new(
                list.origin.x + PLACE_WIDTH + 4.0,
                y + 1.0,
                (list.size.width - PLACE_WIDTH - 8.0).max(1.0),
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
    }
}

/// Draws the keys the panel takes.
fn draw_the_keys(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    panel: &SearchPanel,
    theme: &Palette,
) {
    scene.push_text(
        panel.hint().to_owned(),
        Rect::new(
            BOX_LEFT,
            size.height - 36.0,
            (size.width - BOX_LEFT * 2.0).max(1.0),
            24.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// Draws the panel of the search.
pub fn draw_panel(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    panel: &SearchPanel,
    measurer: &mut dyn TextMeasurer,
    theme: &Palette,
) {
    draw_background(scene, viewport, theme);

    // The box the text is written in.
    let width = BOX_WIDTH.min((size.width - BOX_LEFT * 2.0).max(1.0));
    draw_the_text_box(scene, viewport, panel, width, measurer, theme);

    // The buttons that turn the rules of the search on and off.
    draw_the_toggles(scene, viewport, panel, width, theme);

    // The box the replacement is written in, when the panel replaces as well
    // as finds.
    let room = REPLACE_ROOM
        * (u8::from(panel.is_replacing()) + u8::from(panel.show_path) + u8::from(panel.show_type))
            as f32;
    draw_the_other_boxes(scene, viewport, panel, width, measurer, theme);

    // What the search says.
    draw_the_status(scene, viewport, size, panel, room, theme);

    // The places the text was found.
    draw_the_places(scene, viewport, size, panel, room, theme);

    // The keys the panel takes are said at the bottom of it.
    draw_the_keys(scene, viewport, size, panel, theme);

    let _ = measurer;
}

/// Whether a path is inside a folder.
///
/// Windows file names are not case sensitive, so a path that arrives with a
/// different case is still inside the folder. The separator is part of the
/// test, so that `C:\a` is not the folder of `C:\ab`.
fn is_inside(folder: &Path, path: &Path) -> bool {
    #[cfg(windows)]
    {
        let mut folder = folder.to_string_lossy().to_lowercase();
        if !folder.ends_with(std::path::MAIN_SEPARATOR) {
            folder.push(std::path::MAIN_SEPARATOR);
        }
        path.to_string_lossy().to_lowercase().starts_with(&folder)
    }
    #[cfg(not(windows))]
    {
        path.starts_with(folder)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A directory of scratch files, empty and unique per check.
    fn scratch(name: &str) -> PathBuf {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target/test-scratch")
            .join(name);
        let _ = fs::remove_dir_all(&directory);
        fs::create_dir_all(&directory).expect("the scratch directory can be created");
        directory
    }

    /// A key that is a letter.
    fn character(letter: &str) -> Key<&'_ str> {
        Key::Character(letter)
    }

    #[test]
    fn finished_search_results_wake_the_owner() {
        let root = scratch("search-wake");
        fs::write(root.join("a.txt"), "needle\n").expect("the file is written");
        let mut panel = SearchPanel::new(vec![root], "needle");
        let (sender, receiver) = std::sync::mpsc::channel();
        panel.set_wake(Arc::new(move || {
            let _ = sender.send(());
        }));

        assert!(panel.start_search());

        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("search results wake the owner");
        assert!(panel.pump(), "the results were queued before the wake");
    }

    /// A key that is named.
    fn named(key: NamedKey) -> Key<&'static str> {
        Key::Named(key)
    }

    #[test]
    fn the_panel_starts_with_the_text_that_was_looked_for() {
        let panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");
        assert_eq!(panel.needle(), "needle");
        assert_eq!(panel.focus(), SearchFocus::Input);
        assert!(panel.hits().is_empty());
        assert!(!panel.is_running());
    }

    #[test]
    fn the_panel_starts_empty_when_there_was_no_text() {
        let panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "");
        assert_eq!(panel.needle(), "");
        assert_eq!(panel.field().title(), "查找");
    }

    #[test]
    fn the_panel_that_replaces_has_a_box_for_the_replacement() {
        let panel = SearchPanel::with_replace(vec![PathBuf::from("C:\\project")], "needle");
        assert!(panel.is_replacing());
        assert_eq!(panel.needle(), "needle");
        assert_eq!(panel.replacement(), "");
        assert_eq!(panel.replace_field().title(), "替换");
    }

    #[test]
    fn the_boxes_of_the_search_are_drawn_at_the_top_of_the_side_bar() {
        use crate::editor_view::ShaperMeasurer;
        use mobius_render::TextShaper;

        let mut panel = SearchPanel::with_replace(vec![PathBuf::from("C:\\project")], "needle");
        // The replacement is written in the second box.
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        panel.type_text("other");
        assert_eq!(panel.replacement(), "other");

        let mut scene = FrameScene::default();
        let mut shaper = TextShaper::new();
        let mut measurer = ShaperMeasurer::new(&mut shaper, TextFamily::SansSerif);
        let theme = crate::theme::builtin::registry().default_theme().palette;
        let area = Rect::new(48.0, 58.0, 220.0, 600.0);
        let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);
        draw_sidebar_boxes(
            &mut scene,
            viewport,
            &panel,
            area,
            true,
            &mut measurer,
            &theme,
            &crate::i18n::Translator::new(crate::i18n::Locale::ZhCn),
        );

        // The ground of the box of the text is at the top of the side bar.
        assert!(
            scene.quads.iter().any(|quad| quad.bounds.origin.y
                == area.origin.y + SIDEBAR_FIELD_INSET
                && quad.bounds.size.height == SIDEBAR_FIELD_HEIGHT),
            "the field is inset from the top of the side bar"
        );
        // The text that is looked for, and the text that replaces it, are
        // both written down.
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.text.contains("needle")),
            "the text that is looked for is written in the box"
        );
        assert!(
            scene
                .glyph_runs
                .iter()
                .any(|run| run.text.contains("other")),
            "the text that replaces it is written in the other box"
        );
    }

    #[test]
    fn the_tab_key_moves_to_the_replacement_when_the_panel_replaces() {
        let mut panel = SearchPanel::with_replace(vec![PathBuf::from("C:\\project")], "");
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        assert_eq!(panel.focus(), SearchFocus::Results);
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        assert_eq!(panel.focus(), SearchFocus::Replace);
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        assert_eq!(panel.focus(), SearchFocus::Input);
    }

    #[test]
    fn what_is_typed_in_the_replacement_stays_in_the_replacement() {
        let mut panel = SearchPanel::with_replace(vec![PathBuf::from("C:\\project")], "needle");
        // The tab key twice: the text, the places, the replacement.
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        assert_eq!(panel.focus(), SearchFocus::Replace);

        panel.handle_key(&character("p"), Some("p"), false, false);
        assert_eq!(panel.replacement(), "p");
        assert_eq!(
            panel.needle(),
            "needle",
            "the text that is looked for is not touched"
        );
    }

    #[test]
    fn there_is_nothing_to_replace_when_nothing_was_found() {
        let mut panel = SearchPanel::with_replace(vec![PathBuf::from("C:\\project")], "needle");
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        panel.handle_key(&character("p"), Some("p"), false, false);

        assert_eq!(
            panel.handle_key(&named(NamedKey::Enter), None, false, false),
            SearchCommand::None
        );
        assert!(
            panel.status().contains("没有找到"),
            "the panel has to say why: {}",
            panel.status()
        );
    }

    #[test]
    fn typing_goes_into_the_text_that_is_looked_for() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "");
        assert_eq!(
            panel.handle_key(&character("n"), Some("n"), false, false),
            SearchCommand::None
        );
        assert_eq!(panel.needle(), "n");
        assert_eq!(panel.focus(), SearchFocus::Input);
    }

    #[test]
    fn the_escape_key_closes_the_panel() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "");
        assert_eq!(
            panel.handle_key(&named(NamedKey::Escape), None, false, false),
            SearchCommand::Close
        );
    }

    #[test]
    fn the_tab_key_moves_between_the_text_and_the_places() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "");
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        assert_eq!(panel.focus(), SearchFocus::Results);
        panel.handle_key(&named(NamedKey::Tab), None, false, false);
        assert_eq!(panel.focus(), SearchFocus::Input);
    }

    #[test]
    fn search_regex_and_path_can_be_set_from_the_keyboard() {
        let root = scratch("search-panel-regex-and-path");
        fs::create_dir(root.join("src")).unwrap();
        fs::write(root.join("src/main.rs"), "Item42\n").unwrap();
        fs::write(root.join("notes.txt"), "Item99\n").unwrap();
        let mut panel = SearchPanel::new(vec![root.clone()], "^item[0-9]+$");
        panel.handle_key(&character("r"), None, false, true);
        panel.handle_key(&character("p"), None, false, true);
        assert_eq!(panel.focus(), SearchFocus::Path);
        panel.type_text("src/");
        panel.handle_key(&named(NamedKey::Enter), None, false, false);
        for _ in 0..200 {
            if panel.pump() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(panel.hits().len(), 1);
        assert_eq!(panel.hits()[0].path, root.join("src/main.rs"));
    }

    #[test]
    fn the_search_finds_the_text_and_says_so() {
        let root = scratch("search-panel-finds-the-text");
        fs::write(
            root.join("notes.txt"),
            "the first line\nthe needle is here\n",
        )
        .unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        assert!(panel.is_running());

        // The answer comes in on the thread, so it is waited for.
        for _ in 0..200 {
            if panel.pump() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert!(!panel.is_running());
        assert_eq!(panel.hits().len(), 1);
        assert_eq!(panel.hits()[0].line, 2);
        assert!(
            panel.status().contains("找到 1 处"),
            "the panel says: {}",
            panel.status()
        );
        assert_eq!(panel.place_of(&panel.hits()[0]), "notes.txt:2");
    }

    #[test]
    fn refreshing_text_search_keeps_the_selected_hit_and_updates_files() {
        let root = scratch("search-panel-refresh");
        fs::write(root.join("b.txt"), "needle").unwrap();
        fs::write(root.join("c.txt"), "needle").unwrap();
        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        assert!(panel.start_search());
        wait_for_the_search(&mut panel);
        panel.select_next();
        assert_eq!(panel.selected_hit().unwrap().path, root.join("c.txt"));

        fs::remove_file(root.join("b.txt")).unwrap();
        fs::write(root.join("d.txt"), "needle").unwrap();
        panel.refresh_after_tree_change(&[mobius_workspace::dirwatch::TreeChange::Appeared(
            root.join("d.txt"),
        )]);
        assert!(panel.pump());
        assert_eq!(panel.selected_hit().unwrap().path, root.join("c.txt"));
        wait_for_the_search(&mut panel);
        assert_eq!(panel.selected_hit().unwrap().path, root.join("c.txt"));
        assert_eq!(panel.hits()[1].path, root.join("d.txt"));
    }

    #[test]
    fn reconciliation_finds_changes_in_a_directory_the_tree_has_not_read() {
        let root = scratch("search-panel-reconcile");
        let nested = root.join("nested");
        fs::create_dir(&nested).unwrap();
        let file = nested.join("notes.txt");
        fs::write(&file, "other").unwrap();
        let mut panel = SearchPanel::new(vec![root], "needle");
        assert!(panel.start_search());
        wait_for_the_search(&mut panel);
        assert!(panel.hits().is_empty());

        fs::write(&file, "a needle").unwrap();
        panel.next_reconcile = Some(std::time::Instant::now());
        assert!(panel.pump());
        wait_for_the_search(&mut panel);
        assert_eq!(panel.selected_hit().unwrap().path, file);
    }

    #[test]
    fn the_search_that_finds_nothing_says_so() {
        let root = scratch("search-panel-finds-nothing");
        fs::write(root.join("notes.txt"), "something else\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        for _ in 0..200 {
            if panel.pump() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        assert!(panel.hits().is_empty());
        assert_eq!(panel.status(), "没有找到");
    }

    #[test]
    fn an_empty_text_is_not_searched_for() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "");
        panel.start_search();
        assert!(!panel.is_running());
        assert_eq!(panel.status(), "要找的文字不能是空的");
    }

    #[test]
    fn the_search_by_meaning_is_turned_on_by_its_key() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "");
        assert!(!panel.is_semantic());
        panel.handle_key(&character("s"), None, false, true);
        assert!(panel.is_semantic());
        // The rules of the text search are put aside while it is on.
        assert!(panel.rules_of().contains("按意思找"));
        assert!(!panel.rules_of().contains("全字"));
    }

    #[test]
    fn a_search_by_meaning_finds_the_block_that_reads_like_it() {
        let root = scratch("search-panel-by-meaning");
        fs::write(
            root.join("save.rs"),
            "fn save_the_document() {\n    println!(\"saved\");\n}\n",
        )
        .unwrap();
        fs::write(
            root.join("window.rs"),
            "fn paint_the_window() {\n    println!(\"painted\");\n}\n",
        )
        .unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "saving a document to the disk");
        panel.toggle_semantic();
        assert!(panel.is_semantic());
        panel.start_search();
        wait_for_the_search(&mut panel);

        assert!(
            !panel.hits().is_empty(),
            "the panel says: {}",
            panel.status()
        );
        assert_eq!(panel.hits()[0].path, root.join("save.rs"));
        // The place is a block of lines, and it says how near it was.
        assert!(panel.hits()[0].end_line.is_some());
        assert!(panel.hits()[0].score.is_some());
        assert!(
            panel.status().contains("按意思找到"),
            "the panel says: {}",
            panel.status()
        );
    }

    /// Waits for the search of the panel to finish.
    fn wait_for_the_search(panel: &mut SearchPanel) {
        for _ in 0..200 {
            if panel.pump() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("the search did not finish in time");
    }

    #[test]
    fn the_search_looks_in_every_root_of_the_panel() {
        let first = scratch("search-panel-two-roots-first");
        let second = scratch("search-panel-two-roots-second");
        fs::write(first.join("a.txt"), "the needle is here\n").unwrap();
        fs::write(second.join("b.txt"), "the needle is there\n").unwrap();

        let mut panel = SearchPanel::new(vec![first.clone(), second.clone()], "needle");
        panel.start_search();
        wait_for_the_search(&mut panel);

        assert_eq!(panel.hits().len(), 2, "both roots are searched");
        assert!(
            panel
                .hits()
                .iter()
                .any(|hit| hit.path == first.join("a.txt")),
            "the first root is searched"
        );
        assert!(
            panel
                .hits()
                .iter()
                .any(|hit| hit.path == second.join("b.txt")),
            "the second root is searched"
        );
    }

    #[test]
    fn the_root_of_a_place_is_the_folder_it_is_in() {
        let first = scratch("search-panel-root-of-first");
        let second = scratch("search-panel-root-of-second");
        let panel = SearchPanel::new(vec![first.clone(), second.clone()], "needle");

        assert_eq!(panel.root_of(&first.join("a.txt")), Some(first.as_path()));
        assert_eq!(panel.root_of(&second.join("b.txt")), Some(second.as_path()));
        assert_eq!(
            panel.root_of(&PathBuf::from("C:\\somewhere\\else.txt")),
            None,
            "a file that is in no root has no root"
        );
    }

    #[test]
    fn the_place_is_told_relative_to_the_root_it_is_in() {
        let first = scratch("search-panel-place-first");
        let second = scratch("search-panel-place-second");
        let panel = SearchPanel::new(vec![first.clone(), second.clone()], "needle");

        let hit = SearchHit {
            path: second.join("src").join("main.rs"),
            line: 12,
            text: "the needle is here".to_owned(),
            end_line: None,
            score: None,
        };

        assert_eq!(
            panel.place_of(&hit),
            format!("{}:12", Path::new("src").join("main.rs").display())
        );
    }

    #[test]
    fn the_case_of_the_letters_can_be_asked_for() {
        let root = scratch("search-panel-counts-the-case");
        fs::write(root.join("a.txt"), "The Needle\nthe needle\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        wait_for_the_search(&mut panel);
        assert_eq!(panel.hits().len(), 2, "the case does not count by default");

        panel.toggle_case_sensitive();
        wait_for_the_search(&mut panel);
        assert_eq!(panel.hits().len(), 1, "only the exact case is found");
        assert_eq!(panel.hits()[0].text, "the needle");
    }

    #[test]
    fn the_text_can_be_asked_to_be_a_whole_word() {
        let root = scratch("search-panel-finds-the-whole-word");
        fs::write(root.join("a.txt"), "the cat sat\nthe catalog is here\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "cat");
        panel.start_search();
        wait_for_the_search(&mut panel);
        assert_eq!(panel.hits().len(), 2);

        panel.toggle_whole_word();
        wait_for_the_search(&mut panel);
        assert_eq!(panel.hits().len(), 1, "only the whole word is found");
        assert_eq!(panel.hits()[0].text, "the cat sat");
    }

    #[test]
    fn the_alt_c_key_turns_the_case_rule_on() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");
        assert!(!panel.is_case_sensitive());

        panel.handle_key(&character("c"), None, false, true);

        assert!(panel.is_case_sensitive());
    }

    #[test]
    fn the_alt_w_key_turns_the_whole_word_rule_on() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");
        assert!(!panel.is_whole_word());

        panel.handle_key(&character("w"), None, false, true);

        assert!(panel.is_whole_word());
    }

    #[test]
    fn the_rules_that_are_in_force_are_said_out_loud() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");
        panel.toggle_case_sensitive();
        wait_for_the_search(&mut panel);
        panel.toggle_whole_word();
        wait_for_the_search(&mut panel);

        let rules = panel.status();
        assert!(rules.contains("区分大小写"), "the status says: {rules}");
        assert!(rules.contains("全字"), "the status says: {rules}");
    }

    #[test]
    fn the_places_are_picked_one_after_the_other() {
        let root = scratch("search-panel-picks-the-places");
        fs::write(root.join("a.txt"), "needle\nneedle\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        for _ in 0..200 {
            if panel.pump() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(panel.hits().len(), 2);

        assert_eq!(panel.selected(), 0);
        panel.select_next();
        assert_eq!(panel.selected(), 1);
        // Round to the first one.
        panel.select_next();
        assert_eq!(panel.selected(), 0);
        // And round to the last one.
        panel.select_previous();
        assert_eq!(panel.selected(), 1);
    }

    #[test]
    fn the_enter_key_opens_the_place_that_is_picked() {
        let root = scratch("search-panel-opens-the-place");
        fs::write(root.join("a.txt"), "the needle is here\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        for _ in 0..200 {
            if panel.pump() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        // The focus is on the text first: the enter key starts the search.
        panel.focus = SearchFocus::Results;
        match panel.handle_key(&named(NamedKey::Enter), None, false, false) {
            SearchCommand::Open(hit) => {
                assert_eq!(hit.path, root.join("a.txt"));
                assert_eq!(hit.line, 1);
            }
            other => panic!("the enter key did not open the place: {other:?}"),
        }
    }

    #[test]
    fn the_alt_t_key_shows_the_box_of_the_kinds_of_file() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");

        panel.handle_key(&character("t"), None, false, true);

        assert_eq!(panel.focus(), SearchFocus::Type);
        assert!(!panel.has_searched(), "nothing was searched for yet");
    }

    #[test]
    fn the_kinds_of_file_take_the_places_of_the_other_files_out() {
        let root = scratch("search-panel-filters-by-kind");
        fs::write(root.join("main.rs"), "the needle is here\n").unwrap();
        fs::write(root.join("notes.md"), "the needle is there\n").unwrap();
        fs::write(root.join("plain.txt"), "the needle is everywhere\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        wait_for_the_search(&mut panel);
        assert_eq!(panel.hits().len(), 3, "every file is searched at first");

        // The box of the kinds of file is shown, and the Rust files are kept.
        panel.handle_key(&character("t"), None, false, true);
        panel.type_text("rs");
        assert_eq!(panel.focus(), SearchFocus::Type);
        assert_eq!(panel.hits().len(), 1, "only the Rust file is left");
        assert_eq!(panel.hits()[0].path, root.join("main.rs"));
        assert!(
            panel.status().contains("类型 rs"),
            "the panel says: {}",
            panel.status()
        );
    }

    #[test]
    fn the_kinds_of_file_keep_the_places_of_several_kinds() {
        let root = scratch("search-panel-keeps-several-kinds");
        fs::write(root.join("main.rs"), "needle\n").unwrap();
        fs::write(root.join("notes.md"), "needle\n").unwrap();
        fs::write(root.join("plain.txt"), "needle\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        wait_for_the_search(&mut panel);

        panel.handle_key(&character("t"), None, false, true);
        panel.type_text("rs,md");
        assert_eq!(
            panel.hits().len(),
            2,
            "the Rust file and the Markdown file are left"
        );
    }

    #[test]
    fn the_box_of_the_kinds_of_file_is_hidden_when_it_is_turned_off() {
        let root = scratch("search-panel-hides-the-kinds");
        fs::write(root.join("main.rs"), "needle\n").unwrap();
        fs::write(root.join("plain.txt"), "needle\n").unwrap();

        let mut panel = SearchPanel::new(vec![root.clone()], "needle");
        panel.start_search();
        wait_for_the_search(&mut panel);

        panel.handle_key(&character("t"), None, false, true);
        panel.type_text("rs");
        assert_eq!(panel.hits().len(), 1);

        // The box is turned off: the filter is off with it, and the places
        // of every file are shown again.
        panel.handle_key(&character("t"), None, false, true);
        assert_eq!(panel.focus(), SearchFocus::Input);
        assert_eq!(panel.hits().len(), 2, "the filter is not in force any more");
    }

    #[test]
    fn the_places_of_a_file_without_an_ending_are_kept_when_nothing_is_asked_for() {
        let hit = SearchHit {
            path: PathBuf::from("Makefile"),
            line: 1,
            text: "needle".to_owned(),
            end_line: None,
            score: None,
        };
        assert!(
            keeps_the_kind("", &hit),
            "no kind is asked for, every file is kept"
        );
        assert!(
            !keeps_the_kind("rs", &hit),
            "a file without an ending is not a Rust file"
        );
    }

    #[test]
    fn the_box_of_the_kinds_of_file_is_in_the_side_bar() {
        use crate::editor_view::ShaperMeasurer;
        use mobius_render::TextShaper;

        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");
        panel.handle_key(&character("t"), None, false, true);
        panel.type_text("rs");

        let mut scene = FrameScene::default();
        let mut shaper = TextShaper::new();
        let mut measurer = ShaperMeasurer::new(&mut shaper, TextFamily::SansSerif);
        let theme = crate::theme::builtin::registry().default_theme().palette;
        let area = Rect::new(48.0, 58.0, 220.0, 600.0);
        let viewport = Rect::new(0.0, 0.0, 1280.0, 800.0);
        draw_sidebar_boxes(
            &mut scene,
            viewport,
            &panel,
            area,
            true,
            &mut measurer,
            &theme,
            &crate::i18n::Translator::new(crate::i18n::Locale::ZhCn),
        );

        assert!(
            scene.glyph_runs.iter().any(|run| run.text.contains("rs")),
            "the kinds of file are written in a box of their own"
        );
        // The box of the kinds of file is under the box of the text.
        assert!(
            sidebar_boxes_height(&panel) > SIDEBAR_FIELD_HEIGHT + 2.0 * SIDEBAR_FIELD_INSET,
            "there is room for two boxes"
        );
    }

    #[test]
    fn empty_sidebar_search_exposes_clickable_match_and_replace_controls() {
        let mut panel = SearchPanel::new(Vec::new(), "");
        let area = Rect::new(48.0, 58.0, 220.0, 600.0);
        for bounds in sidebar_inline_controls(area) {
            let origin = bounds.origin;
            assert!(panel.press_sidebar_field(
                area,
                Point {
                    x: origin.x + 1.0,
                    y: origin.y + 1.0
                }
            ));
        }
        let origin = sidebar_disclosure(area).origin;
        assert!(panel.press_sidebar_field(
            area,
            Point {
                x: origin.x + 1.0,
                y: origin.y + 1.0
            }
        ));
        for index in 0..3 {
            let bounds = sidebar_auxiliary_controls(&panel, area)[index];
            let origin = bounds.origin;
            assert!(panel.press_sidebar_field(
                area,
                Point {
                    x: origin.x + 1.0,
                    y: origin.y + 1.0
                }
            ));
        }
        assert!(panel.is_case_sensitive() && panel.is_whole_word() && panel.is_regex());
        assert!(panel.is_replacing() && panel.is_semantic() && panel.show_path && panel.show_type);
        let origin = sidebar_disclosure(area).origin;
        assert!(panel.press_sidebar_field(
            area,
            Point {
                x: origin.x + 1.0,
                y: origin.y + 1.0
            }
        ));
        assert!(!panel.is_replacing());
    }

    #[test]
    fn the_box_of_the_kinds_of_file_can_be_pressed_in_the_side_bar() {
        let mut panel = SearchPanel::new(vec![PathBuf::from("C:\\project")], "needle");
        panel.handle_key(&character("t"), None, false, true);

        let area = Rect::new(48.0, 58.0, 220.0, 600.0);
        // The second box is the one of the kinds of file.
        let bounds = sidebar_fields(&panel, area)[1].2;
        let point = Point {
            x: bounds.origin.x + 4.0,
            y: bounds.origin.y + 4.0,
        };
        assert!(panel.press_sidebar_field(area, point));
        assert_eq!(panel.focus(), SearchFocus::Type);
    }

    #[test]
    fn the_shared_index_holds_the_index_and_the_reason_it_was_not_written() {
        let shared = SharedSemanticIndex::of(None);
        assert!(shared.lock().is_none(), "there is no index yet");

        shared.say_the_problem(Some("没有地方写了".to_owned()));
        assert_eq!(
            shared.take_the_problem().as_deref(),
            Some("没有地方写了"),
            "the reason waits until the window asks for it"
        );
        assert!(
            shared.take_the_problem().is_none(),
            "the reason is said only once"
        );
    }

    #[test]
    fn the_shared_index_is_the_same_one_in_every_hand() {
        let shared = SharedSemanticIndex::of(None);
        let other = shared.clone();
        shared.say_the_problem(Some("写不下来".to_owned()));

        assert_eq!(
            other.take_the_problem().as_deref(),
            Some("写不下来"),
            "the hand that asks is not the hand that writes"
        );
    }
}
