// The window events of the application.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl ApplicationHandler<AppEvent> for NativeApplication {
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
        if self
            .session_state
            .window_made_at
            .is_some_and(|made| made.elapsed() < Duration::from_millis(1000))
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The agent answers on its own thread, so the window has to wake up
        // from time to time to hear what it said. Without this, the panel
        // stays as it was until the user happened to move the mouse.
        if self.pump_explorer_open() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_agent_start() {
            self.ask_the_windows_to_be_drawn();
        }
        // The same goes for an extension that is being installed: the market
        // may be behind a network.
        if self.pump_extension_install() {
            self.ask_the_windows_to_be_drawn();
        }
        // And for the markets that are being read: an index may be behind a
        // network too.
        if self.pump_extension_market() {
            self.ask_the_windows_to_be_drawn();
        }
        // And for the grammars of the languages of the extensions: they are
        // loaded on a thread of their own, and the window has to wake up to
        // hear that they are there. Without this, a file of a language an
        // extension brought stays plain text until the person happens to
        // move the mouse.
        if self.pump_the_grammars() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_agent() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_lsp() {
            self.ask_the_windows_to_be_drawn();
        }
        // The highlighter works on a thread of its own too: the colours of
        // the text and the bracket that goes with the one next to the caret
        // are its answer. The window has to wake up to hear it: without
        // this, the answer waits in its channel until something else asks
        // for a picture, and the text stays plain until then.
        if self.pump_syntax() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_document_preview() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_video() {
            self.ask_the_windows_to_be_drawn();
        }
        // And the debugger talks on a thread of its own: the place the
        // program stopped in, and the variables of that place, are its
        // answer. Without this, the program stops again and the window
        // keeps showing the place it stopped in before.
        if self.pump_debug() {
            self.ask_the_windows_to_be_drawn();
        }
        // The events are written to the file once in a while, so that a
        // person who is busy typing does not make the editor write to the
        // disk over and over.
        self.write_the_telemetry();
        // The machine is asked how it is now and then: the driver is asked
        // over the system, and that is not free.
        self.refresh_the_state_of_the_machine_if_it_is_time();
        if self.pump_task() {
            self.ask_the_windows_to_be_drawn();
        }
        // The messages go away on their own: the window has to wake up to take
        // them off the screen, or a message that should have gone stays there.
        if self.pump_the_messages() {
            self.ask_the_windows_to_be_drawn();
        }
        // The search runs on a thread of its own, so the window has to wake
        // up to hear what it found.
        if self.pump_search() {
            self.ask_the_windows_to_be_drawn();
        }
        // The index of the symbols is built on a thread of its own too.
        if self.pump_symbol_panel() {
            self.ask_the_windows_to_be_drawn();
        }
        // The host of the extensions is a program of its own, so the window
        // has to wake up to hear what it said.
        if self.pump_extension_host() {
            self.ask_the_windows_to_be_drawn();
        }
        // The dialog that asks for a folder runs on a thread of its own, so
        // the window has to wake up to hear what the person answered.
        if self.pump_folder_picker() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_repository_clone() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_remote_repository() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.pump_git_panel_load() {
            self.ask_the_windows_to_be_drawn();
        }
        if self.poll_explorer_tree() {
            self.ask_the_windows_to_be_drawn();
        }
        // The row above the text follows the caret: the symbols the caret is
        // inside of are not the ones of the line it was on a moment ago.
        if self.pump_the_crumbs() {
            self.ask_the_windows_to_be_drawn();
        }
        // The colour the caret is on is said in the state line.
        if self.pump_the_color_under_the_caret() {
            self.ask_the_windows_to_be_drawn();
        }
        if self
            .search_state
            .quick_open
            .as_mut()
            .is_some_and(|panel| panel.poll_refresh(Instant::now()))
        {
            self.ask_the_windows_to_be_drawn();
        }
        // The editor that waits a while before it saves a file needs to be
        // woken up to see that the hands stopped moving.
        if self.pump_auto_save() {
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
        let gpu_poll_interval = std::time::Duration::from_millis(250);
        if let Some(renderer) = self.renderer.as_ref()
            && self
                .last_gpu_poll
                .is_none_or(|last| last.elapsed() >= gpu_poll_interval)
        {
            renderer.poll_the_device();
            self.last_gpu_poll = Some(std::time::Instant::now());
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
        let search_caret_visible = self.search_caret_visible();
        if search_caret_visible != self.search_state.search_caret_drawn {
            self.search_state.search_caret_drawn = search_caret_visible;
            self.ask_the_windows_to_be_drawn();
        }
        let agent_caret_visible = self.agent_caret_visible();
        if agent_caret_visible != self.agent_state.agent_caret_drawn {
            self.agent_state.agent_caret_drawn = agent_caret_visible;
            self.ask_the_windows_to_be_drawn();
        }
        let editor_carets_hidden = self.editor_carets_hidden();
        if editor_carets_hidden != self.editor_carets_hidden {
            self.editor_carets_hidden = editor_carets_hidden;
            self.ask_the_windows_to_be_drawn();
        }
        // The tip of the thing the pointer is on is shown by a timer: the
        // window has to wake up to see the timer go off, or the tip waits
        // for the next thing that asks for a frame.
        let mut wait = self.how_long_to_wait();
        if self.ui.tooltip.is_waiting() {
            let left = self.ui.tooltip.time_left().unwrap_or(0);
            // The tip is due in that many milliseconds: the window waits
            // exactly that long, and not a whole tick more.
            wait = wait.min(Duration::from_millis(left.max(1)));
            if left == 0 {
                // The tip is due: the window has to be drawn again, or the
                // tip stays on the screen of the frame before.
                self.ask_the_windows_to_be_drawn();
            }
        }
        event_loop.set_control_flow(ControlFlow::WaitUntil(std::time::Instant::now() + wait));
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::BackgroundReady => {
                let explorer_changed = self.pump_explorer_open();
                let syntax_changed = self.pump_syntax();
                let lsp_changed = self.pump_lsp();
                let extension_install_changed = self.pump_extension_install();
                let extension_market_changed = self.pump_extension_market();
                let grammar_changed = self.pump_the_grammars();
                let extension_host_changed = self.pump_extension_host();
                let search_changed = self.pump_search();
                let symbol_changed = self.pump_symbol_panel();
                let debug_changed = self.pump_debug();
                let git_panel_changed = self.pump_git_panel_load();
                let repository_clone_changed = self.pump_repository_clone();
                let remote_repository_changed = self.pump_remote_repository();
                let folder_picker_changed = self.pump_folder_picker();
                let explorer_badges_changed = self.take_the_badges();
                let inline_changed = self.pump_inline();
                let agent_started = self.pump_agent_start();
                let agent_changed = self.pump_agent();
                let task_changed = self.pump_task();
                let document_preview_changed = self.pump_document_preview();
                if explorer_changed
                    || syntax_changed
                    || lsp_changed
                    || extension_install_changed
                    || extension_market_changed
                    || grammar_changed
                    || extension_host_changed
                    || search_changed
                    || symbol_changed
                    || debug_changed
                    || git_panel_changed
                    || repository_clone_changed
                    || remote_repository_changed
                    || folder_picker_changed
                    || explorer_badges_changed
                    || inline_changed
                    || agent_started
                    || agent_changed
                    || task_changed
                    || document_preview_changed
                {
                    self.ask_the_windows_to_be_drawn();
                }
            }
        }
    }

    /// Called when something happened to the window.
    ///
    /// Every event has a method of its own: the ones are in
    /// `app/window_events.rs`.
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

        #[cfg(windows)]
        if let Some(adapter) = self.windows[index].accessibility.as_mut() {
            adapter.process_event(&window, &event);
        }

        match event {
            WindowEvent::CloseRequested => {
                self.on_the_window_is_closed(&window, index, event_loop);
            }
            WindowEvent::Resized(_) => {
                self.on_the_window_is_resized(&window);
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.on_the_scale_of_the_monitor_changed(&window);
            }
            WindowEvent::Ime(ime) => {
                self.on_the_ime(&window, ime);
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                self.on_the_modifiers_changed(modifiers);
            }
            WindowEvent::CursorMoved { position, .. } => {
                self.on_the_cursor_moved(&window, position);
            }
            WindowEvent::CursorLeft { .. } => {
                self.on_the_cursor_left(&window);
            }
            WindowEvent::Focused(focused) => {
                self.on_the_window_is_focused(&window, focused);
            }
            WindowEvent::Occluded(occluded) => {
                self.on_the_window_is_covered(&window, occluded);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                self.on_the_mouse(&window, index, event_loop, state, button);
            }
            WindowEvent::MouseWheel { delta, .. } => {
                self.on_the_wheel(&window, delta);
            }
            WindowEvent::DroppedFile(path) if self.agent_state.agent_input_focused => {
                if self.attach_file_to_agent_prompt(&path) {
                    self.invalidate_window(&window, app_invalidation::Invalidation::Layout);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                self.on_a_key(&window, event);
            }
            WindowEvent::RedrawRequested => {
                self.on_the_redraw(&window, event_loop);
                #[cfg(windows)]
                if let Some(mut adapter) = self.windows[index].accessibility.take() {
                    adapter.update_if_active(|| {
                        self.the_accessibility_tree()
                            .uia_update(window.scale_factor())
                    });
                    self.windows[index].accessibility = Some(adapter);
                }
            }
            _ => {}
        }
    }
}
