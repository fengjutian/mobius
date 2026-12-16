// The window behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// Records why a window needs another frame and wakes winit once.
    ///
    /// State-changing code calls this instead of coupling itself directly to
    /// `Window::request_redraw`. Repeated requests are coalesced on the
    /// window entry until the redraw callback takes them.
    pub(crate) fn invalidate_window(
        &mut self,
        window: &Window,
        invalidation: app_invalidation::Invalidation,
    ) {
        if let Some(entry) = self
            .windows
            .iter_mut()
            .find(|entry| entry.id == window.id())
        {
            entry.invalidation.request(invalidation);
        }
        window.request_redraw();
    }

    /// The handle of the window, as Windows knows it.
    ///
    /// The dialog of the system needs it to know which window it belongs to.
    #[cfg(windows)]
    pub(crate) fn window_handle(&self) -> Option<isize> {
        use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let window = self.window.as_ref()?;
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }

    /// The handle of the window, as Windows knows it.
    ///
    /// There is no such handle on the other systems.
    #[cfg(not(windows))]
    pub(crate) fn window_handle(&self) -> Option<isize> {
        None
    }

    /// Puts a window in front.
    ///
    /// The window that was in front puts its state aside, and the one that
    /// comes to the front takes the state of the application. Everything the
    /// application does afterwards is about that window: its documents, its
    /// layout, and the renderer it is drawn with.
    pub(crate) fn bring_the_window_to_the_front(&mut self, index: usize) {
        if self.front_window == Some(index) {
            return;
        }
        if let Some(previous) = self.front_window {
            let mut state = std::mem::take(&mut self.windows[previous].state);
            self.swap_the_window_state(&mut state);
            self.windows[previous].state = state;
            self.windows[previous].renderer = self.renderer.take();
        }
        // The window that comes to the front takes the state of the
        // application, and its own place is emptied: the state of the window
        // in front is the state of the application.
        let mut state = std::mem::take(&mut self.windows[index].state);
        self.swap_the_window_state(&mut state);
        self.windows[index].state = WindowState::default();
        self.renderer = self.windows[index].renderer.take();
        self.window = self.windows[index].handle.clone();
        self.front_window = Some(index);
        // A window that comes to the front may have lost its device while it
        // was in the back: the renderer of that window is rebuilt now, so
        // that the person does not look at a window that draws nothing.
        if self.renderer_of_the_front_window_is_lost() {
            self.rebuild_the_renderer();
        }
    }

    /// Whether the renderer of the window in front lost its device.
    pub(crate) fn renderer_of_the_front_window_is_lost(&self) -> bool {
        self.renderer
            .as_ref()
            .is_some_and(mobius_render::Renderer::device_is_lost)
    }

    /// What the document on screen looks like now.
    ///
    /// The text is hashed instead of being kept: two snapshots are compared,
    /// not read.
    pub(crate) fn the_snapshot_of_the_front_document(&self) -> fault::Snapshot {
        let tab = front_tab(&self.groups);
        let pane = &self.panes[tab];
        let path = pane
            .document
            .as_ref()
            .map(|document| document.path().to_path_buf());
        fault::Snapshot::of(&pane.editor.text(), path, pane.is_dirty())
    }

    /// Puts the work that was not saved into the document that is on screen.
    ///
    /// The red line is about that work, and there has to be some for the
    /// question to mean anything: a device that is lost may not take the
    /// unsaved text of the person with it.
    ///
    /// The text goes in through the editor's own way of writing text into a
    /// document — the same road a keystroke takes.
    pub(crate) fn put_the_unsaved_work_in(&mut self) {
        let tab = front_tab(&self.groups);
        let pane = &mut self.panes[tab];
        let end = TextOffset(pane.editor.text().len());
        pane.editor.set_carets(&[end]);
        let marker = format!("\n{}", fault::MARKER);
        if let Err(error) = pane.editor.insert(&marker) {
            tracing::error!("the marker of the fault did not go into the document: {error}");
        }
    }

    /// Sets the fault off: the device of the window in front is destroyed.
    ///
    /// The fault is the one the red line of the roadmap is about: a device
    /// that is lost **on purpose**. The device is really destroyed — not
    /// flagged, not simulated — so the editor's own path is the one that is
    /// measured: the callback of the device writes the reason down, the
    /// window notices, and another device is made.
    pub(crate) fn fire_the_device_loss_fault(&mut self) {
        if !self.fault.should_fire() {
            return;
        }
        // There is no device to destroy without a renderer. The fault waits:
        // it goes off when the window has a device to lose.
        if self.renderer.is_none() {
            return;
        }
        self.put_the_unsaved_work_in();
        let snapshot = self.the_snapshot_of_the_front_document();
        self.fault.fired(snapshot);
        // The device is destroyed: not flagged, not simulated — destroyed.
        if let Some(renderer) = self.renderer.as_ref() {
            renderer.lose_the_device();
        }
        tracing::error!("the device of the window in front was destroyed on purpose");
    }

    /// The GPU of the process, made with the first window and shared after.
    ///
    /// One process has one device ([ADR-0012] §1): a second window shares the
    /// device, the queue and the ledger, and only its surface is its own. A
    /// device that was lost cannot be shared, so the context is made again
    /// after it is dropped.
    pub(crate) fn the_gpu_for(&mut self, window: &Arc<Window>) -> Result<Arc<GpuContext>> {
        if let Some(gpu) = &self.gpu {
            return Ok(gpu.clone());
        }
        let gpu = Arc::new(pollster::block_on(GpuContext::new(window.clone()))?);
        self.gpu = Some(gpu.clone());
        Ok(gpu)
    }

    /// Makes a new renderer for the window in front, because the device of the
    /// old one was lost.
    ///
    /// The device is lost when the driver gives it up: a crash of the graphics
    /// driver, a switch of the graphics card, a laptop that changes its mind
    /// about which card to use. Everything on the device is gone then — the
    /// buffers, the textures, the pipelines — and there is nothing to do with
    /// the old renderer but let it go.
    ///
    /// **The work of the person is not on the device**: the text, the undo
    /// history and the files that were not saved live in the editor itself,
    /// so a device that is lost costs the window its pictures and nothing
    /// else.
    ///
    /// It says whether the window has to be drawn again.
    pub(crate) fn rebuild_the_renderer(&mut self) -> bool {
        let Some(window) = self.window.clone() else {
            // There is no window to draw on, so there is no device to make.
            // The fault is told anyway: a report that says nothing at all is
            // not a report.
            self.fault
                .write_the_report(self.the_snapshot_of_the_front_document(), "", false);
            return false;
        };
        let reason = self
            .renderer
            .as_ref()
            .and_then(mobius_render::Renderer::device_lost_reason)
            .unwrap_or_default();
        // The old renderer is let go first: everything on the device is gone,
        // and holding on to it holds on to a device that answers nothing.
        self.renderer = None;
        // The device is dropped too, and with it the context the other
        // windows were sharing: the next window to be drawn makes a new one.
        self.gpu = None;
        let gpu = match self.the_gpu_for(&window) {
            Ok(gpu) => gpu,
            Err(error) => {
                self.status = Some(format!("显卡设备丢了，重新建不好：{error}"));
                tracing::error!("the GPU device was lost and could not be rebuilt: {error}");
                let snapshot = self.the_snapshot_of_the_front_document();
                self.fault.write_the_report(snapshot, &reason, false);
                return false;
            }
        };
        match pollster::block_on(Renderer::new(gpu, window.clone())) {
            Ok(mut renderer) => {
                renderer.set_editor_font_family(
                    (!self.settings_state.font_family.is_empty())
                        .then_some(self.settings_state.font_family.as_str()),
                );
                // The gate of the AI is the scheduler of the new device: the
                // work of the completion and the index ask the device that is
                // there now, not the one that was lost.
                self.gpu_gate = gpu_gate::GpuGate::of(renderer.scheduler());
                self.inline.set_gate(self.gpu_gate.clone());
                self.renderer = Some(renderer);
                if let Some(entry) = self
                    .front_window
                    .and_then(|index| self.windows.get_mut(index))
                {
                    entry.title_bar_logo = None;
                }
                self.status = Some(if reason.is_empty() {
                    "显卡设备丢了，已经重新建好".to_owned()
                } else {
                    format!("显卡设备丢了，已经重新建好：{reason}")
                });
                tracing::error!("the GPU device was lost and was rebuilt: {reason}");
                // The fault that was put in on purpose is written down here:
                // the device came back, and this is how long it took.
                let snapshot = self.the_snapshot_of_the_front_document();
                self.fault.write_the_report(snapshot, &reason, true);
                true
            }
            Err(error) => {
                // The device could not be made again: the window has nothing
                // to draw with, and the person is told so rather than left
                // looking at a window that will never come back.
                self.status = Some(format!("显卡设备丢了，重新建不好：{error}"));
                tracing::error!("the GPU device was lost and could not be rebuilt: {error}");
                let snapshot = self.the_snapshot_of_the_front_document();
                self.fault.write_the_report(snapshot, &reason, false);
                false
            }
        }
    }

    /// Asks every window to be drawn again.
    pub(crate) fn ask_the_windows_to_be_drawn(&mut self) {
        for entry in &mut self.windows {
            entry
                .invalidation
                .request(app_invalidation::Invalidation::Paint);
            if let Some(handle) = entry.handle.as_ref() {
                handle.request_redraw();
            }
        }
    }

    /// Closes one window.
    ///
    /// The other windows stay: the person may have several windows open at
    /// the same time. The application only stops when the last window goes.
    pub(crate) fn close_the_window(&mut self, index: usize, event_loop: &ActiveEventLoop) {
        self.windows.remove(index);
        if self.windows.is_empty() {
            // The extensions are stopped before the window goes: one of them
            // may have a process of its own, and the host that runs it is the
            // only one that can let go of it.
            self.stop_the_extension_host();
            event_loop.exit();
            return;
        }
        // The state of the window that goes is thrown away, and another
        // window comes to the front.
        self.front_window = None;
        self.renderer = None;
        self.window = None;
        let next = if index == 0 { 0 } else { index - 1 };
        self.bring_the_window_to_the_front(next);
        self.ask_the_windows_to_be_drawn();
    }

    /// Makes a window and puts it in the table of the windows.
    pub(crate) fn create_window(&mut self, event_loop: &ActiveEventLoop) -> Result<()> {
        let icon = winit::window::Icon::from_rgba(
            include_bytes!("../../../../assets/logo.rgba").to_vec(),
            64,
            64,
        )
        .ok();
        #[cfg(windows)]
        let taskbar_icon = icon.clone();
        let attributes = WindowAttributes::default()
            .with_title(WINDOW_TITLE)
            .with_window_icon(icon)
            .with_inner_size(LogicalSize::new(1280.0, 800.0))
            .with_fullscreen(
                self.layout_state
                    .fullscreen
                    .then_some(Fullscreen::Borderless(None)),
            )
            .with_min_inner_size(LogicalSize::new(640.0, 480.0))
            // The window is made out of sight and is shown when it has a
            // picture. The GPU takes a moment to start, and a window that is
            // on the screen before that shows nothing but the white of a
            // place that was never filled in. That white is the first thing
            // a person sees when the editor starts, and it is the longest
            // part of the wait: the window is on the screen for as long as
            // the GPU is busy.
            .with_visible(false);
        #[cfg(windows)]
        let attributes = {
            use winit::platform::windows::WindowAttributesExtWindows;
            attributes
                .with_taskbar_icon(taskbar_icon)
                // The application menu below is also the title bar, as it is
                // in VS Code. Keeping the native frame would add a second row.
                .with_decorations(false)
                .with_undecorated_shadow(true)
        };
        let window = Arc::new(
            event_loop
                .create_window(attributes)
                .context("failed to create a window")?,
        );
        let gpu = self
            .the_gpu_for(&window)
            .context("failed to initialize wgpu")?;
        let mut renderer = pollster::block_on(Renderer::new(gpu, window.clone()))
            .context("failed to initialize wgpu")?;
        renderer.set_editor_font_family(
            (!self.settings_state.font_family.is_empty())
                .then_some(self.settings_state.font_family.as_str()),
        );
        window.set_ime_allowed(true);
        window.set_ime_purpose(ImePurpose::Normal);

        self.session_state.window_made_at = Some(Instant::now());
        // The window joins the table of the windows. The first one takes the
        // state the application already has; the others start empty.
        let index = self.windows.len();
        self.windows.push(WindowEntry {
            #[cfg(windows)]
            accessibility: Some(self.new_accessibility_adapter(event_loop, &window)),
            id: window.id(),
            handle: Some(window.clone()),
            renderer: Some(renderer),
            title_bar_logo: None,
            invalidation: app_invalidation::PendingInvalidation::default(),
            state: WindowState::default(),
        });
        if self.front_window.is_none() {
            self.window = Some(window.clone());
            self.renderer = self.windows[index].renderer.take();
            // The gate of the AI is the scheduler of the device of the window
            // that is in front.
            if let Some(renderer) = self.renderer.as_ref() {
                self.gpu_gate = gpu_gate::GpuGate::of(renderer.scheduler());
                self.inline.set_gate(self.gpu_gate.clone());
            }
            self.front_window = Some(index);
        } else {
            self.bring_the_window_to_the_front(index);
        }
        // The window that opened is written down when the person allows it.
        self.settings_state.telemetry.record_usage("window.opened");

        // The window is painted while it is out of sight, and it is shown
        // when the painting is done. A window that is on the screen before
        // it has a picture shows the white of a place that was never
        // filled in, and that white is the first thing a person sees when
        // the editor starts.
        fill_the_window_with_the_color_of_the_editor(
            &window,
            self.theme.palette.window.editor_background,
        );
        window.set_visible(true);
        self.invalidate_window(&window, app_invalidation::Invalidation::Layout);
        Ok(())
    }
}
