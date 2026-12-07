// The window events of the application.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl ApplicationHandler for NativeApplication {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none()
            && let Err(error) = self.create_window(event_loop)
        {
            tracing::error!("CodeWeaver could not start: {error:#}");
            event_loop.exit();
        }
    }

    /// Called when the event loop is about to wait.
    ///
    /// The language server answers on its own thread, so the window has to
    /// wake up from time to time to hear what it said. Without this, the
    /// diagnostics of a file that was opened would only show up when the
    /// user typed something.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        // A window that was asked for is made now: the event loop is the
        // only place where a window can be made.
        if self.new_window_is_wanted {
            self.new_window_is_wanted = false;
            if let Err(error) = self.create_window(event_loop) {
                tracing::error!("CodeWeaver could not open a second window: {error:#}");
                self.status = Some("第二个窗口没有打开".to_owned());
            }
        }
        // A window that may go goes now: the event loop is the only place
        // where a window can be closed. The window asked about the files that
        // had changes in them, and the person has answered.
        if self.tabs_state.close_the_window_is_wanted {
            self.tabs_state.close_the_window_is_wanted = false;
            self.tabs_state.closing_the_window = false;
            self.save_session();
            if let Some(index) = self.front_window {
                self.close_the_window(index, event_loop);
            }
        }
        // A window that has just been made is drawn again and again for a
        // moment. The system throws away the frames of a window that is
        // covered by other windows, and it throws away the first frames of a
        // window that has just been shown: a window that shows nothing until
        // the mouse moves over it is a window that looks broken.
        if self.session_state.window_made_at
            .is_some_and(|made| made.elapsed() < Duration::from_millis(1000))
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The agent answers on its own thread, so the window has to wake up
        // from time to time to hear what it said. Without this, the panel
        // stays as it was until the user happened to move the mouse.
        if self.pump_agent_start()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The same goes for an extension that is being installed: the market
        // may be behind a network.
        if self.pump_extension_install()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // And for the markets that are being read: an index may be behind a
        // network too.
        if self.pump_extension_market()
        {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_agent()
        {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_lsp()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The highlighter works on a thread of its own too: the colours of
        // the text and the bracket that goes with the one next to the caret
        // are its answer. The window has to wake up to hear it: without
        // this, the answer waits in its channel until something else asks
        // for a picture, and the text stays plain until then.
        if self.pump_syntax()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // And the debugger talks on a thread of its own: the place the
        // program stopped in, and the variables of that place, are its
        // answer. Without this, the program stops again and the window
        // keeps showing the place it stopped in before.
        if self.pump_debug()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The events are written to the file once in a while, so that a
        // person who is busy typing does not make the editor write to the
        // disk over and over.
        self.write_the_telemetry();
        // The machine is asked how it is now and then: the driver is asked
        // over the system, and that is not free.
        self.refresh_the_state_of_the_machine_if_it_is_time();
        if self.pump_task()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The messages go away on their own: the window has to wake up to take
        // them off the screen, or a message that should have gone stays there.
        if self.pump_the_messages()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The search runs on a thread of its own, so the window has to wake
        // up to hear what it found.
        if self.pump_search()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The index of the symbols is built on a thread of its own too.
        if self.pump_symbol_panel()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The host of the extensions is a program of its own, so the window
        // has to wake up to hear what it said.
        if self.pump_extension_host()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The dialog that asks for a folder runs on a thread of its own, so
        // the window has to wake up to hear what the person answered.
        if self.pump_folder_picker()
        {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_repository_clone() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.poll_explorer_tree()
        {
            self.ask_the_windows_to_be_drawn();
        }
        if self.search_state.quick_open.as_mut().is_some_and(|panel| panel.poll_refresh(Instant::now()))
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The editor that waits a while before it saves a file needs to be
        // woken up to see that the hands stopped moving.
        if self.pump_auto_save()
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The model of the line completion is asked when the hands stop, and
        // it answers on a thread of its own: the window has to wake up to
        // hear what it said.
        if self.pump_inline() {
            self.ask_the_windows_to_be_drawn();
        }
        // The work that is not saved is written to a backup every few
        // seconds, so that a crash does not throw it away.
        self.pump_hot_exit();
        // The device is asked whether it is still there. The device says that
        // it was lost through a callback, and the callback is called when the
        // device is polled: without this poll the editor would never hear
        // that the device was lost at all.
        if let Some(renderer) = self.renderer.as_ref() {
            renderer.poll_the_device();
        }
        // The device of the window in front may have been lost: the driver
        // gives it up when it crashes, when the graphics card changes, or
        // when a laptop changes its mind about which card to use. The window
        // is drawn with a new device then — the text of the person is not on
        // the device, so nothing of theirs is lost.
        //
        // The fault that is put in on purpose comes first: the device is
        // destroyed here, and the path below is the one that has to bring it
        // back.
        self.fire_the_device_loss_fault();
        if self.renderer_of_the_front_window_is_lost() {
            self.rebuild_the_renderer();
            self.ask_the_windows_to_be_drawn();
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(
            std::time::Instant::now() + self.how_long_to_wait(),
        ));
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        window_id: WindowId,
        event: WindowEvent,
    ) {
        // The window the event belongs to comes to the front: its documents,
        // its layout, and its renderer are the ones the event is about.
        let Some(index) = self.windows.iter().position(|entry| entry.id == window_id) else {
            return;
        };
        self.bring_the_window_to_the_front(index);
        // The window handle is cloned so that no borrow of `self` is alive
        // while the agent keys are handled.
        let Some(window) = self.window.clone() else {
            return;
        };

        match event {
            WindowEvent::CloseRequested => {
                // A window that has files with changes in it asks first:
                // closing the window must not throw the work of the person
                // away without giving them a chance to keep it.
                self.sync_dirty_flags();
                if let Some(tab) = self.the_first_dirty_tab() {
                    self.tabs_state.closing_the_window = true;
                    self.panels_state.prompt = Some(Prompt::CloseDirty { tab });
                    window.request_redraw();
                    return;
                }
                // The shape of the window, and the place the person was
                // reading, are written one last time: the caret moves without
                // a change of the layout, so this is the moment it is known.
                self.save_session();
                // The window goes; the other windows stay.
                self.close_the_window(index, event_loop);
            }
            WindowEvent::Resized(_) => {
                // The size is asked of the window itself and not taken out of
                // the event. An event can name a size the window has had for
                // a while — the events of the system are queued, and the
                // window may have been given another size in the meantime —
                // and a surface that is given an old size throws away the
                // frames that are on their way to the screen.
                let size = window.inner_size();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(size);
                }
                window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                // The scale of the monitor changed: the window has a new size
                // in physical pixels, and the surface has to be given it, or
                // the window keeps showing a picture of the old size. The
                // size of the text stays the size the person chose.
                let size = window.inner_size();
                if let Some(renderer) = self.renderer.as_mut() {
                    renderer.resize(size);
                }
                window.request_redraw();
            }
            WindowEvent::Ime(ime) => {
                if self.language_state.document_preview.is_some() {
                    return;
                }
                match ime {
                    Ime::Enabled => self.input.enable_ime(true),
                    Ime::Disabled => self.input.enable_ime(false),
                    Ime::Preedit(text, selection) => self.input.set_preedit(text, selection),
                    Ime::Commit(text) => {
                        // While the find bar is open, the composed text goes
                        // into the bar instead of the document.
                        let mut into_the_document = false;
                        // The version of the document before the text goes in:
                        // the places of a snippet move along with the text.
                        let before = self.panes[front_tab(&self.groups)].editor.buffer().version();
                        if let Some(find) = self.find.as_mut() {
                            find.type_text(&self.panes[front_tab(&self.groups)].editor, &text);
                        } else if self.agent_state.agent_panel_open && self.agent_state.agent_input_focused {
                            self.agent_state.agent_input.type_text(&text);
                        } else if let Some(rename) = self.panels_state.rename_box.as_mut() {
                            rename.type_text(&text);
                        } else if let Some(save_as) = self.panels_state.save_as_box.as_mut() {
                            save_as.type_text(&text);
                        } else if let Some(extension) = self.extensions_state.extension_box.as_mut() {
                            extension.type_text(&text);
                        } else if let Some(commit) = self.git_state.commit_box.as_mut() {
                            commit.type_text(&text);
                        } else if let Some(command) = self.panels_state.command_box.as_mut() {
                            command.type_text(&text);
                        } else if let Some(palette) = self.search_state.palette.as_mut() {
                            palette.type_text(&text);
                        } else if let Some(condition) = self.debug_state.breakpoint_box.as_mut() {
                            condition.type_text(&text);
                        } else if let Some(expression) = self.debug_state.debug_expression.as_mut() {
                            expression.type_text(&text);
                        } else if self.console_receives_input() && let Some(mut console) = self.debug_state.console.take() {
                            // The console takes every key while it is open: the
                            // composed text goes into it, and not into the
                            // document behind it.
                            let command = console.type_text(&text);
                            self.debug_state.console = Some(console);
                            if let ConsoleCommand::AskForCompletions { text, column } = command {
                                self.ask_for_the_names(&text, column);
                            }
                        } else if let Some(search) = self.search_state.search.as_mut() {
                            search.type_text(&text);
                        } else if self.tasks_state.terminal_has_focus {
                            self.write_terminal_input(&text);
                        } else {
                            // The text may end the item that is picked: the
                            // item goes into the document first, and the
                            // text is typed after it.
                            self.take_the_completion_of_the_commit_character(&text);
                            if let Err(error) = self.panes[front_tab(&self.groups)].editor.insert(&text) {
                                tracing::error!("failed to commit IME text: {error}");
                            } else {
                                into_the_document = true;
                            }
                        }
                        if into_the_document {
                            // The composed text is text of the document, so
                            // the server hears about it, and it may be asked
                            // to arrange it again.
                            self.keep_the_snippet_in_place(before);
                            self.tell_server_about_the_change();
                            self.sync_dirty_flags();
                            self.format_on_type(&text);
                            self.signature_help_on_type(&text);
                        }
                        self.input.finish_commit();
                    }
                }
                window.request_redraw();
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                    self.modifiers = modifiers.state();
                    // A box of text is over when the keys that made it are let
                    // go: what is left is a plain selection on every line.
                    if !(self.modifiers.control_key()
                        && self.modifiers.shift_key()
                        && self.modifiers.alt_key())
                    {
                        self.end_the_column_selection();
                    }
                }
            WindowEvent::CursorMoved { position, .. } => {
                let scale_factor = window.scale_factor();
                let point = Point {
                    x: position.x as f32 / scale_factor as f32,
                    y: position.y as f32 / scale_factor as f32,
                };
                self.cursor = Some(point);
                let size = self.window_size(scale_factor);
                if let Some(area) = self.document_preview_area(size)
                    && let Some(preview) = &mut self.language_state.document_preview
                {
                    preview.drag(Point { x: point.x - area.origin.x, y: point.y - area.origin.y }, area.size);
                    window.request_redraw();
                    return;
                }
                let edge = self.layout_state.resizing_panel.or_else(|| {
                    if self.a_modal_is_open() {
                        return None;
                    }
                    panel_edge_at(&self.window_layout(self.window_size(scale_factor)), point)
                });
                window.set_cursor(match edge {
                    Some(PanelEdge::Sidebar | PanelEdge::Agent | PanelEdge::Split(_, Axis::Side)) => CursorIcon::EwResize,
                    Some(PanelEdge::Bottom | PanelEdge::Split(_, Axis::Stacked)) => CursorIcon::NsResize,
                    None => CursorIcon::Default,
                });
                self.drag_body(scale_factor);
                let layout = self.window_layout(self.window_size(scale_factor));
                self.remember_the_drop_target(layout.sidebar_content());
                window.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                self.window_focused = focused;
                if !focused {
                    self.layout_state.resizing_panel = None;
                    self.layout_state.minimap_drag = None;
                    self.tabs_state.tab_drag = None;
                    self.explorer_state.explorer_drag = None;
                    self.panes[front_tab(&self.groups)].view.release();
                    // The window is not in front any more: the work that is
                    // not on the screen is written to disk, when that is how
                    // the person asked for it to be written.
                    if self.settings_state.auto_save_mode == auto_save::Mode::OnWindowChange {
                        self.save_the_dirty_ones("窗口失去焦点");
                    }
                }
                window.request_redraw();
            }
            WindowEvent::Occluded(occluded) => {
                // The window is covered by other windows: the system does not
                // draw it, and what it shows is the picture of the last time
                // it was in front — or nothing at all, when the frames of
                // that time were thrown away as well. When the window is in
                // front again, it is drawn again.
                if !occluded {
                    window.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if button == MouseButton::Left && state == ElementState::Released {
                    self.layout_state.minimap_drag = None;
                }
                let size = self.window_size(window.scale_factor());
                if let Some(area) = self.document_preview_area(size) {
                    if button == MouseButton::Left && state == ElementState::Released {
                        if let Some(preview) = &mut self.language_state.document_preview {
                            preview.release();
                        }
                        window.request_redraw();
                        return;
                    }
                    if let Some(point) = self.cursor.filter(|point| area.contains(*point)) {
                        if button == MouseButton::Left
                            && let Some(preview) = &mut self.language_state.document_preview
                        {
                            let local = Point { x: point.x - area.origin.x, y: point.y - area.origin.y };
                            if document_preview::Preview::close_hit(local, area.size) {
                                self.language_state.document_preview = None;
                            } else {
                                preview.press(local, area.size);
                            }
                            window.request_redraw();
                        }
                        return;
                    }
                    if state == ElementState::Pressed {
                        self.language_state.document_preview = None;
                    }
                }
                if button == MouseButton::Left {
                    let scale_factor = window.scale_factor();
                    match state {
                        ElementState::Pressed => self.press_body(scale_factor),
                        ElementState::Released => {
                            if let Some(edge) = self.layout_state.resizing_panel.take() {
                                if matches!(edge, PanelEdge::Bottom) { self.save_bottom_panel(); }
                                self.save_session();
                            }
                            self.finish_tab_drag(scale_factor);
                            let layout = self.window_layout(self.window_size(scale_factor));
                            self.finish_explorer_drag(layout.sidebar_content());
                            self.panes[front_tab(&self.groups)].view.release();
                        }
                    }
                    window.request_redraw();
                } else if button == MouseButton::Right && state == ElementState::Pressed {
                    // The menu of the bar gives up its place: two menus at
                    // once would have the person looking at the wrong one.
                    self.tabs_state.app_menu = None;
                    if !self.press_tab_context_menu(window.scale_factor()) {
                        self.press_explorer_context_menu(window.scale_factor());
                    }
                    window.request_redraw();
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let size = self.window_size(window.scale_factor());
                let panel = self.window_layout(size).agent_panel;
                if panel.size.width > 0.0
                    && self.cursor.is_some_and(|point| panel.contains(point))
                {
                    let pixels = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y * 60.0,
                        MouseScrollDelta::PixelDelta(pixels) => {
                            (pixels.y / window.scale_factor()) as f32
                        }
                    };
                    let limit = self.agent_state.agent_scroll_limit.get();
                    let offset = (self.agent_state.agent_scroll.get().unwrap_or(limit) - pixels).clamp(0.0, limit);
                    self.agent_state.agent_scroll.set((offset < limit).then_some(offset));
                    window.request_redraw();
                    return;
                }
                if self.visible_bottom_tab() == Some(BottomTab::Terminal)
                    && let Some(session) = self.the_active_terminal()
                    && let Some(point) = self.cursor
                {
                    let size = self.window_size(window.scale_factor());
                    let panel = self.window_layout(size).bottom_panel;
                    if bottom_panel::content(panel).contains(point) {
                        let lines = match delta {
                            MouseScrollDelta::LineDelta(_, y) => (y * 3.0).round() as isize,
                            MouseScrollDelta::PixelDelta(pixels) => {
                                (pixels.y / (18.0 * window.scale_factor())).round() as isize
                            }
                        };
                        session.terminal.scroll(lines);
                        window.request_redraw();
                        return;
                    }
                }
                if let Some(area) = self.document_preview_area(size)
                    && self.cursor.is_some_and(|point| area.contains(point))
                    && let Some(preview) = &mut self.language_state.document_preview
                {
                    let lines = match delta {
                        MouseScrollDelta::LineDelta(_, y) => (y * 3.0).round() as isize,
                        MouseScrollDelta::PixelDelta(pixels) => {
                            (pixels.y / (32.0 * window.scale_factor())).round() as isize
                        }
                    };
                    preview.scroll(-lines, area.size.height);
                    window.request_redraw();
                    return;
                }
                if self.layout_state.sidebar.section == Section::Builtin(Activity::Files)
                    && let Some(point) = self.cursor
                    && let Some(tree) = &self.explorer_state.tree
                {
                    let area = self.window_layout(self.window_size(window.scale_factor())).sidebar_content();
                    if area.size.width > 0.0 && area.contains(point) {
                        let list = codeweaver_ui::list::ListViewport::new(
                            tree.nodes().len(), area.size.height, sidebar::ROW_HEIGHT,
                        );
                        let lines = match delta {
                            MouseScrollDelta::LineDelta(_, lines) => (lines * 3.0).round() as isize,
                            MouseScrollDelta::PixelDelta(pixels) => (pixels.y / f64::from(sidebar::ROW_HEIGHT)).round() as isize,
                        };
                        self.explorer_state.explorer_scroll = list.scroll(self.explorer_state.explorer_scroll, -lines);
                        window.request_redraw();
                        return;
                    }
                }
                if self.visible_bottom_tab() == Some(BottomTab::Problems) && let Some(point) = self.cursor {
                    let size = self.window_size(window.scale_factor());
                    let area = bottom_panel::content(self.window_layout(size).bottom_panel);
                    if area.size.height > 0.0 && area.contains(point) {
                        let lines = match delta {
                            MouseScrollDelta::LineDelta(_, lines) => (lines * 3.0).round() as isize,
                            MouseScrollDelta::PixelDelta(pixels) => (pixels.y / f64::from(sidebar::ROW_HEIGHT)).round() as isize,
                        };
                        let visible = (area.size.height / sidebar::ROW_HEIGHT).floor() as usize;
                        let maximum = self.diagnostic_rows().len().saturating_sub(visible.max(1));
                        self.layout_state.problem_scroll = self.layout_state.problem_scroll.min(maximum)
                            .saturating_add_signed(-lines).min(maximum);
                        window.request_redraw();
                        return;
                    }
                }
                if self.modifiers.control_key() {
                    // The wheel with the control key held changes the size of
                    // the text instead of scrolling it.
                    let notches = match delta {
                        MouseScrollDelta::LineDelta(_, y) => y,
                        MouseScrollDelta::PixelDelta(pixels) => pixels.y as f32 / 40.0,
                    };
                    if notches != 0.0 {
                        let zoom = if notches > 0.0 {
                            self.settings_state.user_zoom.bigger()
                        } else {
                            self.settings_state.user_zoom.smaller()
                        };
                        self.set_zoom(zoom);
                        self.say_the_size();
                    }
                    window.request_redraw();
                    return;
                }
                let lines = self.vertical_wheel_lines(delta, window.scale_factor());
                if lines != 0.0 {
                    self.scroll_body_by_wheel(lines);
                    window.request_redraw();
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                if let Some(area) = self.document_preview_area(self.window_size(window.scale_factor())) {
                    if self.command_of_the_key(&event.logical_key.as_ref()).as_deref() == Some("editor.documentPreview") {
                        self.language_state.document_preview = None;
                        window.request_redraw();
                        return;
                    }
                    let preview = self.language_state.document_preview.as_mut().expect("preview area belongs to an open preview");
                    let height = area.size.height;
                    match event.logical_key.as_ref() {
                        Key::Named(NamedKey::Escape) => self.language_state.document_preview = None,
                        Key::Named(NamedKey::ArrowDown) => preview.scroll(1, height),
                        Key::Named(NamedKey::ArrowUp) => preview.scroll(-1, height),
                        Key::Named(NamedKey::PageDown) => preview.scroll(15, height),
                        Key::Named(NamedKey::PageUp) => preview.scroll(-15, height),
                        Key::Named(NamedKey::Home) => preview.scroll(isize::MIN, height),
                        Key::Named(NamedKey::End) => preview.scroll(isize::MAX, height),
                        _ => {}
                    }
                    window.request_redraw();
                    return;
                }
                if self.search_state.replace_review.is_some() {
                    if !event.repeat {
                        self.handle_replace_review(&event.logical_key.as_ref());
                    }
                    window.request_redraw();
                    return;
                }
                // A key is not a click: the clicks that were made in a row are
                // over, so that the next click is a first click again.
                self.clicks.forget();
                if self.handle_tab_menu_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                if self.handle_explorer_menu_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The menu of the bar takes every key while it is open.
                if self.handle_app_menu_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // While the window is asking a question, it takes every key.
                if self.handle_prompt_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The list of the messages takes every key while it is open.
                if self.handle_the_list_of_the_messages(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The comparison of the file on disk with the buffer takes
                // the escape key: the person is looking at the two versions,
                // and the escape key is how they say they have seen enough.
                if self.panels_state.compare.is_some()
                    && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Escape))
                {
                    self.panels_state.compare = None;
                    self.status = Some("比较关掉了".to_owned());
                    window.request_redraw();
                    return;
                }
                if self.handle_explorer_edit_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The box that filters the files of the tree takes every key
                // while it is open: a name that is written in it is not a
                // command of the editor.
                if self.handle_the_filter_of_the_tree(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The boxes that change the folders of the workspace take every
                // key while they are open: a path that is typed into the
                // document is not a path.
                if self.handle_workspace_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The boxes that change the extensions take every key as well:
                // a path that is typed into the document is not a path, and an
                // extension that is picked out of the document is not one.
                if self.handle_extension_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The picker of the tasks takes every key while it is open.
                if self.handle_task_picker_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The picker of the terminal profiles takes every key while
                // it is open.
                if self.handle_profile_picker_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The panel that lists the commands takes every key while it
                // is open.
                if self.handle_palette_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The developer panel takes every key while it is open.
                if self.handle_developer_key(&event.logical_key.as_ref(), window.scale_factor()) {
                    window.request_redraw();
                    return;
                }
                // The pages of the editor take every key while they are in
                // front, and Ctrl+, opens the settings.
                if self.handle_page_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The console of the debugger takes every key while it is
                // open: what is typed into it is not typed into the document.
                if self.handle_console_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The box that asks which configuration to run takes every
                // key while it is open.
                if self.handle_launch_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // Ctrl+Shift+G opens the panel of the changes. While the
                // panel is open it takes every key.
                if self.handle_git_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // Ctrl+Shift+F opens the panel that finds text in the files.
                // While the panel is open it takes every key.
                if self.handle_search_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                if self.handle_quick_open_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // Ctrl+Shift+O opens the panel that lists the symbols of the
                // project. While the panel is open it takes every key.
                if self.handle_symbol_panel_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // Ctrl+F9 asks for the condition of the breakpoint on the
                // line of the caret. While the box is open it takes every
                // key.
                if self.handle_breakpoint_box_key(&event.logical_key.as_ref(), event.text.as_deref())
                {
                    window.request_redraw();
                    return;
                }
                // Ctrl+Shift+E asks for an expression to be worked out. While
                // the box is open it takes every key.
                if self.handle_debug_box_key(&event.logical_key.as_ref(), event.text.as_deref())
                {
                    window.request_redraw();
                    return;
                }
                // F9 puts a breakpoint, F5 starts the debugging, F10 and F11
                // walk through the program.
                if self.handle_debug_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The box that asks for a command takes every key while it is
                // open. It is opened by the command route (Ctrl+Shift+U).
                if self.handle_command_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // Ctrl+Shift+T opens the terminal. While the terminal has the
                // focus, what is typed goes into it.
                if self.handle_terminal_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // Alt+Enter asks the server what it offers to do about the
                // place of the caret.
                if self.handle_action_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The activity bar takes the keyboard when the person says so.
                if self.handle_activity_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The tree of the Explorer takes the keys while it has them:
                // the arrows walk the rows, Enter opens them, Backspace goes to
                // the folder above.
                if self.handle_explorer_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // The key may be the key of a command of the editor. The
                // route does not know the commands one by one: it asks the
                // registry.
                if self.run_the_command_of_the_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // Ctrl+Shift+B builds the project; Esc closes the output of
                // the task.
                if self.handle_task_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // A rename that waits for the user to say yes takes every
                // key: nothing may happen behind it that the user cannot
                // see.
                if self.handle_rename_preview_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // While the box that asks for the new name is open, the keys
                // go to it.
                if self.handle_rename_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The box that asks for the path to write to takes every key
                // while it is open: a path that is typed into the document is
                // not a path.
                if self.handle_save_as_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                if self.handle_agent_input_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                if self.handle_agent_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                if self.handle_find_key(&event.logical_key.as_ref()) {
                    window.request_redraw();
                    return;
                }
                // While the filter of the problems panel has the keyboard, the
                // keys go to it.
                if self.handle_problem_filter_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // While the find bar is open, the keys go to the bar.
                if self.handle_find_bar_key(&event.logical_key.as_ref(), event.text.as_deref()) {
                    window.request_redraw();
                    return;
                }
                // The list of completions and the request for one belong to
                // the language server.
                if self.handle_lsp_key(&event.logical_key.as_ref()) {
                    self.tell_server_about_the_change();
                    window.request_redraw();
                    return;
                }
                let scale_factor = window.scale_factor();
                // The layout is measured from the text on screen, so it has
                // to be current before the caret is moved.
                self.rebuild_layout(scale_factor);
                // A file that is too big for the editor to keep up with is
                // read-only: it can be read and searched in, but it is not
                // changed. The keys that move the caret still work.
                if self.the_front_file_is_read_only()
                    && the_key_changes_the_text(&event.logical_key)
                {
                    self.refuse_the_change_to_a_read_only_file();
                    window.request_redraw();
                    return;
                }
                if !matches!(event.logical_key.as_ref(), Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)) {
                    self.panes[front_tab(&self.groups)].view.reset_caret_positions();
                }
                // The text that was typed is kept aside: the server may want
                // the text to be arranged again as it is typed, and it may
                // only be asked about that after it has heard about the new
                // text.
                let mut typed: Option<String> = None;
                // The version of the document before the key: the places of a
                // snippet move along with the text.
                let pane = &self.panes[front_tab(&self.groups)];
                let previous_caret = pane.editor.caret().0;
                let previous_version = pane.editor.buffer().version();
                // The keys of the history are read before the match, because
                // the match below is about the keys of the text. Ctrl+Z takes
                // the change back, Ctrl+Y makes it again, and Ctrl+Shift+Z is
                // the second key of redo: a key that means redo must never
                // take the change back.
                let history = match event.logical_key.as_ref() {
                    Key::Character(character) => character.chars().next().and_then(|letter| {
                        commands::the_history_of_the_key(
                            self.modifiers.control_key(),
                            self.modifiers.shift_key(),
                            letter,
                        )
                    }),
                    _ => None,
                };
                let result = match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Backspace) => self.panes[front_tab(&self.groups)].editor.backspace(),
                    Key::Named(NamedKey::Delete) => self.panes[front_tab(&self.groups)].editor.delete_forward(),
                    Key::Named(NamedKey::ArrowLeft) if self.modifiers.shift_key() => {
                        self.panes[front_tab(&self.groups)].editor.extend_left();
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowRight) if self.modifiers.shift_key() => {
                        self.panes[front_tab(&self.groups)].editor.extend_right();
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowUp) if self.modifiers.shift_key() => {
                        let pane = &mut self.panes[front_tab(&self.groups)];
                        pane.view.extend_vertical(&mut pane.editor, -1);
                        Ok(())
                    }
                    Key::Named(NamedKey::Tab) if self.modifiers.shift_key() => {
                        // Shift+Tab takes one step of the indentation away
                        // from the lines in front.
                        self.outdent_the_lines();
                        Ok(())
                    }
                    Key::Named(NamedKey::Tab) => {
                        // Tab puts one step of the indentation in. The list
                        // of completions and the places of a snippet take the
                        // tab key before this: they are of the person who is
                        // typing.
                        self.indent_the_lines();
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowDown) if self.modifiers.shift_key() => {
                        let pane = &mut self.panes[front_tab(&self.groups)];
                        pane.view.extend_vertical(&mut pane.editor, 1);
                        Ok(())
                    }
                    Key::Named(NamedKey::Home) if self.modifiers.shift_key() => {
                        let pane = &mut self.panes[front_tab(&self.groups)];
                        pane.view.extend_to_line_edge(&mut pane.editor, false);
                        Ok(())
                    }
                    Key::Named(NamedKey::End) if self.modifiers.shift_key() => {
                        let pane = &mut self.panes[front_tab(&self.groups)];
                        pane.view.extend_to_line_edge(&mut pane.editor, true);
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowLeft) => {
                        self.panes[front_tab(&self.groups)].editor.move_left();
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowRight) => {
                        self.panes[front_tab(&self.groups)].editor.move_right();
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowUp) => {
                        self.move_caret_vertically(scale_factor, -1);
                        Ok(())
                    }
                    Key::Named(NamedKey::ArrowDown) => {
                        self.move_caret_vertically(scale_factor, 1);
                        Ok(())
                    }
                    Key::Named(NamedKey::Escape) => {
                        // The escape key cancels the selection and the box of
                        // text with it: one caret is left.
                        self.cancel_the_selection();
                        Ok(())
                    }
                    Key::Named(NamedKey::Home) => {
                        let pane = &mut self.panes[front_tab(&self.groups)];
                        pane.view.move_to_line_edge(&mut pane.editor, false);
                        Ok(())
                    }
                    Key::Named(NamedKey::End) => {
                        let pane = &mut self.panes[front_tab(&self.groups)];
                        pane.view.move_to_line_edge(&mut pane.editor, true);
                        Ok(())
                    }
                    Key::Named(NamedKey::Enter) => {
                        let inserted = smart_edit::enter(&mut self.panes[front_tab(&self.groups)].editor);
                        if let Ok(text) = &inserted { typed = Some(text.clone()); }
                        inserted.map(|_| ())
                    }
                    _ if history == Some(commands::History::Undo) => {
                        // Ctrl+Z is the key of the command `editor.undo`, so
                        // the command route has already run it by now. The
                        // branch is here for the case where the command was
                        // not run: the key that was pressed is still the one
                        // that takes the change back.
                        self.undo_the_last_change()
                    }
                    _ if history == Some(commands::History::Redo) => self.redo_the_last_change(),
                    _ if self.input.preedit().is_empty()
                        && !self.modifiers.control_key()
                        && let Some(text) = event.text
                        && !text.chars().any(char::is_control) =>
                    {
                        let editor = &mut self.panes[front_tab(&self.groups)].editor;
                        // What typing the character does: it may go around the
                        // selection, it may bring its pair with it, or it may
                        // go in as it is.
                        let outcome = smart_edit::type_text(editor, &text).map(|written| {
                            if !written.is_empty() {
                                typed = Some(written);
                            }
                        });
                        if outcome.is_ok() {
                            // Only text that really went in is text the server may be asked about.
                        }
                        outcome
                    }
                    _ => Ok(()),
                };
                if let Err(error) = result {
                    tracing::error!("editor input transaction failed: {error}");
                }
                // The places of the snippet move along with the text.
                self.keep_the_snippet_in_place(previous_version);
                // The text may have changed, so the layout is measured again
                // and the caret is brought back on screen.
                self.rebuild_layout(scale_factor);
                self.keep_changed_editor_input_visible(
                    scale_factor,
                    previous_caret,
                    previous_version,
                );
                self.tell_server_about_the_change();
                // The tab now says that it has changes that are not on disk.
                self.sync_dirty_flags();
                // The server has heard about the new text, and only now it is
                // asked to arrange it again.
                if let Some(text) = typed.as_deref() {
                    self.format_on_type(text);
                    self.signature_help_on_type(text);
                    // The server names the characters that bring its list of
                    // completions up. When one of them is typed, the list is
                    // asked for right away.
                    self.completion_on_type(text);
                }
                // The model is asked what could come next at the caret. The
                // question goes to a thread of its own, so the window keeps
                // drawing while the model thinks.
                if typed.is_some() {
                    self.ask_for_inline_completion();
                }
                window.request_redraw();
            }
            WindowEvent::RedrawRequested => {
                // The pictures the extensions brought are put on the GPU
                // before anything is drawn: a view draws its picture in the
                // place of the glyph.
                self.upload_the_pictures_of_the_extensions();
                // The breakpoints follow the text: a breakpoint that was above
                // a line that was added is on the line the text is on now.
                self.follow_the_breakpoints();
                // The agent's output is collected once per frame, so a reply
                // appears while the agent is still producing it. Collecting it
                // here is also what records the baseline of a change the
                // agent proposes.
                if self.pump_agent() {
                    window.request_redraw();
                }
                // The language server answers on its own thread, so its
                // answers are collected the same way.
                if self.pump_lsp() {
                    window.request_redraw();
                }
                // The task talks on a thread of its own as well.
                if self.pump_task() {
                    window.request_redraw();
                }
                // The debug adapter talks on a thread of its own as well.
                if self.pump_debug() {
                    window.request_redraw();
                }
                // The highlighter answers on its own thread as well. The
                // answer belongs to a version of the text: an answer that
                // arrives after the text changed again is dropped.
                if self.pump_syntax() {
                    window.request_redraw();
                }
                // The files on disk are looked at now and then, so a file
                // that changed behind the editor's back is noticed.
                if self.poll_disk() {
                    window.request_redraw();
                }
                // What the editor says about itself goes into the log of the
                // run, once per change.
                self.log_the_status_if_it_changed();
                // The status bar is read before the renderer is borrowed.
                let status = self.status_bar_text();
                // The lines of the developer panel are read before the
                // renderer is borrowed as well.
                let developer_lines = self.dev_state.developer.as_ref().map(|_| self.developer_lines());
                // The output of the task is read before the renderer is
                // borrowed as well.
                let bottom_tab = self.visible_bottom_tab();
                let task_panel = match bottom_tab {
                    Some(BottomTab::Output) if !self.tasks_state.task_title.is_empty() => Some(TaskPanel {
                        terminal: false,
                        terminal_cursor: None,
                        lines: &self.tasks_state.task_output.lines,
                        state: &self.tasks_state.task_output.state,
                        title: &self.tasks_state.task_title,
                        input: None,
                        focused: false,
                        terminals: &[],
                        active_terminal: 0,
                        shell_note: "",
                    }),
                    Some(BottomTab::Terminal) if !self.tasks_state.terminals.is_empty() => {
                        // The terminals are read as the field they are, and
                        // not through a method: the renderer is borrowed
                        // right after, and the two must not fight.
                        let terminals = &self.tasks_state.terminals;
                        let at = self.tasks_state.active_terminal;
                        match terminals.get(at) {
                            Some(session) => Some(TaskPanel {
                                terminal: true,
                                terminal_cursor: session.cursor,
                                lines: &session.output.lines,
                                state: &session.output.state,
                                title: "终端",
                                input: None,
                                focused: self.tasks_state.terminal_has_focus,
                                terminals: &self.tasks_state.terminal_tabs,
                                active_terminal: self.tasks_state.active_terminal,
                                shell_note: &self.tasks_state.terminal_note,
                            }),
                            None => None,
                        }
                    }
                    _ => None,
                };
                // The panel of the debugger is read before the renderer is
                // borrowed as well.
                let debug_panel = self.debug_state.debug.as_ref().map(|debug| DebugPanel {
                    state: debug.state,
                    output: &debug.output,
                    variables: &debug.variables,
                    children: &debug.children,
                    threads: &debug.threads,
                    current_thread: Some(debug.thread_id),
                    frame: debug.frame.as_deref(),
                    frames: &debug.frames,
                    selected_frame: debug.selected_frame,
                    program: &debug.program,
                });
                // The breakpoints in the margin belong to the file that the
                // column shows, so they are worked out with the columns.
                let scale_factor = window.scale_factor();
                // Where the parts of the window are, and what the side bar
                // shows, are worked out before the renderer is borrowed.
                let size = self.window_size(scale_factor);
                let layout = self.window_layout(size);
                let focus_bounds = if !self.window_focused || self.a_modal_is_open() {
                    None
                } else if self.agent_state.agent_input_focused {
                    Some(layout.agent_panel)
                } else if self.layout_state.activity_focus {
                    Some(layout.activity_bar)
                } else if self.tasks_state.terminal_has_focus || self.console_receives_input() {
                    Some(layout.bottom_panel)
                } else {
                    layout.column(self.groups.active()).map(|column| column.tab_bar)
                };
                let sidebar_rows = self.sidebar_rows(layout.sidebar_content());
                let problems = if bottom_tab == Some(BottomTab::Problems) {
                    self.bottom_problem_rows(bottom_panel::content(layout.bottom_panel))
                } else {
                    Vec::new()
                };
                // The title of the side bar is worked out before the renderer
                // is borrowed, like the rows are.
                let sidebar_title = self.sidebar_title();
                // The buttons of the title bar are worked out before the
                // renderer is borrowed, like the rows are.
                let sidebar_actions = self.the_actions_of_the_title_bar();
                // The title of the window says which file is on screen: two
                // editors open on the same machine are told apart by it.
                let title = self.window_title();
                if self.session_state.last_title.as_deref() != Some(title.as_str()) {
                    window.set_title(&title);
                    self.session_state.last_title = Some(title);
                }
                let badges = self.badges();
                // The views of the extensions are sections of the side bar:
                // they are drawn on the activity bar after the editor's own.
                let extension_views = self.the_view_sections();
                // The columns of the window: each of them shows a file of its
                // own. They are worked out before the renderer is borrowed.
                let columns = self.columns_of_the_window();
                let completion_is_current = self.language_state.completion.is_some()
                    && self.language_state.completion_origin == self.completion_target();
                // The suggestion of the model belongs to the file that is on
                // screen: it is worked out before the panes are borrowed.
                let ghost_tab = front_tab(&self.groups);
                let ghost = self
                    .inline
                    .ghost_text(ghost_tab, &self.panes[ghost_tab].editor)
                    .map(str::to_owned);
                let Some(renderer) = self.renderer.as_mut() else {
                    return;
                };
                let size = window.inner_size();
                if size.width == 0 || size.height == 0 {
                    return;
                }
                renderer.resize(size);
                let prompt_text = self.panels_state.prompt.as_ref().map(|prompt| prompt.text());
                let conflict = self.panels_state.conflicts.as_ref().map(|pending| ConflictView {
                    total: pending.merge.conflicts.len(),
                    selected: pending.selected,
                    items: pending
                        .merge
                        .conflicts
                        .iter()
                        .map(|conflict| ConflictItem {
                            ours: conflict.ours.join(" / "),
                            theirs: conflict.theirs.join(" / "),
                        })
                        .collect(),
                });
                // The title of the side bar is worked out before the scene is
                // built: the scene borrows the panes of the window.
                let scene = build_scene(
                    renderer,
                    layout,
                    &mut self.panes,
                    &columns,
                    &self.input,
                    Chrome {
                        document_preview: self.language_state.document_preview.as_mut(),
                        theme: &self.theme.palette,
                        replace_review: self.search_state.replace_review.as_ref(),
                        bottom_tab,
                        problems: &problems,
                        problem_filter: &self.layout_state.problem_filter,
                        focus_bounds,
                        agent: &self.agent_state,
                        explorer_focus: self.explorer_state.explorer_focus,
                        status,
                        toasts: &self.toasts,
                        sidebar: self.layout_state.sidebar.clone(),
                        sidebar_title,
                        translator: &self.settings_state.translator,
                        sidebar_rows: &sidebar_rows,
                        sidebar_actions: &sidebar_actions,
                        badges,
                        extension_views: &extension_views,
                        find: self.find.as_ref(),
                        rename: self.panels_state.rename_box.as_ref(),
        rename_preview: self.language_state.rename_preview.as_ref(),
                        completion: self.language_state.completion.as_ref().filter(|_| completion_is_current),
                        ghost: ghost.as_deref(),
                        hover: self.language_state.hover.as_deref(),
                        signature_help: self.language_state.signature_help.text(),
                        actions: self.language_state.actions.as_ref(),
                        task_panel,
                        active_column: self.groups.active(),
                        prompt: prompt_text.as_deref(),
                        settings_page: self.settings_state.settings_page.as_ref(),
                        recent_projects: &self.session_state.recent_projects,
                        shortcuts_page: self.settings_state.shortcuts_page.as_ref(),
                        git: self.git_state.git.as_ref(),
                        commit: self.git_state.commit_box.as_ref(),
                        git_box: self.git_state.git_box.as_ref(),
                        command: self.panels_state.command_box.as_ref().map(|box_| box_.field()),
                        breakpoint_box: self.debug_state.breakpoint_box.as_ref().map(|box_| box_.field()),
                        expression: self.debug_state.debug_expression.as_ref().map(|box_| box_.field()),
                        add_folder: self.panels_state.add_folder_box.as_ref(),
                        save_as: self.panels_state.save_as_box.as_ref(),
                        compare: self.panels_state.compare.as_ref(),
                        // The name of a new file or folder, and the new name of
                        // one that is there, are typed in the tree: only the
                        // question about a deletion floats over the text.
                        explorer_edit: self.explorer_state.explorer_edit
                            .as_ref()
                            .filter(|(edit, _)| matches!(edit, ExplorerEdit::Delete(_)))
                            .map(|(_, box_)| box_),
                        explorer_filter: self.explorer_state.explorer_filter.as_ref(),
                        explorer_drop_target: self.explorer_state.explorer_drop_target.as_deref(),
                        explorer_menu: self.explorer_state.explorer_menu.as_ref(),
                        tab_menu: self.tabs_state.tab_menu.as_ref(),
                        app_menu: self.tabs_state.app_menu.as_ref(),
                        remove_root: self.panels_state.remove_root_box.as_ref(),
                        extension_box: self.extensions_state.extension_box.as_ref(),
                        extension_pick: self.extensions_state.extension_pick_box.as_ref(),
                        market: self.extensions_state.market_box.as_ref(),
                        search: self.search_state.search.as_ref(),
            symbol_panel: self.search_state.symbol_panel.as_ref(),
            quick_open: self.search_state.quick_open.as_ref(),
                        palette: self.search_state.palette.as_ref(),
                        task_picker: self.tasks_state.task_picker.as_ref(),
                        profile_picker: self.tasks_state.profile_picker.as_ref(),
                        developer: self.dev_state.developer.as_ref(),
                        developer_lines: developer_lines.as_deref().unwrap_or(&[]),
                        debug: debug_panel,
                        console: self.debug_state.console.as_ref(),
                        console_output: self.debug_state.debug
                            .as_ref()
                            .map(|debug| debug.output.as_slice())
                            .unwrap_or(&[]),
                        launch: self.debug_state.launch_picker.as_ref(),
                        conflicts: conflict,
                    },
                );
                match renderer.render(&scene, scale_factor) {
                    Ok(()) => {}
                    Err(RendererError::Surface(wgpu::SurfaceError::OutOfMemory)) => {
                        tracing::error!("GPU is out of memory; exiting");
                        event_loop.exit();
                    }
                    Err(error) => {
                        tracing::error!("frame rendering failed: {error}");
                    }
                }
                // The picture of the window, when it was asked for: the frame
                // that is on the screen is drawn into a texture of its own,
                // read back and written as a PNG.
                if let Some(path) = self.dev_state.export_picture.take() {
                    match screenshot::save(renderer, &scene, scale_factor, &path) {
                        Ok(()) => {
                            let said = format!("窗口已经存成 {}", path.display());
                            tracing::info!("{said}");
                            self.status = Some(said);
                        }
                        Err(error) => {
                            tracing::error!("the picture of the window was not written: {error}");
                            self.status = Some(format!("窗口存不成图片：{error}"));
                        }
                    }
                }
            }
            _ => {}
        }
    }
}