// The editing behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Puts the caret and the first line of a file back.
    ///
    /// The file on disk may have changed since the session was written — a
    /// place that is past its end is brought inside it, and a caret that
    /// would fall inside a character is moved back to the start of that
    /// character. A place that cannot be put back is not a reason to refuse
    /// to open the file.
    pub(crate) fn restore_the_reading_place(&mut self, index: usize, file: &session::OpenFile) {
        let Some(pane) = self.panes.get_mut(index) else {
            return;
        };
        let text = pane.editor.text();
        if let Some(caret) = file.caret {
            let mut caret = (caret as usize).min(text.len());
            while caret > 0 && !text.is_char_boundary(caret) {
                caret -= 1;
            }
            pane.editor.set_carets(&[TextOffset(caret)]);
        }
        if let Some(scroll) = file.scroll {
            let lines = pane.editor.buffer().line_count();
            pane.view.view.first_line = (scroll as usize).min(lines.saturating_sub(1));
        }
    }

    /// Cancels the selection: one caret is left.
    ///
    /// The escape key does that, and the box of text goes with it.
    pub(crate) fn cancel_the_selection(&mut self) {
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.editor.collapse_to_primary();
        pane.column = None;
    }

    /// Opens a box of text, or moves the one that is open.
    ///
    /// A box is the same columns of several lines: the corner that moves says
    /// how far the box reaches. The box belongs to the file that is on screen,
    /// so it is where it was when the file is left and come back to.
    pub(crate) fn column_select(&mut self, direction: multicursor::Direction) -> bool {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let caret = pane.editor.caret().0;
        // The box opens at the caret, or the box that is open moves one step
        // further.
        let mut box_ = match pane.column {
            Some(box_) => box_,
            None => multicursor::ColumnSelection::of(pane.editor.buffer(), caret),
        };
        if !box_.move_current(direction, pane.editor.buffer()) {
            // The edge of the text is the end of the road.
            return false;
        }
        let ranges = multicursor::ranges(pane.editor.buffer(), &box_);
        pane.editor.set_selection_ranges(&ranges);
        pane.column = Some(box_);
        self.status = Some(format!("列选择：{} 行", ranges.len()));
        true
    }

    /// Adds a caret on the next place the same word appears.
    ///
    /// The first press takes the word under the caret; every press after that
    /// adds the next place the word appears. The word is the one the rename
    /// uses: a run of letters, digits and underscores.
    pub(crate) fn add_the_next_word(&mut self) -> bool {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let primary = *pane.editor.selection();
        let taken: Vec<Range<usize>> = pane
            .editor
            .selections()
            .iter()
            .map(|selection| {
                let range = selection.range(buffer);
                range.start.0..range.end.0
            })
            .collect();
        // The word that is already selected, or the word under the caret.
        let word = if primary.is_empty(buffer) {
            rename::word_at_caret(buffer, primary.head(buffer).0)
        } else {
            let range = primary.range(buffer);
            Some((range.start.0, range.end.0))
        };
        let Some((start, end)) = word else {
            self.status = Some("光标处没有词".to_owned());
            return false;
        };
        // Everything that is read from the text is read before the text is
        // changed: the borrow of the buffer and the change cannot live
        // together.
        let text = buffer.slice(TextOffset(start)..TextOffset(end));
        let empty = primary.is_empty(buffer);
        let from = primary.range(buffer).end.0;
        if empty {
            // The first press only takes the word: the next press is the one
            // that looks for the next place.
            pane.editor.select_range(TextOffset(start), TextOffset(end));
            self.status = Some(format!("选中了 {text}"));
            return true;
        }
        let Some(found) = multicursor::next_occurrence(buffer, &text, from, &taken) else {
            self.status = Some("没有下一个了".to_owned());
            return false;
        };
        // The new place is selected like the others: editing then reaches all
        // of them at once.
        let mut ranges: Vec<Range<TextOffset>> = taken
            .iter()
            .map(|range| TextOffset(range.start)..TextOffset(range.end))
            .collect();
        ranges.push(TextOffset(found.start)..TextOffset(found.end));
        pane.editor.set_selection_ranges(&ranges);
        self.status = Some(format!("又选中了一处 {text}"));
        true
    }

    /// 把光标下那个词的每一处都选中。
    ///
    /// Ctrl+F2 走这条路。之后打的那个字会同时落到每一处去：改一个名字和
    /// 改整个文件里所有同名的东西，中间隔着的就是这一个键。VS Code 给
    /// 这个键的就是这个意思。
    pub(crate) fn select_all_the_places_the_word_is_in(&mut self) {
        // 太多处一起选中时，编辑器的负担会大得让人后悔按了这个键。
        // 到这个数就停，并把实情说出来，而不是把机器拖住。
        const THE_MOST_PLACES: usize = 10_000;
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let primary = *pane.editor.selection();
        // 已经选中的那一片，或者光标下的那个词。
        let word = if primary.is_empty(buffer) {
            rename::word_at_caret(buffer, primary.head(buffer).0)
        } else {
            let range = primary.range(buffer);
            Some((range.start.0, range.end.0))
        };
        let Some((start, end)) = word else {
            self.status = Some("光标处没有词".to_owned());
            return;
        };
        let text = buffer.slice(TextOffset(start)..TextOffset(end));
        if text.is_empty() {
            self.status = Some("光标处没有词".to_owned());
            return;
        }
        // 一处一处地找。已经找到的地方不会再被找到一次，所以这个循环一定
        // 会停：找不到新地方的时候它就停了。
        let mut places: Vec<Range<usize>> = Vec::new();
        let mut from = 0;
        while places.len() < THE_MOST_PLACES {
            let Some(found) = multicursor::next_occurrence(buffer, &text, from, &places) else {
                break;
            };
            from = found.start + 1;
            places.push(found);
        }
        if places.is_empty() {
            self.status = Some(format!("文件里没有 {text}"));
            return;
        }
        let ranges: Vec<Range<TextOffset>> = places
            .iter()
            .map(|place| TextOffset(place.start)..TextOffset(place.end))
            .collect();
        pane.editor.set_selection_ranges(&ranges);
        self.status = Some(format!("选中了 {text} 的 {} 处", ranges.len()));
    }

    /// 把光标左边那个词删掉。
    ///
    /// Ctrl+Backspace 走这条路：写错了半个词想把它拿掉时，方向键是绕远路
    /// ——按住 ctrl 按退格，词连着它后面的空白一起没了。
    pub(crate) fn delete_the_word_on_the_left(&mut self) {
        let tab = front_tab(&self.groups);
        let result = self.panes[tab].editor.delete_word_left();
        self.after_the_edit_was_made(result, "那个词删不掉");
    }

    /// 把光标右边那个词删掉。
    ///
    /// Ctrl+Delete 走这条路：光标停在词中间时，把右半边连着后面的空白
    /// 一起拿走。
    pub(crate) fn delete_the_word_on_the_right(&mut self) {
        let tab = front_tab(&self.groups);
        let result = self.panes[tab].editor.delete_word_right();
        self.after_the_edit_was_made(result, "那个词删不掉");
    }

    /// Collects the answer of the highlighter.
    ///
    /// The highlighter runs on a thread of its own, so the window keeps
    /// drawing while the answer is being made. The answer belongs to a
    /// version of the text: an answer that arrives after the text changed
    /// again is about a text that is gone, and is dropped.
    pub(crate) fn pump_syntax(&mut self) -> bool {
        let pane = &mut self.panes[front_tab(&self.groups)];
        let version = pane.editor.version();
        let visible = pane.view.visible_range();
        let bytes = pane.editor.buffer().len().0;
        let lines = pane.editor.buffer().line_count();

        // The bracket next to the caret is the only thing about the caret
        // that the highlighter is asked about. A caret in the middle of a
        // word has nothing to do with brackets, and asking about it would
        // copy the whole document for nothing.
        let caret = pane.editor.caret().0;
        let wanted = wanted_caret(pane.editor.buffer(), caret);

        // The caret cannot be inside a folded region: the text is not on the
        // screen, and a caret that cannot be seen is a caret that is lost.
        pane.folds.unfold_at(pane.editor.buffer_mut(), caret);
        // The view has to know which regions are folded: the lines of a folded
        // region are not drawn.
        pane.tell_the_view_about_the_folds();

        // A file that is too big is not parsed at all. The decision is made
        // here, on the thread that draws the picture, so the text of a huge
        // file is never copied for a parse that will not happen: the cost of
        // typing in a big file does not grow with the file.
        if !pane.policy.allows(bytes, lines) {
            pane.asked = Some((version, visible, wanted));
            let changed = !pane.degraded || !pane.highlights.is_empty() || pane.matching.is_some();
            pane.degraded = true;
            pane.highlights.clear();
            pane.matching = None;
            return changed;
        }

        if pane.asked.as_ref() != Some(&(version, visible.clone(), wanted)) {
            pane.syntax
                .request_buffer(pane.editor.buffer(), visible.clone(), caret);
            pane.asked = Some((version, visible, wanted));
        }
        let Some(outcome) = pane.syntax.poll() else {
            return false;
        };
        if outcome.version != pane.editor.version() {
            // The text changed while the highlighter was working.
            return false;
        }
        let changed = outcome.highlights != pane.highlights
            || outcome.degraded != pane.degraded
            || outcome.matching != pane.matching
            || outcome.foldables != pane.foldables;
        pane.highlights = outcome.highlights;
        pane.degraded = outcome.degraded;
        pane.matching = outcome.matching;
        pane.foldables = outcome.foldables;
        // The parts the language server knows are foldable are arrows too: a
        // tree that does not see a region is not a reason the region is not
        // there.
        if !pane.server_folds.is_empty() {
            let server_folds = pane.server_folds.clone();
            let buffer = pane.editor.buffer();
            let mut extra = Vec::new();
            for (start, end) in server_folds {
                if end <= start || end >= buffer.line_count() {
                    continue;
                }
                if pane
                    .foldables
                    .iter()
                    .any(|foldable| foldable.line == start && foldable.end_line == end)
                {
                    continue;
                }
                let first = buffer.line_range(start);
                let last = buffer.line_range(end);
                extra.push(Foldable {
                    origin: first.start.0,
                    line: start,
                    end_line: end,
                    start: first.end.0,
                    end: last.end.0,
                });
            }
            pane.foldables.extend(extra);
        }
        // A fold whose region is not there any more is forgotten: it would
        // hide lines that nothing can open again.
        let shown = pane.view.visible_range();
        pane.folds
            .forget_the_gone(pane.editor.buffer_mut(), &pane.foldables, shown);
        changed
    }

    /// Reads the file of a tab again, throwing away the changes in the buffer.
    pub(crate) fn reload_tab(&mut self, tab: TabId) {
        let Some(index) = self.tabs_state.tabs.index_of(tab) else {
            return;
        };
        let Some(path) = self.panes[index]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            return;
        };
        match self.workspace.open(&path) {
            Ok(document) => {
                let text = document.saved_text().to_owned();
                self.panes[index].editor.load_text(text);
                self.panes[index].document = Some(document);
                // The text of the file is new, so the folds of the old text
                // are of no use any more.
                let pane = &mut self.panes[index];
                pane.folds.clear(pane.editor.buffer_mut());
                self.status = Some(format!("已重新加载 {}", path.display()));
            }
            Err(error) => {
                self.status = Some(format!("重新加载失败：{error}"));
            }
        }
    }

    /// Grabs the viewport or jumps to the part of the file clicked on the map.
    ///
    /// The map shows the whole file, so a click on it says where in the file
    /// the person wants to be. The caret stays where it is: the map is for
    /// finding a place, not for moving the caret.
    pub(crate) fn press_minimap(&mut self, point: Point, column: usize, layout: &WindowLayout) {
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        let Some(minimap) = place.minimap else {
            return;
        };
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        let pane = &mut self.panes[tab];
        let total = pane.editor.buffer().line_count();
        let visible =
            ((place.body.size.height / pane.view.zoom().line_height()).floor() as usize).max(1);
        let first = pane.view.view.first_line;
        let fraction = pane.view.view.scroll_y / pane.view.zoom().line_height();
        let map = pane.view.minimap(pane.editor.buffer());
        let (top, bottom) =
            map.geometry(minimap)
                .viewport_edges(minimap, first as f32 + fraction, visible);
        if point.y >= top && point.y <= bottom {
            self.layout_state.minimap_drag = Some(MinimapDrag {
                column,
                tab,
                start_y: point.y,
                start_line: first as f32 + fraction,
                target_line: first as f32 + fraction,
                following: true,
            });
            return;
        }
        let Some(line) = map.line_at(point.y, minimap) else {
            return;
        };
        let first = line
            .saturating_sub(visible / 2)
            .min(total.saturating_sub(visible));
        pane.view.view.first_line = first;
        pane.view.view.scroll_y = 0.0;
        // A press outside the viewport first moves the viewport to that
        // place. Keep the press as a drag as well: people commonly press a
        // distant part of the minimap and continue moving without releasing
        // the button.
        self.layout_state.minimap_drag = Some(MinimapDrag {
            column,
            tab,
            start_y: point.y,
            start_line: first as f32,
            target_line: first as f32,
            following: true,
        });
    }

    /// Puts the caret on a line of the file that is open.
    pub(crate) fn go_to_line(&mut self, line: usize) {
        let pane = &mut self.panes[front_tab(&self.groups)];
        let buffer = pane.editor.buffer();
        if line == 0 || line > buffer.line_count() {
            return;
        }
        let offset = buffer.line_range(line - 1).start.0;
        pane.editor.set_carets(&[TextOffset(offset)]);
    }

    pub(crate) fn current_navigation_place(&self) -> Option<NavigationPlace> {
        let pane = self.panes.get(front_tab(&self.groups))?;
        let path = pane.document.as_ref()?.path().to_path_buf();
        let line = pane.editor.buffer().line_of_offset(pane.editor.caret().0) + 1;
        Some(NavigationPlace { path, line })
    }

    /// Records the change the agent proposed for the file that is open.
    ///
    /// The version of the buffer at this moment is the baseline: it is what
    /// the change is compared against when the user approves it. When the
    /// panel already holds a baseline — it was recorded when the change
    /// arrived — that one is used.
    pub(crate) fn note_pending_diff(&mut self, path: String, patch: Option<String>) {
        let Some(pane) = self.panes.get(front_tab(&self.groups)) else {
            return;
        };
        let current_version = pane.editor.version();
        let current_text = pane.editor.text();
        let baseline = self
            .agent_state
            .agent
            .as_ref()
            .and_then(|session| session.panel().diff_for(&path))
            .and_then(|proposal| {
                Some((
                    proposal.base_version.unwrap_or(current_version),
                    proposal.base_text.clone()?,
                ))
            });
        let (base_version, base_text) = baseline.unwrap_or((current_version, current_text));
        self.panels_state.pending_diff = Some(PendingDiff {
            patch,
            base_version,
            base_text,
            path,
        });
    }

    /// Scrolls the body so that the caret is on screen.
    pub(crate) fn keep_caret_visible(&mut self, scale_factor: f64) {
        let pane = &self.panes[front_tab(&self.groups)];
        let total_lines = pane.editor.buffer().line_count();
        let visible = self.visible_lines(scale_factor);
        let caret = pane.editor.caret().0;
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view
            .ensure_caret_visible(pane.editor.buffer(), caret, total_lines, visible);
    }

    /// Keeps an editor action in view when it actually moved or changed text.
    ///
    /// Windows can deliver system keys such as Print Screen to the focused
    /// window. Those keys must not pull a manually scrolled viewport back to
    /// a caret that is intentionally off screen.
    pub(crate) fn keep_changed_editor_input_visible(
        &mut self,
        scale_factor: f64,
        previous_caret: usize,
        previous_version: u64,
    ) {
        let pane = &self.panes[front_tab(&self.groups)];
        if pane.editor.caret().0 != previous_caret
            || pane.editor.buffer().version() != previous_version
        {
            self.keep_caret_visible(scale_factor);
        }
    }

    /// Handles a mouse press in the editor body.
    ///
    /// Ctrl+click adds a caret instead of moving the one that is there.
    pub(crate) fn press_body(&mut self, scale_factor: f64) {
        if self.search_state.replace_review.is_some() {
            return;
        }
        let Some(cursor) = self.cursor else {
            return;
        };
        if let Some(prompt) = self.panels_state.prompt {
            let size = self.window_size(scale_factor);
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            let text = prompt.text();
            let action = self.renderer.as_mut().and_then(|renderer| {
                let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
                crate::frame::prompt_action_at(viewport, &text, cursor, &mut measurer)
            });
            if let Some(action) = action {
                self.handle_prompt_key(&Key::Character(action.to_string()));
            }
            // The dialog is modal: clicks on its backdrop do not reach the
            // document or panels behind it.
            return;
        }
        // A click takes the keyboard away from the tree first: the row that is
        // clicked gives it back to the tree at the end.
        self.explorer_state.explorer_focus = false;
        let size = self.window_size(scale_factor);
        if self.press_in_a_picker(cursor, size) {
            return;
        }
        if self.press_in_a_menu(cursor, size) {
            return;
        }
        self.press_in_the_body(cursor, size, scale_factor);
    }

    /// Switches the document on screen between its source and its preview.
    ///
    /// The source is the text that is edited; the preview is the same file the
    /// way it reads when it is rendered — the headings, the lists, the code
    /// blocks. The switch in the row above the text, the command and its key
    /// all come here: a person who switches back gets the text with the caret
    /// where it was, because the buffer was never touched.
    pub(crate) fn toggle_the_document_preview(&mut self) {
        if self.language_state.document_preview.is_some() {
            self.close_the_document_preview();
            return;
        }
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(path) = pane
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.say_the_file_has_no_preview();
            return;
        };
        let version = pane.editor.version();
        if self
            .language_state
            .cached_document_preview
            .as_ref()
            .is_some_and(|preview| preview.belongs_to(&path, version))
        {
            self.language_state.document_preview =
                self.language_state.cached_document_preview.take();
            return;
        }
        self.language_state.cached_document_preview = None;
        let snapshot = pane.editor.snapshot();
        let event_proxy = self.event_proxy.clone();
        self.language_state.document_preview = document_preview::Preview::start(
            &path,
            version,
            move || snapshot.text(),
            move || {
                if let Some(event_proxy) = event_proxy {
                    let _ = event_proxy.send_event(AppEvent::BackgroundReady);
                }
            },
        );
        if self.language_state.document_preview.is_none() {
            self.say_the_file_has_no_preview();
        }
    }

    pub(crate) fn close_the_document_preview(&mut self) {
        if let Some(preview) = self.language_state.document_preview.take() {
            self.language_state.cached_document_preview = Some(preview);
        }
    }

    /// Takes a completed preview model from its worker.
    pub(crate) fn pump_document_preview(&mut self) -> bool {
        self.language_state
            .document_preview
            .as_mut()
            .is_some_and(document_preview::Preview::poll)
            || self
                .language_state
                .cached_document_preview
                .as_mut()
                .is_some_and(document_preview::Preview::poll)
    }

    /// Says that a file of this kind has no preview to switch to.
    fn say_the_file_has_no_preview(&mut self) {
        self.status = Some(
            self.settings_state
                .translator
                .t("document.unsupported")
                .to_owned(),
        );
    }

    /// Handles a press that a picker takes.
    ///
    /// The picker of the tasks, the picker of the terminal profiles, the list
    /// of the debug configurations and the command palette float over the
    /// window: while one of them is open it takes the click. A click that
    /// misses the picker closes it, the way it closes the box of the quick
    /// open. Returns true when the picker took the click.
    fn press_in_a_picker(&mut self, cursor: Point, size: Size) -> bool {
        if let Some(picker) = self.tasks_state.task_picker.as_ref() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(number) = picker.task_at(cursor, viewport) {
                self.tasks_state.task_picker = None;
                let definition = self.tasks_state.task_definitions.tasks.get(number).cloned();
                if let Some(definition) = definition {
                    self.run_the_task(&definition);
                }
            } else {
                // The picker floats over the editor: a click that misses it
                // closes it.
                self.tasks_state.task_picker = None;
                self.restore_focus_from_control();
                self.status = Some("关掉了任务列表".to_owned());
            }
            return true;
        }
        if let Some(picker) = self.tasks_state.profile_picker.as_ref() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(number) = picker.profile_at(cursor, viewport) {
                self.tasks_state.profile_picker = None;
                let profiles = self.the_terminal_profiles();
                if let Some(profile) = profiles.profiles.get(number) {
                    let name = profile.name.clone();
                    self.remember_the_default_profile(&name);
                }
            } else {
                // The picker floats over the editor: a click that misses it
                // closes it.
                self.tasks_state.profile_picker = None;
                self.restore_focus_from_control();
                self.status = Some("关掉了终端配置列表".to_owned());
            }
            return true;
        }
        if let Some(picker) = self.debug_state.launch_picker.as_ref() {
            let panel = crate::launch::panel_bounds(size, picker.configurations().len());
            if !panel.contains(cursor) {
                // The picker floats over the editor: a click that misses it
                // closes it.
                self.debug_state.launch_picker = None;
                self.restore_focus_from_control();
                self.status = Some("没挑配置".to_owned());
            }
            return true;
        }
        if let Some(palette) = self.search_state.palette.as_ref() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(command) = palette.command_at(cursor, viewport) {
                let id = command.id.clone();
                self.search_state.palette = None;
                self.ui
                    .overlays
                    .close(&ui_runtime::UiOverlayId::COMMAND_PALETTE);
                self.dispatch_action(
                    app_action::Action::command(id),
                    app_action::DispatchContext::new(app_action::DispatchSource::CommandPalette),
                );
            }
            return true;
        }
        false
    }

    /// Opens the menu of the right button of the editor.
    ///
    /// The menu floats over the text, at the place where the button was
    /// pressed, the way the menu of the right button floats over the text in
    /// VS Code. The column that was pointed at takes the keyboard, so that
    /// the commands of the menu act on the document that was pointed at and
    /// not on another one.
    pub(crate) fn press_editor_context_menu(&mut self, size: Size) -> bool {
        let Some(cursor) = self.cursor else {
            return false;
        };
        let layout = self.window_layout(size);
        let Some(column) = layout.column_at(cursor) else {
            self.panels_state.editor_menu = None;
            return false;
        };
        let Some(place) = layout.columns.get(column) else {
            self.panels_state.editor_menu = None;
            return false;
        };
        // The menu belongs to the text of the document: the bar of the tabs,
        // the path above the text and the margin are not the text, and they
        // have their own right button.
        if !place.body.contains(cursor) {
            self.panels_state.editor_menu = None;
            return false;
        }
        self.groups.activate(column);
        let context = self.command_context();
        self.panels_state.editor_menu =
            Some(EditorMenu::with_commands(cursor, &self.commands, &context));
        self.tabs_state.tab_menu = None;
        self.explorer_state.explorer_menu = None;
        true
    }

    /// Runs the command of the item that was picked in the menu of the editor.
    ///
    /// The menu itself does nothing: it says the name of the command, and the
    /// command is run the way every other command is run — the same way
    /// whether the key was pressed, the item of the panel of the commands was
    /// picked, or this item of this menu was.
    pub(crate) fn run_editor_menu_action(&mut self, action: EditorMenuAction) {
        let id = action.command();
        self.dispatch_action(
            app_action::Action::command(id),
            app_action::DispatchContext::new(app_action::DispatchSource::Menu),
        );
    }

    /// Handles the keys of the menu of the editor.
    ///
    /// While the menu is open it takes every key: a key that is typed into
    /// the document behind it is not a key of the menu. The arrows walk the
    /// items, Enter runs the one that is pointed at, and Esc closes the menu.
    pub(crate) fn handle_editor_menu_key<T: AsRef<str>>(&mut self, key: &Key<T>) -> bool {
        let Some(mut menu) = self.panels_state.editor_menu.take() else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Escape) => {}
            Key::Named(NamedKey::ArrowDown) => {
                menu.select_next();
                self.panels_state.editor_menu = Some(menu);
            }
            Key::Named(NamedKey::ArrowUp) => {
                menu.select_previous();
                self.panels_state.editor_menu = Some(menu);
            }
            Key::Named(NamedKey::Enter) => {
                if let Some(action) = menu.activate() {
                    self.run_editor_menu_action(action);
                }
            }
            _ => self.panels_state.editor_menu = Some(menu),
        }
        true
    }

    /// Handles a press that a menu takes.
    ///
    /// The menu of the bar that is open, the menu of a tab, the menu of the
    /// explorer and the menu of the editor lie over the window: while one of
    /// them is open it takes the click. Returns true when the menu took the
    /// click.
    fn press_in_a_menu(&mut self, cursor: Point, size: Size) -> bool {
        // The menu of the editor floats over the text, so it is the one that
        // is on top: it is asked first.
        if let Some(menu) = self.panels_state.editor_menu.take() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(action) = menu.hit(cursor, viewport) {
                self.run_editor_menu_action(action);
            }
            return true;
        }
        // The menu of the bar that is open takes the click: a click on one of
        // its things runs that thing, a click on another title opens that
        // menu, and a click anywhere else closes the menu.
        if self.tabs_state.app_menu.is_some() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            let layout = self.window_layout(size);
            self.press_app_menu(cursor, &layout, viewport);
            return true;
        }
        if let Some(menu) = self.tabs_state.tab_menu.take() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(action) = menu.hit(cursor, viewport) {
                self.run_tab_menu_action(&menu, action);
            }
            return true;
        }
        if let Some(menu) = self.explorer_state.explorer_menu.take() {
            let viewport = Rect::new(0.0, 0.0, size.width, size.height);
            if let Some(action) = menu.hit(cursor, viewport) {
                self.run_explorer_menu_action(&menu, action);
            }
            return true;
        }
        false
    }

    /// Handles a press that reaches the body of the window.
    ///
    /// The floats over the body, the panels around it and the text of the
    /// document all take the click here. Returns true when the body took the
    /// click.
    pub(crate) fn press_in_the_body(&mut self, cursor: Point, size: Size, scale_factor: f64) {
        if self.press_in_a_float(cursor, size) {
            return;
        }
        let layout = self.window_layout(size);
        if self.press_on_the_edges(cursor, size, &layout) {
            return;
        }
        self.press_in_the_content(cursor, &layout, scale_factor);
    }

    /// Handles a press that a float over the body takes.
    ///
    /// The picker of the files and the messages float over the window: while
    /// one of them is open it takes the click. Returns true when the float
    /// took the click.
    fn press_in_a_float(&mut self, cursor: Point, size: Size) -> bool {
        // The picker of the files takes the click while it is open: a click on
        // a row opens that file, and a click outside closes the picker. The
        // document behind it does not get the click.
        if self.search_state.quick_open.is_some() {
            self.press_quick_open(cursor, size);
            return true;
        }
        // The messages float over the window, and the bell of them is in the
        // bar at the bottom: a click on either of them is not a click on the
        // document.
        if self.press_a_message(cursor, size) {
            return true;
        }
        false
    }

    /// Handles a press that the edges of the window take.
    ///
    /// The line between the panels, the panel at the bottom, the bar with the
    /// activities and the bar with the menu sit at the edge of the window: a
    /// click on one of them belongs to it. Returns true when an edge took the
    /// click.
    fn press_on_the_edges(&mut self, cursor: Point, size: Size, layout: &WindowLayout) -> bool {
        if !self.a_modal_is_open()
            && let Some(edge) = panel_edge_at(layout, cursor)
        {
            self.layout_state.resizing_panel = Some(edge);
            if matches!(edge, PanelEdge::Bottom) {
                self.layout_state.bottom_tab = self.visible_bottom_tab();
            }
            return true;
        }
        if let Some(tab) = self.visible_bottom_tab()
            && layout.bottom_height > bottom_panel::HEADER
            && layout.bottom_panel.contains(cursor)
        {
            let panel = layout.bottom_panel;
            match bottom_panel::hit(panel, cursor) {
                Some(bottom_panel::Action::Hide) => self.hide_bottom_panel(),
                Some(bottom_panel::Action::Select(selected)) => {
                    self.select_bottom_tab(selected);
                    match selected {
                        BottomTab::Terminal if self.tasks_state.terminals.is_empty() => {
                            self.open_terminal()
                        }
                        BottomTab::DebugConsole if self.debug_state.debug.is_some() => {
                            self.open_console()
                        }
                        _ => {}
                    }
                }
                None if tab == BottomTab::Problems => {
                    let body = bottom_panel::content(panel);
                    // The filter row is above the problems: a click on it gives
                    // the keyboard to the filter, and a click on a problem
                    // takes it away again.
                    let filter_row = Rect::new(
                        body.origin.x,
                        body.origin.y,
                        body.size.width,
                        problem_filter::ROW_HEIGHT,
                    );
                    if filter_row.contains(cursor) {
                        self.layout_state.problem_filter.set_focused(true);
                        self.status = Some("筛选问题：打字就能筛，Esc 把键盘还回来".to_owned());
                        return true;
                    }
                    self.layout_state.problem_filter.set_focused(false);
                    let rows = self.bottom_problem_rows(body);
                    if let Some(row) = sidebar::hit(&rows, cursor)
                        && let SideBarAction::OpenFileAt { path, line } = &row.action
                    {
                        self.jump_to_place(
                            NavigationPlace {
                                path: path.clone(),
                                line: *line,
                            },
                            true,
                        );
                    }
                }
                None if tab == BottomTab::DebugConsole => {
                    self.layout_state.console_has_focus = self.debug_state.console.is_some();
                    self.agent_state.agent_input_focused = false;
                    self.press_the_debug_panel(cursor, size);
                }
                None if tab == BottomTab::Terminal => {
                    self.layout_state.activity_focus = false;
                    self.agent_state.agent_input_focused = false;
                    self.tasks_state.terminal_has_focus = !self.tasks_state.terminals.is_empty();
                    // The row of the terminals is above the screen of the
                    // terminal: a click on one of them shows that one.
                    let total = self.tasks_state.terminals.len();
                    for number in 0..total {
                        let place = bottom_panel::the_terminal_tab(panel, number, total);
                        if place.contains(cursor) {
                            self.tasks_state.active_terminal = number;
                            self.tasks_state.terminal_has_focus = true;
                            break;
                        }
                    }
                }
                None => {}
            }
            return true;
        }
        // The bar with the activities is on the left of the window: a click
        // there picks the section of the side bar. The status bar is drawn
        // over the bottom of the bar, so it is not part of it.
        if layout.activity_bar.contains(cursor) && cursor.y < layout.status_bar.origin.y {
            self.take_the_keyboard_from_the_terminal();
            self.agent_state.agent_input_focused = false;
            if activity_bar::hit_settings(layout.activity_bar, cursor) {
                self.open_settings();
                return true;
            }
            self.press_activity_bar(cursor, layout);
            return true;
        }
        if let Some(renderer) = self.renderer.as_mut()
            && let Some(index) = menu_bar::index_at(
                layout.menu_bar,
                cursor,
                &mut RendererMeasurer::new(renderer, TextFamily::SansSerif),
            )
        {
            self.open_app_menu(index);
            return true;
        }
        false
    }

    /// Handles a press that the content of the window takes.
    ///
    /// The panel of the agent, the columns, the side bar and the text of the
    /// document are inside the window: a click on one of them belongs to it.
    fn press_in_the_content(&mut self, cursor: Point, layout: &WindowLayout, scale_factor: f64) {
        if layout.agent_panel.contains(cursor) {
            if let Some(permission) = self
                .agent_state
                .agent
                .as_ref()
                .and_then(|session| session.panel().pending_permission())
                && let Some((card, allow, deny)) = agent_permission_bounds(layout.agent_panel)
                && card.contains(cursor)
            {
                if crate::button_ui::hit(deny, cursor) {
                    self.answer_agent_permission(false);
                } else if crate::button_ui::hit(allow, cursor)
                    && permission.option_for("allow_once").is_some()
                {
                    self.answer_agent_permission(true);
                }
                return;
            }
            let running = self
                .agent_state
                .agent
                .as_ref()
                .is_some_and(AgentSession::is_running);
            if let Some((action, _)) = agent_header_actions(layout.agent_panel, running)
                .find(|(_, bounds)| bounds.contains(cursor))
            {
                match action {
                    AgentHeaderAction::Close => self.toggle_agent_panel(),
                    AgentHeaderAction::Settings => self.open_agent_settings(),
                    AgentHeaderAction::History => {
                        self.agent_state.agent_scroll.set(None);
                        if self.agent_state.agent_history_text.take().is_none() {
                            self.show_the_agent_history();
                            if self.agent_state.agent_history_text.is_some() {
                                self.agent_state.agent_scroll.set(Some(0.0));
                            }
                        }
                    }
                    AgentHeaderAction::Stop => self.cancel_agent_turn(),
                }
                return;
            }
            let link = self
                .agent_state
                .agent_links
                .borrow()
                .iter()
                .find(|link| link.bounds.contains(cursor))
                .cloned();
            if let Some(link) = link {
                let linked = PathBuf::from(&link.path);
                let linked = if linked.is_absolute() {
                    linked
                } else {
                    let open = self.open_path().map(PathBuf::from);
                    the_roots_of_the_project(open.as_deref())
                        .into_iter()
                        .next()
                        .map_or(linked.clone(), |root| root.join(linked))
                };
                if self.open_file(&linked)
                    && let Some(line) = link.line
                {
                    self.go_to_the_line(line.saturating_sub(1) as u32, None);
                }
                return;
            }
            self.focus_agent_input();
            let (_, send) = agent_composer_bounds(layout.agent_panel);
            if send.contains(cursor) && !self.agent_state.agent_input.text().trim().is_empty() {
                self.submit_agent_input();
            }
            return;
        }
        // Which column is the click in? The click gives the keyboard to the
        // column it is in: that is what the person means.
        let column = self.column_of_the_click(cursor, layout);
        if let Some(column) = column {
            self.layout_state.console_has_focus = false;
            self.layout_state.activity_focus = false;
            self.agent_state.agent_input_focused = false;
            self.take_the_keyboard_from_the_terminal();
            let Some(place) = layout.columns.get(column) else {
                return;
            };
            // The tab strip stays interactive above built-in pages.
            if place.tab_bar.contains(cursor) {
                self.press_tab_bar(cursor, column, layout);
                return;
            }
            // A page of the editor is not text: a click in it belongs to the
            // page, not to the document behind it.
            let front = self.groups.front_of(column);
            let kind = front
                .and_then(|tab| self.tabs_state.tabs.tabs().get(tab))
                .map(|tab| tab.kind);
            if let Some(kind @ (TabKind::Welcome | TabKind::Settings | TabKind::Shortcuts)) = kind {
                self.press_the_page(cursor, place, kind);
                return;
            }
            // A video page is a player: the click plays, pauses, or moves the
            // play head. It never reaches a document behind the page.
            if kind == Some(TabKind::Video) {
                if place.body.contains(cursor) {
                    self.press_video_page(cursor, place);
                }
                return;
            }
            // The path above the text: a click on a piece of it says where the
            // person wants to be. The switch at its right end is not a piece
            // of the path: a click on it switches the source and the preview.
            if place.breadcrumbs.contains(cursor) {
                let switch = (column == self.groups.active())
                    .then(|| self.document_toggle_area_in(place))
                    .flatten();
                if let Some(choice) =
                    switch.and_then(|rect| document_preview::toggle_choice(rect, cursor))
                {
                    let preview_open = self.language_state.document_preview.is_some();
                    if choice != preview_open {
                        self.toggle_the_document_preview();
                    }
                } else {
                    self.press_breadcrumbs(cursor, column, layout);
                }
                return;
            }
            // The strip with the line numbers: the arrow of a region is in it,
            // and a click on the arrow folds the region or opens it again.
            if place.gutter.size.width > 0.0 && place.gutter.contains(cursor) {
                self.press_gutter(cursor, column, layout);
                return;
            }
            // The map of the document is on the right of the text: a click on
            // it says where in the file to go.
            if let Some(minimap) = place.minimap
                && minimap.contains(cursor)
            {
                self.press_minimap(cursor, column, layout);
                return;
            }
        }
        if layout.sidebar.size.width > 0.0 && layout.sidebar.contains(cursor) {
            self.press_side_bar(cursor, layout.sidebar, layout.sidebar_content());
            return;
        }
        // The text of the document is in the column that was clicked.
        let Some(column) = column else {
            return;
        };
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        let body = place.body;
        if !body.contains(cursor) {
            return;
        }
        // The find bar floats over the text: a click on one of its buttons
        // turns a rule of the search on and off, and does not move the caret
        // of the document behind it.
        if self.find.is_some()
            && let Some(rule) = find_rule_at(
                body,
                self.find.as_ref().is_some_and(|find| find.replacing()),
                cursor,
            )
        {
            self.toggle_the_rule_of_the_search(rule);
            return;
        }
        // Alt+click adds another caret; Ctrl+click follows the definition,
        // matching the navigation gesture used by VS Code.
        let follow_definition = self.modifiers.control_key() && !self.modifiers.alt_key();
        let add = self.modifiers.alt_key();
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        // Shift with Alt and a drag makes a box of text: the same columns of
        // several lines. VS Code does it the same way, so the hand that
        // learned it there works here too.
        if self.modifiers.shift_key() && self.modifiers.alt_key() {
            self.start_a_column_drag(column, body, cursor);
            return;
        }
        let pane = &mut self.panes[tab];
        pane.view.press(
            &mut pane.editor,
            cursor.x - body.origin.x,
            cursor.y - body.origin.y,
            add,
        );
        // A double click picks the word under the pointer and a triple click
        // picks the line, the way they do in VS Code.
        let clicks = self.clicks.note(cursor, std::time::Instant::now());
        if clicks >= 2 {
            self.pick_the_word_or_the_line(tab, clicks);
        }
        self.keep_caret_visible(scale_factor);
        if follow_definition {
            // A link the language server knows is what the caret is on: it is
            // followed before the definition, because the person is pointing
            // at a link and not at a name.
            if self.follow_a_link_at_the_caret(tab) {
                return;
            }
            self.request_navigation(NavigationRequest::Definition);
        }
    }

    /// Follows the link the caret is on, when there is one.
    ///
    /// The link is a part of the document the server said points somewhere.
    /// A link to a page of the web is handed to the machine; a link to a file
    /// is opened in the editor.
    ///
    /// Returns whether a link was followed.
    pub(crate) fn follow_a_link_at_the_caret(&mut self, tab: usize) -> bool {
        let caret = self.panes[tab].editor.caret().0;
        let found = {
            let buffer = self.panes[tab].editor.buffer();
            self.panes[tab]
                .links
                .iter()
                .find(|link| {
                    let (Some(start), Some(end)) = (
                        lsp::offset_of(buffer, link.range.start),
                        lsp::offset_of(buffer, link.range.end),
                    ) else {
                        return false;
                    };
                    caret >= start && caret <= end
                })
                .map(|link| link.target.clone())
        };
        let Some(target) = found else {
            return false;
        };
        let Some(target) = target else {
            self.status = Some("这个链接没有说它指向哪里".to_owned());
            return true;
        };
        if let Some(path) = mobius_lsp::protocol::uri_to_path(&target) {
            self.open_file(&path);
            self.status = Some(format!("打开了链接指向的文件 {}", path.display()));
            return true;
        }
        match opener::open_outside(&target) {
            Ok(()) => self.status = Some(format!("在浏览器里打开 {target}")),
            Err(error) => self.status = Some(error),
        }
        true
    }

    /// Picks the word under the caret, or the line it is on.
    ///
    /// The second click picks the word and the third one picks the line.
    pub(crate) fn pick_the_word_or_the_line(&mut self, tab: usize, clicks: u32) {
        let pane = &mut self.panes[tab];
        let caret = TextOffset(pane.editor.caret().0);
        let buffer = pane.editor.buffer();
        let range = if clicks >= 3 {
            Some(mobius_editor_core::select::the_line_at(buffer, caret))
        } else {
            mobius_editor_core::select::the_word_at(buffer, caret)
        };
        let Some(range) = range else {
            return;
        };
        pane.editor.select_range(range.start, range.end);
    }

    /// Handles a click in the strip with the line numbers.
    ///
    /// The arrow of a region that can be folded is drawn in that strip: a
    /// click on it folds the region, and a click on it again opens it.
    pub(crate) fn press_gutter(&mut self, cursor: Point, column: usize, layout: &WindowLayout) {
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        let pane = &mut self.panes[tab];
        let line_height = pane.view.zoom().line_height();
        let caret_line = pane.editor.buffer().line_of_offset(pane.editor.caret().0);
        let has_fix = pane.annotations.iter().any(|annotation| {
            pane.editor.buffer().line_of_offset(annotation.range.start) == caret_line
        });
        let fix_hit = has_fix
            && pane
                .view
                .y_of_line(pane.editor.buffer(), caret_line)
                .is_some_and(|y| {
                    Rect::new(
                        place.gutter.origin.x + place.gutter.size.width - 20.0,
                        place.body.origin.y + y,
                        18.0,
                        line_height,
                    )
                    .contains(cursor)
                });
        if fix_hit {
            self.request_code_action();
            return;
        }
        for foldable in &pane.foldables {
            let Some(y) = pane.view.y_of_line(pane.editor.buffer(), foldable.line) else {
                continue;
            };
            if !folding::arrow_rect(place.gutter, y, line_height).contains(cursor) {
                continue;
            }
            // The arrow folds the region, or opens it again.
            if pane.folds.is_folded(pane.editor.buffer(), foldable) {
                pane.folds.unfold(pane.editor.buffer_mut(), foldable);
            } else {
                pane.folds.fold(pane.editor.buffer_mut(), foldable);
            }
            return;
        }
    }

    /// Folds every region of the file that can be folded.
    ///
    /// The regions the highlighter knows are the ones that begin on a line
    /// that is on screen. Folding the whole file needs the regions of the
    /// whole file, so the file is parsed once here and the regions of that
    /// parse are the answer.
    ///
    /// The parse is the price of the answer. It is paid once, when the
    /// command is pressed, and the file is the one the person is looking at.
    pub(crate) fn fold_every_region(&mut self) {
        let tab = front_tab(&self.groups);
        let Some(regions) = self.all_foldables_of(tab) else {
            self.status = Some("这个文件里没有可以折叠的区域".to_owned());
            return;
        };
        let folded = {
            let pane = &mut self.panes[tab];
            pane.folds.fold_all(pane.editor.buffer_mut(), &regions)
        };
        self.status = Some(format!("折叠了 {folded} 处"));
    }

    /// Opens every region of the file that is folded.
    pub(crate) fn open_every_region(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let count = pane.folds.len();
        pane.folds.clear(pane.editor.buffer_mut());
        self.status = Some(if count == 0 {
            "这个文件里没有折叠的区域".to_owned()
        } else {
            format!("展开了 {count} 处")
        });
    }

    /// Folds the region the caret is in, or opens it again.
    ///
    /// The region is the smallest one that holds the caret: a caret inside a
    /// function inside a module is in the function, and folding the module
    /// would take the caret out of sight.
    pub(crate) fn toggle_the_region_at_the_caret(&mut self) {
        let tab = front_tab(&self.groups);
        let Some(regions) = self.all_foldables_of(tab) else {
            self.status = Some("光标所在的地方没有可以折叠的区域".to_owned());
            return;
        };
        let caret = self.panes[tab].editor.caret().0;
        let Some(region) = regions
            .iter()
            .filter(|region| region.origin <= caret && caret <= region.end)
            .min_by_key(|region| region.end - region.origin)
        else {
            self.status = Some("光标所在的地方没有可以折叠的区域".to_owned());
            return;
        };
        let region = *region;
        let pane = &mut self.panes[tab];
        if pane.folds.is_folded(pane.editor.buffer(), &region) {
            pane.folds.unfold(pane.editor.buffer_mut(), &region);
            self.status = Some("展开了这一处".to_owned());
        } else {
            pane.folds.fold(pane.editor.buffer_mut(), &region);
            self.status = Some("折叠了这一处".to_owned());
        }
    }

    /// The regions of the whole file that can be folded.
    ///
    /// The highlighter answers for the part of the text that is on screen: a
    /// region that begins off the screen has no arrow next to it. The whole
    /// file needs the regions of the whole file, so the file is parsed once
    /// here and the regions of that parse are the answer.
    ///
    /// `None` when there is no answer: a file without a grammar has no
    /// regions, and a file that is too big to be parsed has none either.
    pub(crate) fn all_foldables_of(&self, tab: usize) -> Option<Vec<Foldable>> {
        let pane = &self.panes[tab];
        let path = pane.document.as_ref()?.path();
        let language = mobius_syntax::language_of_path(path)?;
        let text = pane.editor.text();
        let mut syntax = Syntax::new();
        syntax.set_language(Some(language));
        // The limits of the pane are the limits here: a file that the pane
        // does not highlight is a file that cannot be folded either.
        syntax.set_policy(pane.policy);
        syntax.parse_text(
            &text,
            pane.editor.version(),
            pane.editor.buffer().line_count(),
        );
        let regions = syntax.foldables_of_text(&text, 0..text.len());
        (!regions.is_empty()).then_some(regions)
    }

    /// Takes the person to the place of a frame in the code.
    ///
    /// The file of the frame is opened and the caret is put on the line the
    /// frame is on: that is where the program is.
    pub(crate) fn jump_to_the_frame(&mut self, index: usize) {
        let Some(debug) = self.debug_state.debug.as_ref() else {
            return;
        };
        let Some(frame) = debug.frames.get(index) else {
            return;
        };
        let Some((path, line)) = debug::place_of(frame) else {
            // The adapter did not say where the program is: the editor says
            // so instead of doing nothing.
            self.status = Some("这一帧没有位置，跳不了".to_owned());
            return;
        };
        if !self.open_file(&path) {
            // The file could not be opened: the reason was said already.
            return;
        }
        let pane = &mut self.panes[front_tab(&self.groups)];
        let offset = pane
            .editor
            .buffer()
            .line_range(line.saturating_sub(1) as usize)
            .start;
        pane.editor.set_carets(&[offset]);
        // The line of the frame is scrolled into the picture: a place that
        // is not on the screen is not a place.
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.keep_caret_visible(scale_factor);
        self.status = Some(format!(
            "跳到 {} 的第 {line} 行",
            path.file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_else(|| path.display().to_string())
        ));
    }

    /// Moves the caret one visual line up or down.
    ///
    /// When the caret is on the edge of the screen, the body scrolls first,
    /// so the caret can keep moving.
    pub(crate) fn move_caret_vertically(&mut self, scale_factor: f64, delta: isize) {
        {
            let pane = &mut self.panes[front_tab(&self.groups)];
            if pane.view.move_vertical(&mut pane.editor, delta) {
                return;
            }
        }
        let total_lines = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .line_count();
        let visible_lines = self.visible_lines(scale_factor);
        self.panes[front_tab(&self.groups)]
            .view
            .scroll(delta, total_lines, visible_lines);
        self.rebuild_layout(scale_factor);
        let pane = &mut self.panes[front_tab(&self.groups)];
        pane.view.move_vertical(&mut pane.editor, delta);
    }

    /// Scrolls the body the way the wheel was turned.
    ///
    /// A positive delta means the wheel was turned away from the user, which
    /// shows the text above.
    pub(crate) fn scroll_body_by_wheel(&mut self, delta: f32, visible_lines: usize) {
        if delta != 0.0 {
            let pane = &mut self.panes[front_tab(&self.groups)];
            pane.view.scroll_pixels(
                -delta * pane.view.zoom().line_height(),
                pane.editor.buffer().line_count(),
                visible_lines,
            );
        }
    }

    /// Asks the server what could come next at the caret.
    pub(crate) fn completion_target(&self) -> Option<CompletionOrigin> {
        let tab = front_tab(&self.groups);
        let pane = &self.panes[tab];
        Some(CompletionOrigin {
            tab,
            uri: pane.document_uri.clone()?,
            version: pane.editor.buffer().version(),
            caret: pane.editor.caret().0,
        })
    }

    /// Puts the places the server lit up into the document.
    pub(crate) fn receive_the_highlights(
        &mut self,
        answer: Result<Vec<mobius_lsp::protocol::DocumentHighlight>, mobius_lsp::LspError>,
    ) -> bool {
        let Some((uri, word)) = self.language_state.highlight_request.take() else {
            return false;
        };
        let Ok(highlights) = answer else {
            return false;
        };
        let pane = &mut self.panes[front_tab(&self.groups)];
        if pane.document_uri.as_deref() != Some(uri.as_str()) {
            return false;
        }
        // The answer is about the word the caret was on then. The caret may
        // have moved since, and the answer would be about a word that is not
        // the one the person is looking at.
        if lsp::the_word_at(pane.editor.buffer(), pane.editor.caret().0) != Some(word) {
            return false;
        }
        pane.occurrences = lsp::highlights_for(pane.editor.buffer(), &highlights);
        true
    }

    /// Opens the box that asks for the new name.
    ///
    /// The box starts with the name that is under the caret, so that the
    /// usual case is a change of a few letters.
    ///
    /// When the server can say whether the place of the caret can be renamed,
    /// it is asked first: the word under the caret is not always the thing
    /// that can be renamed, and the server knows that better than the editor
    /// does.
    pub(crate) fn open_rename_box(&mut self) {
        if self.language_state.server.is_none() {
            self.status = Some("没有语言服务器，重命名不了".to_owned());
            return;
        }
        let Some(uri) = self.panes[front_tab(&self.groups)].document_uri.clone() else {
            self.status = Some("这个文件没有语言服务器，重命名不了".to_owned());
            return;
        };
        let supports = self
            .language_state
            .server
            .as_ref()
            .map(|server| server.supports_prepare_rename())
            .unwrap_or(false);
        if supports {
            let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
            let position =
                lsp::position_of(self.panes[front_tab(&self.groups)].editor.buffer(), caret);
            let outcome = self
                .language_state
                .server
                .as_ref()
                .map(|server| server.request_prepare_rename(&uri, position));
            match outcome {
                Some(Ok(())) => {
                    self.language_state.preparing_rename = Some(PrepareRename {
                        uri,
                        version: self.panes[front_tab(&self.groups)].editor.version(),
                    });
                    self.status = Some("正在问服务器这里能不能重命名…".to_owned());
                    return;
                }
                Some(Err(error)) => {
                    tracing::warn!(
                        "could not ask the server whether the place can be renamed: {error}"
                    );
                    // The editor falls back to what it can do by itself, and
                    // the reason the server could not be asked is said.
                    self.open_the_rename_box_at_the_caret(Some(&format!(
                        "问服务器能不能重命名失败：{error}；按本地判断"
                    )));
                    return;
                }
                None => {}
            }
        }
        // The server cannot say what it thinks: the editor uses the name
        // that is under the caret.
        self.open_the_rename_box_at_the_caret(None);
    }

    /// Opens the box with the name that is under the caret.
    ///
    /// `note` is said before the rest, when there is something to say about
    /// why the editor is doing this by itself.
    pub(crate) fn open_the_rename_box_at_the_caret(&mut self, note: Option<&str>) {
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let Some((start, end)) =
            rename::word_at_caret(self.panes[front_tab(&self.groups)].editor.buffer(), caret)
        else {
            self.status = Some("光标处没有可以重命名的名字".to_owned());
            return;
        };
        let name = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .slice(TextOffset(start)..TextOffset(end))
            .to_owned();
        self.panels_state.rename_box = Some(RenameBox::new(name, start));
        self.take_the_keyboard_from_the_terminal();
        let mut status = String::from("输入新名字，回车确认，Esc 取消");
        if let Some(note) = note {
            status = format!("{note}；{status}");
        }
        self.status = Some(status);
    }

    /// Makes the changes of a rename that the user has agreed to.
    ///
    /// The edits of one file are one change of that file: they go in as one
    /// transaction, so one undo takes the whole renaming back.
    ///
    /// A file that is not open in the editor is written to disk through the
    /// workspace service, which refuses to overwrite a file that changed
    /// behind the editor's back.
    pub(crate) fn apply_the_renaming(&mut self, preview: RenamePreview) {
        let outcome = self.apply_workspace_edit(
            &preview.edit,
            &preview.request.uri,
            preview.request.version,
            "重命名",
        );
        let Some(reason) = outcome.reason else {
            if !outcome.changed {
                self.status = Some("没有地方真的被改".to_owned());
                return;
            }
            let mut message = format!("已重命名为 {}", preview.request.new_name);
            message.push_str(&format!("（改了 {} 处", preview.summary.places));
            if outcome.files > 1 {
                message.push_str(&format!("，分布在 {} 个文件里", outcome.files));
            }
            if outcome.written > 0 {
                message.push_str(&format!(
                    "，其中 {} 个不在编辑器里，已写入磁盘",
                    outcome.written
                ));
            }
            message.push('）');
            self.status = Some(message);
            return;
        };
        self.status = Some(reason);
    }

    /// Puts the edits of a change where they belong.
    ///
    /// The edits of one file are one change of that file: they go in as one
    /// transaction, so one undo takes the whole change back.
    ///
    /// A file that is not open in the editor is written to disk through the
    /// workspace service, which refuses to overwrite a file that changed
    /// behind the editor's back.
    ///
    /// `uri` is the file the change was asked about, and `version` is the
    /// version of its text when the question was asked: a change that does
    /// not fit the text that is there now is not put in.
    ///
    /// `what` is how the change is called to the user: a renaming and a code
    /// action are the same work with different words.
    pub(crate) fn apply_workspace_edit(
        &mut self,
        edit: &WorkspaceEdit,
        uri: &str,
        version: u64,
        what: &str,
    ) -> EditOutcome {
        // The change is about the file that was asked about. The tab on
        // screen may be another one by now, and the file may be gone.
        let Some(pane) = self.pane_of_a_file(uri) else {
            return EditOutcome::failed(format!("{what}的那个文件已经不在编辑器里了"));
        };
        if version != self.panes[pane].editor.version() {
            return EditOutcome::failed(format!("文件在{what}期间变了，{what}结果没有用上"));
        }
        if !edit.resource_operations.is_empty() {
            return EditOutcome::failed("服务器要改文件的名字，这个编辑器还做不到".to_owned());
        }
        let files = edit.files();
        if files.is_empty() {
            return EditOutcome::failed("没有要改的地方".to_owned());
        }

        // Every file is worked out before anything is changed: a change that
        // lands in the wrong place is worse than no change at all.
        let mut planned: Vec<(String, FileChanges)> = Vec::new();
        for file in &files {
            let edits = edit.edits_of(file);
            if edits.is_empty() {
                continue;
            }
            let Some(changes) = self.changes_of_a_file(file, &edits) else {
                return EditOutcome::failed(format!(
                    "{what}结果和 {} 对不上，没有改",
                    mobius_lsp::protocol::uri_to_path(file)
                        .map(|path| path.display().to_string())
                        .unwrap_or_else(|| file.clone())
                ));
            };
            planned.push((file.clone(), changes));
        }
        if planned.is_empty() {
            return EditOutcome::failed("没有要改的地方".to_owned());
        }

        // The files that are not open in the editor go to disk first: if one
        // of them cannot be written, nothing is changed in the editor either.
        let mut written = 0usize;
        for (file, changes) in &planned {
            if self.pane_of_a_file(file).is_some() {
                continue;
            }
            if let Err(error) = self.write_a_file(file, changes) {
                return EditOutcome::failed(format!("{what}没有做完：{error}"));
            }
            written += 1;
        }

        // The files that are open in the editor change in their buffers.
        let mut changed_files = 0usize;
        for (file, changes) in &planned {
            let Some(index) = self.pane_of_a_file(file) else {
                continue;
            };
            if let Err(error) = self.panes[index].editor.replace_edits(changes.clone()) {
                return EditOutcome::failed(format!("{what}结果写不进去：{error}"));
            }
            changed_files += 1;
        }
        if changed_files > 0 {
            self.sync_dirty_flags();
            // The server has to hear about the new text: its answers are
            // about the text that is on screen and not about the text as the
            // file was opened.
            for index in 0..self.panes.len() {
                self.tell_server_about_the_change_of(index);
            }
        }
        EditOutcome {
            changed: changed_files + written > 0,
            files: changed_files + written,
            written,
            reason: None,
        }
    }

    /// The tab whose file is the one with the given URI.
    pub(crate) fn pane_of_a_file(&self, uri: &str) -> Option<usize> {
        // The paths are compared and not the texts of the URIs: a server
        // says a file in its own spelling, and a file that is open is not
        // recognized as open when it is spelled another way. A file that is
        // not recognized is written to the disk behind the back of the
        // person who is editing it.
        let path = mobius_lsp::protocol::uri_to_path(uri)?;
        self.panes.iter().position(|pane| {
            pane.document
                .as_ref()
                .is_some_and(|document| lsp::same_file(document.path(), &path))
        })
    }

    /// The changes of one file, as ranges of its text.
    ///
    /// The file is the one that is open in the editor, or the one on disk
    /// when it is not open. A place that is not in the file means the answer
    /// is about a different text, and the file is not changed at all.
    pub(crate) fn changes_of_a_file(
        &self,
        uri: &str,
        edits: &[TextEdit],
    ) -> Option<Vec<(std::ops::Range<TextOffset>, String)>> {
        if let Some(index) = self.pane_of_a_file(uri) {
            return lsp::rename_changes(self.panes[index].editor.buffer(), edits);
        }
        let path = mobius_lsp::protocol::uri_to_path(uri)?;
        let document = self.workspace.open(&path).ok()?;
        lsp::rename_changes(&mobius_text::Buffer::new(document.saved_text()), edits)
    }

    /// Where the caret is: the line and the column, counting from one.
    pub(crate) fn caret_position(&self) -> (usize, usize) {
        let pane = &self.panes[front_tab(&self.groups)];
        let buffer = pane.editor.buffer();
        let caret = pane.editor.caret().0;
        let line = buffer.line_of_offset(caret);
        let start = buffer.line_range(line).start.0;
        let column = buffer
            .slice(TextOffset(start)..TextOffset(caret))
            .chars()
            .count();
        (line + 1, column + 1)
    }

    /// Asks the agent to explain the code that is selected.
    ///
    /// A person who asks "what is this" means the selection, and when there
    /// is no selection the line under the caret.
    pub(crate) fn ask_about_the_selection(&mut self) {
        let front = front_tab(&self.groups);
        let Some(pane) = self.panes.get(front) else {
            self.refuse("没有文件可以问");
            return;
        };
        let buffer = pane.editor.buffer();
        let range = pane.editor.selection().range(buffer);
        let text = if range.is_empty() {
            let line = buffer.line_of_offset(pane.editor.caret().0);
            let from = buffer.line_range(line).start;
            let to = buffer.line_range(line).end;
            buffer.slice(from..to)
        } else {
            buffer.slice(range)
        };
        if text.trim().is_empty() {
            self.refuse("先选中一段代码，或者把光标放在一行上");
            return;
        }
        let document = pane.document.as_ref();
        let path = document
            .map(|document| document.display_path())
            .unwrap_or_else(|| "未保存的文件".to_owned());
        let language = document
            .and_then(|document| self.the_language_id_of(document.path()))
            .map(|language| self.the_label_of_the_language(&language))
            .unwrap_or_else(|| language_label(None));
        let question = ai_ask::about_the_selection(&path, &text, &language);
        self.ask_the_agent_about(question);
    }

    /// The address of the file of a tab.
    ///
    /// The address comes from the path of the file and not from the language
    /// server: a file that has no server still has an address, and a
    /// breakpoint can be put on it.
    pub(crate) fn uri_of_a_pane(&self, pane: usize) -> Option<String> {
        let path = self.panes[pane]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())?;
        Some(mobius_lsp::protocol::file_uri(&path))
    }

    /// The line the caret is on.
    pub(crate) fn the_line_of_the_caret(&self) -> Option<u32> {
        let caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let line = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .line_of_offset(caret)
            + 1;
        Some(line as u32)
    }

    /// Moves the breakpoints of one file to the lines the text is on now.
    ///
    /// Returns whether a breakpoint moved.
    pub(crate) fn follow_the_breakpoints_of(&mut self, pane: usize) -> bool {
        let Some(uri) = self.uri_of_a_pane(pane) else {
            return false;
        };
        let moved = {
            let Self {
                panes, debug_state, ..
            } = self;
            let buffer = panes[pane].editor.buffer();
            debug_state.breakpoints.follow(&uri, buffer)
        };
        if !moved {
            return false;
        }
        // The adapter has to hear about the new lines.
        self.tell_the_adapter_about_the_breakpoints(&uri);
        true
    }

    /// The lines of the file that is open, the first line first.
    ///
    /// The lines are read only when the `:` in the box asks for them: reading
    /// the whole document for every key stroke would be a waste.
    pub(crate) fn the_lines_of_the_open_file(&self) -> Vec<String> {
        let Some(pane) = self.panes.get(front_tab(&self.groups)) else {
            return Vec::new();
        };
        pane.editor
            .buffer()
            .text()
            .lines()
            .map(|line| line.trim_end_matches('\r').to_owned())
            .collect()
    }

    /// Puts the caret on that line, and on that column of it when one is
    /// named.
    pub(crate) fn go_to_the_line(&mut self, line: u32, column: Option<u32>) {
        let Some(pane) = self.panes.get_mut(front_tab(&self.groups)) else {
            return;
        };
        let line = line.saturating_sub(1) as usize;
        let start = pane.editor.buffer().line_range(line).start;
        let offset = match column {
            Some(column) => {
                let end = pane.editor.buffer().line_range(line).end;
                let text = pane.editor.buffer().slice(start..end);
                let column = column.saturating_sub(1) as usize;
                // The column is counted in characters, and the text of the
                // line may hold more of them than the line has bytes.
                let taken: String = text.chars().take(column).collect();
                mobius_text::TextOffset(start.0 + taken.len())
            }
            None => start,
        };
        pane.editor.set_carets(&[offset]);
        self.keep_caret_visible(1.0);
        self.status = Some(format!("跳到了第 {} 行", line + 1));
    }

    /// Opens the file a symbol is in, and puts the caret on its line.
    pub(crate) fn open_symbol_entry(&mut self, entry: &SymbolEntry, place: &str) {
        if !self.open_file(&entry.path) {
            return;
        }
        let pane = &mut self.panes[front_tab(&self.groups)];
        let line = entry.line.saturating_sub(1);
        let offset = pane.editor.buffer().line_range(line).start;
        pane.editor.set_carets(&[offset]);
        // The line of the symbol is scrolled into the picture: a place that
        // is not on the screen is not opened.
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.keep_caret_visible(scale_factor);
        self.status = Some(format!(
            "打开了 {place} 的第 {} 行（{} {}）",
            entry.line,
            entry.kind.name(),
            entry.name
        ));
    }

    /// Changes one file of a bulk edit.
    ///
    /// A file that is open is changed in its buffer, and the step is taken
    /// out of the undo stack of that buffer: the change belongs to the
    /// workspace now, and it may only be taken back once. A file that is not
    /// open is written to the disk.
    ///
    /// Returns the account of the file, or `None` when the file was left
    /// alone.
    pub(crate) fn apply_one_bulk_edit(
        &mut self,
        path: &Path,
        original: &str,
        changes: Vec<(Range<TextOffset>, String)>,
    ) -> Result<Option<workspace_undo::DocumentUndo>, String> {
        let mut edits: Vec<(Range<usize>, String)> = changes
            .into_iter()
            .map(|(range, replacement)| (range.start.0..range.end.0, replacement))
            .collect();
        // The buffer wants the edits in order, and it wants them not to
        // touch each other.
        edits.sort_by_key(|(range, _)| (range.start, range.end));
        if let Some(index) = self.open_pane_for_search_path(path) {
            let pane = &self.panes[index];
            let disk_matches = pane.document.as_ref().is_some_and(|opened| {
                self.workspace
                    .open(path)
                    .is_ok_and(|current| current.fingerprint() == opened.fingerprint())
            });
            if pane.editor.text() != original || !disk_matches {
                return Err("缓冲区或磁盘已改变".to_owned());
            }
            let version = pane.editor.buffer().version();
            let text_edits: Vec<mobius_text::TextEdit> = edits
                .iter()
                .map(|(range, replacement)| {
                    mobius_text::TextEdit::new(
                        TextOffset(range.start)..TextOffset(range.end),
                        replacement.clone(),
                    )
                })
                .collect();
            let plan = workspace_undo::FileEditPlan::new(path, text_edits);
            let transaction = plan.transaction(version);
            self.panes[index]
                .editor
                .apply_transaction(transaction.clone())
                .map_err(|error| error.to_string())?;
            // The step is taken out of the undo stack of the document: it
            // belongs to the workspace now, and it may only be taken back
            // once.
            let Some(entry) = self.panes[index].editor.take_undo_entry() else {
                return Err("这次改动没有留下可以退回的记录".to_owned());
            };
            let after = self.panes[index].editor.text();
            return Ok(Some(workspace_undo::DocumentUndo::with_content(
                path,
                entry.inverse,
                transaction,
                entry.carets_from,
                entry.carets_to,
                workspace_undo::FileContent::new(original, after),
            )));
        }
        // The file is not open: the change is worked out on a buffer of its
        // own, and the result is written to the disk.
        let mut document = self
            .workspace
            .open(path)
            .map_err(|error| error.to_string())?;
        if document.saved_text() != original {
            return Err("磁盘内容已改变".to_owned());
        }
        let mut buffer = mobius_text::Buffer::new(original);
        let text_edits: Vec<mobius_text::TextEdit> = edits
            .iter()
            .map(|(range, replacement)| {
                mobius_text::TextEdit::new(
                    TextOffset(range.start)..TextOffset(range.end),
                    replacement.clone(),
                )
            })
            .collect();
        let forward =
            workspace_undo::FileEditPlan::new(path, text_edits).transaction(buffer.version());
        let applied = buffer
            .apply(forward.clone())
            .map_err(|error| error.to_string())?;
        let after = buffer.text();
        self.workspace
            .save(&mut document, &after)
            .map_err(|error| error.to_string())?;
        Ok(Some(workspace_undo::DocumentUndo::with_content(
            path,
            applied.inverse,
            forward,
            Vec::new(),
            Vec::new(),
            workspace_undo::FileContent::new(original, after),
        )))
    }

    /// The state of the open documents right now.
    ///
    /// The undo stack of the workspace uses it to know whether a change that
    /// touched several files is still the newest one: the depth of the undo
    /// stack of a document is the same as it was then, and nobody has touched
    /// that document since.
    pub(crate) fn the_mark_of_the_open_documents(&self) -> workspace_undo::UndoMark {
        let depths = self
            .panes
            .iter()
            .filter_map(|pane| {
                let path = pane.document.as_ref()?.path().to_path_buf();
                Some((path, pane.editor.undo_depth()))
            })
            .collect();
        workspace_undo::UndoMark::new(depths)
    }

    /// Whether the newest change is the one that touched several files.
    ///
    /// It is not, when the person changed a document after that change: the
    /// change in the document is newer, and it is the one that goes back.
    pub(crate) fn the_workspace_change_is_the_newest(&self) -> bool {
        let Some(group) = self.workspace_undo.peek() else {
            return false;
        };
        let Some(mark) = group.mark() else {
            return true;
        };
        for pane in &self.panes {
            let Some(path) = pane.document.as_ref().map(|document| document.path()) else {
                continue;
            };
            // A document that was not open then is a new one: nobody has
            // changed it, unless its own undo stack says otherwise.
            let expected = mark.depth_of(path).unwrap_or(0);
            if pane.editor.undo_depth() != expected {
                return false;
            }
        }
        true
    }

    /// Adds one step of the indentation to the lines in front.
    ///
    /// The Tab key does this: with nothing selected it puts one step at the
    /// caret, and with lines selected it adds one step to every line the
    /// selection touches.
    pub(crate) fn indent_the_lines(&mut self) {
        let indent = self.the_indentation_of_the_front_pane();
        let tab = front_tab(&self.groups);
        let editor = &mut self.panes[tab].editor;
        let nothing_is_selected = editor
            .selections()
            .iter()
            .all(|selection| selection.is_empty(editor.buffer()));
        let result = if nothing_is_selected {
            editor.insert_indent(&indent)
        } else {
            editor.indent_lines(&indent)
        };
        if let Err(error) = result {
            self.status = Some(format!("缩进没有成功：{error}"));
        }
    }

    /// Takes one step of the indentation away from the lines in front.
    ///
    /// This is what the Shift+Tab key does.
    pub(crate) fn outdent_the_lines(&mut self) {
        let indent = self.the_indentation_of_the_front_pane();
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.outdent_lines(&indent) {
            self.status = Some(format!("缩进没有成功：{error}"));
        }
    }

    /// 在光标所在的那一行下面插一行。
    ///
    /// Ctrl+Enter 走这条路：手想在一个块的中间加一行的时候，按的就是这个
    /// 键。这一行在光标处被切开，新行照抄原来的缩进，光标站在新行的末尾。
    pub(crate) fn insert_a_line_below(&mut self) {
        let tab = front_tab(&self.groups);
        let result = self.panes[tab].editor.insert_line_below();
        self.after_the_edit_was_made(result, "这一行插不进去");
    }

    /// 在光标所在的那一行上面插一行。
    ///
    /// Ctrl+Shift+Enter 走这条路：原来那一行整个往下挪，新行照抄它的缩进，
    /// 光标站在新行的末尾。
    pub(crate) fn insert_a_line_above(&mut self) {
        let tab = front_tab(&self.groups);
        let result = self.panes[tab].editor.insert_line_above();
        self.after_the_edit_was_made(result, "这一行插不进去");
    }

    /// 在每一行的末尾放一个光标。
    ///
    /// VS Code 给这个键：Ctrl+Shift+L。这样打一个字，每一行的末尾都跟着
    /// 变——排序行的那条命令就把键让给了它。
    pub(crate) fn add_a_cursor_at_the_end_of_every_line(&mut self) {
        let tab = front_tab(&self.groups);
        let result = self.panes[tab].editor.add_cursors_at_the_line_ends();
        if let Err(error) = result {
            self.status = Some(format!("光标放不到行尾：{error}"));
            return;
        }
        self.status = Some("每一行的末尾都有一个光标了".to_owned());
    }

    /// 选中整个文档。
    pub(crate) fn select_the_whole_document(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let end = TextOffset(pane.editor.buffer().len().0);
        pane.editor.select_range(TextOffset(0), end);
    }

    /// 选中光标所在的那一整行。
    ///
    /// Ctrl+L 走这条路。行是**连着它的换行**一起被选中的：选区到下一行的第
    /// 一列为止，这样把它打掉以后，文档的行数不变——这是 VS Code 的
    /// `expandLineSelection` 的做法（`editor-core/src/select.rs` 的
    /// `the_lines_of_the_selection`）。
    pub(crate) fn select_the_whole_line(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let ranges: Vec<(TextOffset, TextOffset)> = pane
            .editor
            .selections()
            .iter()
            .map(|selection| {
                let buffer = pane.editor.buffer();
                let range = selection.range(buffer);
                let lines = mobius_editor_core::select::the_lines_of_the_selection(buffer, range);
                (lines.start, lines.end)
            })
            .collect();
        pane.editor.select_ranges(&ranges);
    }

    /// Opens the box that asks for the line to go to.
    ///
    /// Ctrl+G 走这条路。盒子就是快速打开的那个：开头的 `:` 让它问的是行号
    /// 而不是文件名，这正是 VS Code 的 Ctrl+G 做的事。
    pub(crate) fn open_the_box_of_the_line(&mut self) {
        let lines = self.the_lines_of_the_open_file();
        if lines.is_empty() {
            self.status = Some("没有打开的文件，不知道往哪儿跳".to_owned());
            return;
        }
        self.take_the_keyboard_from_the_terminal();
        let roots = self.the_roots_to_search();
        let worktree = self
            .explorer_state
            .tree
            .as_ref()
            .map(FileForest::worktree)
            .unwrap_or_default();
        let mut panel = QuickOpen::with_worktree_and_recent(
            roots,
            &worktree,
            self.session_state.recent.the_files(),
            None,
        );
        // The lines first, then the `:`: the box has to know the lines before
        // it is asked for the number, or the list has nothing to show.
        panel.set_the_lines(lines);
        panel.set_the_text(":");
        self.search_state.quick_open = Some(panel);
        self.status = Some("写下行的号，回车就跳过去".to_owned());
    }

    /// 用机器上的程序打开这个文件。
    ///
    /// VS Code 的菜单里有这一条：文件不一定是给编辑器看的，看图片和改图片的
    /// 程序各有各的用处。编辑器把文件交给机器，由机器决定用哪个程序打开它。
    pub(crate) fn open_the_file_with_another_program(&mut self) {
        let Some(path) = self.panes[front_tab(&self.groups)]
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf())
        else {
            self.status = Some("这个标签页里没有文件".to_owned());
            return;
        };
        match open_with_the_default_program(&path) {
            Ok(()) => self.status = Some(format!("交给机器打开了：{}", path.display())),
            Err(error) => self.status = Some(format!("打不开：{error}")),
        }
    }

    /// 指针下面是什么地方。
    ///
    /// 悬浮提示要问的就是这个地方：指针指着哪儿，就问哪儿。服务器只管着
    /// 在前面的那个文档，所以别的栏里的文字不算。
    pub(crate) fn the_place_under_the_pointer(
        &self,
        cursor: Point,
        size: Size,
    ) -> Option<(usize, Point)> {
        let layout = self.window_layout(size);
        let column = layout.column_at(cursor)?;
        if column != self.groups.active() {
            return None;
        }
        let place = layout.columns.get(column)?;
        if !place.body.contains(cursor) {
            return None;
        }
        let body = place.body;
        let local = Point {
            x: cursor.x - body.origin.x,
            y: cursor.y - body.origin.y,
        };
        let tab = self.groups.front_of(column)?;
        let pane = self.panes.get(tab)?;
        let offset = pane.view.offset_at(local.x, local.y)?;
        Some((offset, local))
    }

    /// 开始拉一个列选的框。
    ///
    /// Shift 加 Alt 按住鼠标拖，就是 VS Code 的列选：框里的每一行都取同样的
    /// 几列。框有两个角，一个角不动，另一个角跟着指针走。
    pub(crate) fn start_a_column_drag(&mut self, column: usize, body: Rect, cursor: Point) {
        let Some(tab) = self.groups.front_of(column) else {
            return;
        };
        let local = Point {
            x: cursor.x - body.origin.x,
            y: cursor.y - body.origin.y,
        };
        let Some(offset) = self.panes[tab].view.offset_at(local.x, local.y) else {
            return;
        };
        let pane = &mut self.panes[tab];
        let corner = multicursor::Corner::of(pane.editor.buffer(), offset);
        let box_ = multicursor::ColumnSelection::new(corner);
        let ranges = multicursor::ranges(pane.editor.buffer(), &box_);
        pane.editor.set_selection_ranges(&ranges);
        pane.column = Some(box_);
        pane.column_drag = true;
        self.status = Some(format!("列选择：{} 行", ranges.len()));
    }

    /// 把列选的框跟着指针拉。
    ///
    /// 动的是那个跟着指针走的角：每一行都取同样的几列，框就这么大了。拉完
    /// 之后框还在，人还可以用键盘接着改它。
    pub(crate) fn drag_a_column_box(&mut self, size: Size) -> bool {
        let Some(cursor) = self.cursor else {
            return false;
        };
        let layout = self.window_layout(size);
        let Some(column) = layout.column_at(cursor) else {
            return false;
        };
        let Some(place) = layout.columns.get(column) else {
            return false;
        };
        if !place.body.contains(cursor) {
            return false;
        }
        let body = place.body;
        let local = Point {
            x: cursor.x - body.origin.x,
            y: cursor.y - body.origin.y,
        };
        let Some(tab) = self.groups.front_of(column) else {
            return false;
        };
        if !self.panes[tab].column_drag {
            return false;
        }
        let Some(offset) = self.panes[tab].view.offset_at(local.x, local.y) else {
            return false;
        };
        let pane = &mut self.panes[tab];
        let Some(mut box_) = pane.column else {
            return false;
        };
        box_.current = multicursor::Corner::of(pane.editor.buffer(), offset);
        let ranges = multicursor::ranges(pane.editor.buffer(), &box_);
        pane.editor.set_selection_ranges(&ranges);
        pane.column = Some(box_);
        self.status = Some(format!("列选择：{} 行", ranges.len()));
        true
    }

    /// 文本改了之后要做的事。
    ///
    /// 服务器得听见新的文字——它的回答是关于屏幕上的文字的——标签页也得知道
    /// 自己脏了。没有成功的时候，人得知道为什么。
    fn after_the_edit_was_made(&mut self, result: Result<(), mobius_text::ApplyError>, what: &str) {
        match result {
            Ok(()) => {
                self.tell_server_about_the_change();
                self.sync_dirty_flags();
            }
            Err(error) => self.status = Some(format!("{what}：{error}")),
        }
    }

    /// Turns the comments of the lines in front on or off.
    pub(crate) fn toggle_the_comment(&mut self) {
        let Some(token) = self.the_comment_token_of_the_front_file() else {
            return;
        };
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.toggle_line_comment(&token) {
            self.status = Some(format!("注释没有成功：{error}"));
        }
    }

    /// Moves the lines in front one line up or down.
    pub(crate) fn move_the_lines(&mut self, up: bool) {
        let tab = front_tab(&self.groups);
        let editor = &mut self.panes[tab].editor;
        let result = if up {
            editor.move_lines_up()
        } else {
            editor.move_lines_down()
        };
        if let Err(error) = result {
            self.status = Some(format!("行没有动：{error}"));
        }
    }

    /// Copies the lines in front one line up or down.
    pub(crate) fn copy_the_lines(&mut self, up: bool) {
        let tab = front_tab(&self.groups);
        let editor = &mut self.panes[tab].editor;
        let result = if up {
            editor.copy_lines_up()
        } else {
            editor.copy_lines_down()
        };
        if let Err(error) = result {
            self.status = Some(format!("行没有复制：{error}"));
        }
    }

    /// Joins the lines in front into one line.
    pub(crate) fn join_the_lines(&mut self) {
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.join_lines() {
            self.status = Some(format!("行没有合并：{error}"));
        }
    }

    /// Sorts the lines in front.
    pub(crate) fn sort_the_lines(&mut self) {
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.sort_lines() {
            self.status = Some(format!("行没有排序：{error}"));
        }
    }

    /// Deletes the lines in front.
    pub(crate) fn delete_the_lines(&mut self) {
        let tab = front_tab(&self.groups);
        if let Err(error) = self.panes[tab].editor.delete_lines() {
            self.status = Some(format!("行没有删掉：{error}"));
        }
    }

    /// Adds a caret above or below the one in front.
    pub(crate) fn add_a_cursor_vertically(&mut self, direction: isize) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        pane.view.add_cursor_vertically(&mut pane.editor, direction);
    }

    /// Grows the selection outwards: from the word to the line, from the line
    /// to the brackets around it, and from there to the whole document.
    ///
    /// The rule is the one VS Code uses, so that the hand that learned it in
    /// another editor finds it here too.
    pub(crate) fn grow_the_selection(&mut self) {
        let tab = front_tab(&self.groups);
        // The language server knows the blocks of the language better than
        // any rule of the editor: its chain is grown first, and the tree is
        // the answer when the server does not have one.
        if let Some(bigger) = self.the_bigger_part_from_the_server(tab) {
            self.panes[tab]
                .editor
                .select_range(TextOffset(bigger.0), TextOffset(bigger.1));
            return;
        }
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let selection = pane.editor.selection().range(buffer);
        let Some(bigger) = mobius_editor_core::select::grow(buffer, selection) else {
            self.status = Some("选区已经是最外面的了".to_owned());
            return;
        };
        pane.editor.select_range(bigger.start, bigger.end);
    }

    /// Makes the selection smaller, to the range inside it.
    pub(crate) fn shrink_the_selection(&mut self) {
        let tab = front_tab(&self.groups);
        if let Some(smaller) = self.the_smaller_part_from_the_server(tab) {
            self.panes[tab]
                .editor
                .select_range(TextOffset(smaller.0), TextOffset(smaller.1));
            return;
        }
        let pane = &mut self.panes[tab];
        let buffer = pane.editor.buffer();
        let selection = pane.editor.selection().range(buffer);
        let Some(smaller) = mobius_editor_core::select::shrink(buffer, selection) else {
            self.status = Some("选区已经是最里面的了".to_owned());
            return;
        };
        pane.editor.select_range(smaller.start, smaller.end);
    }

    /// The next part outwards that the language server knows about.
    ///
    /// `None` when the server has no chain for this text, or when the
    /// selection is already the largest part.
    fn the_bigger_part_from_the_server(&mut self, tab: usize) -> Option<(usize, usize)> {
        let chain = self.the_chain_of_the_caret()?;
        let buffer = self.panes[tab].editor.buffer();
        let selection = self.panes[tab].editor.selection().range(buffer);
        let (start, end) = (selection.start.0, selection.end.0);
        let mut answer = None;
        for step in &chain {
            let (Some(step_start), Some(step_end)) = (
                lsp::offset_of(buffer, step.start),
                lsp::offset_of(buffer, step.end),
            ) else {
                continue;
            };
            if step_start <= start && step_end >= end && (step_start != start || step_end != end) {
                // The chain goes from the smallest part to the largest: the
                // first one that holds the selection is the next one out.
                answer = Some((step_start, step_end));
                break;
            }
        }
        answer
    }

    /// The next part inwards that the language server knows about.
    fn the_smaller_part_from_the_server(&mut self, tab: usize) -> Option<(usize, usize)> {
        let chain = self.the_chain_of_the_caret()?;
        let buffer = self.panes[tab].editor.buffer();
        let selection = self.panes[tab].editor.selection().range(buffer);
        let (start, end) = (selection.start.0, selection.end.0);
        let mut answer = None;
        // The chain goes from the smallest part to the largest: the last one
        // that is inside the selection and smaller than it is the next one in.
        for step in &chain {
            let (Some(step_start), Some(step_end)) = (
                lsp::offset_of(buffer, step.start),
                lsp::offset_of(buffer, step.end),
            ) else {
                continue;
            };
            if step_start >= start && step_end <= end && (step_start != start || step_end != end) {
                answer = Some((step_start, step_end));
            }
        }
        answer
    }

    /// Takes back the last change.
    ///
    /// The change may be one the person made in this document, or one that
    /// touched several files at once. The newer one is the one that goes
    /// back.
    pub(crate) fn undo_the_last_change(&mut self) -> Result<(), mobius_text::ApplyError> {
        if self.the_workspace_change_is_the_newest() && self.undo_the_workspace_change() {
            return Ok(());
        }
        self.panes[front_tab(&self.groups)].editor.undo()
    }

    /// Makes the last change again.
    pub(crate) fn redo_the_last_change(&mut self) -> Result<(), mobius_text::ApplyError> {
        if self.workspace_undo.can_redo() && self.redo_the_workspace_change() {
            return Ok(());
        }
        self.panes[front_tab(&self.groups)].editor.redo()
    }

    /// Puts the caret back where it was before the last move.
    ///
    /// The text is not touched: this is the undo of the caret alone. It is
    /// empty after the text changed, because a place in the old text is no
    /// place in the new one.
    pub(crate) fn undo_the_cursor(&mut self) {
        let editor = &mut self.panes[front_tab(&self.groups)].editor;
        if editor.cursor_undo() {
            self.status = Some("回到了上次的光标位置".to_owned());
        } else {
            self.status = Some("没有可以回去的光标位置了".to_owned());
        }
    }

    /// Puts the selection into the clipboard of the system.
    ///
    /// The clipboard of the system is the one of Windows: the text can be
    /// pasted into another program too.
    pub(crate) fn copy_the_selection(&mut self) {
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(text) = pane.editor.selected_text() else {
            self.status = Some("没有选中任何内容".to_owned());
            return;
        };
        match clipboard::set_text(&text) {
            Ok(()) => self.status = Some(format!("复制了 {} 个字", text.chars().count())),
            Err(reason) => self.status = Some(format!("复制不了：{reason}")),
        }
    }

    /// Puts the selection into the clipboard and takes it out of the text.
    ///
    /// The text goes away in **one** step: one `Ctrl+Z` brings it back.
    pub(crate) fn cut_the_selection(&mut self) {
        if self.refuse_the_change_to_a_read_only_file() {
            return;
        }
        let pane = &self.panes[front_tab(&self.groups)];
        let Some(text) = pane.editor.selected_text() else {
            self.status = Some("没有选中任何内容".to_owned());
            return;
        };
        if let Err(reason) = clipboard::set_text(&text) {
            // The text stays where it is: the clipboard did not take it, so
            // taking it away would lose it.
            self.status = Some(format!("剪切不了：{reason}"));
            return;
        }
        let previous_caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let previous_version = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .version();
        let pane = &mut self.panes[front_tab(&self.groups)];
        if let Err(error) = pane.editor.delete_selections() {
            self.status = Some(format!("剪切不了：{error}"));
            return;
        }
        self.after_the_text_changed(previous_caret, previous_version);
        self.status = Some(format!("剪切了 {} 个字", text.chars().count()));
    }

    /// 把剪贴板里的东西贴到指针指着的地方。
    ///
    /// 中键走这条路：VS Code 在有中键的机器上把剪贴板里的东西贴到指针指着的
    /// 地方，而不是贴到光标那里。光标先走到指针那儿，文字才贴在那里。
    pub(crate) fn paste_at_the_pointer(&mut self, cursor: Point, size: Size) {
        let layout = self.window_layout(size);
        let Some(column) = layout.column_at(cursor) else {
            return;
        };
        let Some(place) = layout.columns.get(column) else {
            return;
        };
        if !place.body.contains(cursor) {
            return;
        }
        let body = place.body;
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        pane.view.press(
            &mut pane.editor,
            cursor.x - body.origin.x,
            cursor.y - body.origin.y,
            false,
        );
        // The press starts a drag: there is no drag here, the text is pasted
        // and that is all.
        pane.view.release();
        self.paste_the_clipboard();
    }

    /// Puts the text of the clipboard of the system where the selections are.
    pub(crate) fn paste_the_clipboard(&mut self) {
        let text = match clipboard::text() {
            Ok(Some(text)) => text,
            Ok(None) => {
                self.status = Some("剪贴板里没有文字".to_owned());
                return;
            }
            Err(reason) => {
                self.status = Some(format!("读不到剪贴板：{reason}"));
                return;
            }
        };
        if self.refuse_the_change_to_a_read_only_file() {
            return;
        }
        // Windows writes the line breaks of the clipboard the way Windows
        // writes them; the text of the document uses one line break.
        let text = text.replace("\r\n", "\n");
        let previous_caret = self.panes[front_tab(&self.groups)].editor.caret().0;
        let previous_version = self.panes[front_tab(&self.groups)]
            .editor
            .buffer()
            .version();
        let pane = &mut self.panes[front_tab(&self.groups)];
        if let Err(error) = pane.editor.paste_text(&text) {
            self.status = Some(format!("粘贴不了：{error}"));
            return;
        }
        self.after_the_text_changed(previous_caret, previous_version);
        self.status = Some(format!("粘贴了 {} 个字", text.chars().count()));
    }

    /// The things that have to happen after the text of the document in front
    /// has changed.
    ///
    /// The server hears about the new text, the tab says that it has changes
    /// that are not on disk, and the caret is brought back on screen.
    pub(crate) fn after_the_text_changed(&mut self, previous_caret: usize, previous_version: u64) {
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.rebuild_layout(scale_factor);
        self.keep_changed_editor_input_visible(scale_factor, previous_caret, previous_version);
        self.tell_server_about_the_change();
        self.sync_dirty_flags();
    }

    /// Opens the file of a place the search found, and puts the caret there.
    ///
    /// The caret is on the line that was found: the place is the point of
    /// the whole search. The root is the folder the place is in, when there is
    /// one: the path that starts at the drive of the machine says less.
    pub(crate) fn open_search_hit(&mut self, hit: &SearchHit, root: Option<&Path>) {
        if !self.open_file(&hit.path) {
            return;
        }
        let pane = &mut self.panes[front_tab(&self.groups)];
        let line = hit.line.saturating_sub(1);
        let offset = pane.editor.buffer().line_range(line).start;
        pane.editor.set_carets(&[offset]);
        // The line that was found is scrolled into the picture: a place that
        // is not on the screen is not opened.
        let scale_factor = self
            .window
            .as_ref()
            .map(|window| window.scale_factor())
            .unwrap_or(1.0);
        self.keep_caret_visible(scale_factor);
        // The place is said in words that are inside the project: the path
        // that starts at the drive of the machine says less.
        let place = match root {
            Some(root) => hit
                .path
                .strip_prefix(root)
                .unwrap_or(&hit.path)
                .display()
                .to_string(),
            None => hit.path.display().to_string(),
        };
        self.status = Some(format!("打开了 {place} 的第 {} 行", hit.line));
    }

    /// Changes the text of a file that the host of the extensions asked for.
    ///
    /// A file that is **open** is changed in the editor: the change is **one
    /// transaction** (one undo takes the whole of it back), the tab says that
    /// it has changes that are not on the disk, and the language server of
    /// **that** file hears about the new text.
    ///
    /// A file that is **not** open is changed on the disk, through the
    /// workspace: a file that somebody else changed on the disk is not
    /// overwritten. That change cannot be undone in the editor — the same
    /// trade-off the renaming of a file that is not open makes — and the
    /// status bar says so.
    pub(crate) fn edit_a_file_for_the_host(
        &mut self,
        path: &Path,
        edits: &[extension_host::TextEdit],
    ) -> Result<(), String> {
        let uri = mobius_lsp::protocol::file_uri(path);
        match self.pane_of_a_file(&uri) {
            Some(index) => {
                let changes = extension_host::edits_of(self.panes[index].editor.buffer(), edits)?;
                self.panes[index]
                    .editor
                    .replace_edits(changes)
                    .map_err(|error| format!("写不进去：{error}"))?;
                // The tab now says that it has changes that are not on disk,
                // and the server of **that** file has to hear about the new
                // text: its answers are about the text that is on screen.
                self.sync_dirty_flags();
                self.tell_server_about_the_change_of(index);
                self.status = Some(format!("扩展改了 {} 的 {} 处", path.display(), edits.len()));
                Ok(())
            }
            None => {
                let mut document = self
                    .workspace
                    .open(path)
                    .map_err(|error| format!("{} 读不出来：{error}", path.display()))?;
                let mut buffer = mobius_text::Buffer::new(document.saved_text());
                let changes = extension_host::edits_of(&buffer, edits)?;
                let text_edits: Vec<mobius_text::TextEdit> = changes
                    .iter()
                    .map(|(range, text)| mobius_text::TextEdit::new(range.clone(), text.clone()))
                    .collect();
                let transaction = mobius_text::Transaction::new(buffer.version(), text_edits);
                buffer
                    .apply(transaction)
                    .map_err(|error| format!("{} 改不了：{error}", path.display()))?;
                self.workspace
                    .save(&mut document, &buffer.text())
                    .map_err(|error| format!("{} 写不进去：{error}", path.display()))?;
                self.status = Some(format!(
                    "扩展改了磁盘上的 {}（{} 处，撤销不回来）",
                    path.display(),
                    edits.len()
                ));
                Ok(())
            }
        }
    }
}
