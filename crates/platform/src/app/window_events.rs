// The events of the window.
//
// Every event is handled in a method of its own, so that the big match of the
// window events reads like a list of the things that can happen.

use super::*;
use crate::app_modal::Keyboard;
use winit::dpi::PhysicalPosition;
use winit::event::{KeyEvent, Modifiers};

impl NativeApplication {
    fn sync_command_palette_overlay(&mut self, window: &Window) {
        let id = ui_runtime::UiOverlayId::COMMAND_PALETTE;
        let bounds = self.search_state.palette.as_ref().map(|palette| {
            let size = self.window_size(window.scale_factor());
            palette.panel_bounds(Rect::new(0.0, 0.0, size.width, size.height))
        });
        if let Some(bounds) = bounds {
            let bounds = [
                bounds.origin.x,
                bounds.origin.y,
                bounds.size.width,
                bounds.size.height,
            ];
            if !self.ui.overlays.update_bounds(&id, bounds) {
                let mut overlay = mobius_ui::overlay::Overlay::new(
                    id,
                    mobius_ui::overlay::OverlayKind::Modal,
                    bounds,
                );
                overlay.dismiss = mobius_ui::overlay::DismissPolicy::TRANSIENT;
                self.ui.overlays.open(overlay);
            }
        } else {
            self.ui.overlays.close(&id);
        }
    }

    fn command_palette_route_is_internal(route: &ui_runtime::UiRoute) -> bool {
        route.overlay_events.iter().any(|event| {
            matches!(event, mobius_ui::overlay::OverlayEvent::Routed(id)
                if *id == ui_runtime::UiOverlayId::COMMAND_PALETTE)
        })
    }

    fn apply_command_palette_overlay_close(&mut self, route: &ui_runtime::UiRoute) -> bool {
        let closed = route.overlay_events.iter().any(|event| {
            matches!(event, mobius_ui::overlay::OverlayEvent::Closed(id)
                if *id == ui_runtime::UiOverlayId::COMMAND_PALETTE)
        });
        if closed {
            self.search_state.palette = None;
            self.restore_focus_from_control();
            self.status = Some("关闭了命令面板".to_owned());
        }
        closed
    }

    fn sync_context_menu_overlays(&mut self, window: &Window) {
        let size = self.window_size(window.scale_factor());
        let viewport = Rect::new(0.0, 0.0, size.width, size.height);
        let menus = [
            (
                ui_runtime::UiOverlayId::EXPLORER_MENU,
                self.explorer_state
                    .explorer_menu
                    .as_ref()
                    .map(|menu| menu.bounds(viewport)),
            ),
            (
                ui_runtime::UiOverlayId::EDITOR_MENU,
                self.panels_state
                    .editor_menu
                    .as_ref()
                    .map(|menu| menu.bounds(viewport)),
            ),
            (
                ui_runtime::UiOverlayId::TAB_MENU,
                self.tabs_state
                    .tab_menu
                    .as_ref()
                    .map(|menu| menu.bounds(viewport)),
            ),
        ];
        for (id, bounds) in menus {
            if let Some(bounds) = bounds {
                let bounds = [
                    bounds.origin.x,
                    bounds.origin.y,
                    bounds.size.width,
                    bounds.size.height,
                ];
                if !self.ui.overlays.update_bounds(&id, bounds) {
                    self.ui.overlays.open(mobius_ui::overlay::Overlay::new(
                        id,
                        mobius_ui::overlay::OverlayKind::Menu,
                        bounds,
                    ));
                }
            } else {
                self.ui.overlays.close(&id);
            }
        }
    }

    fn sync_app_menu_overlay(&mut self, window: &Window) {
        let id = ui_runtime::UiOverlayId::APP_MENU;
        let Some(menu) = self.tabs_state.app_menu.as_ref() else {
            self.ui.overlays.close(&id);
            return;
        };
        let size = self.window_size(window.scale_factor());
        let viewport = Rect::new(0.0, 0.0, size.width, size.height);
        let bar = self.window_layout(size).menu_bar;
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        let bounds = menu_bar::menu_rect(bar, menu, viewport, &mut measurer);
        let bounds = [
            bounds.origin.x,
            bounds.origin.y,
            bounds.size.width,
            bounds.size.height,
        ];
        if !self.ui.overlays.update_bounds(&id, bounds) {
            self.ui.overlays.open(mobius_ui::overlay::Overlay::new(
                id,
                mobius_ui::overlay::OverlayKind::Menu,
                bounds,
            ));
        }
    }

    fn context_menu_route_is_internal(route: &ui_runtime::UiRoute) -> bool {
        route.overlay_events.iter().any(|event| {
            matches!(event, mobius_ui::overlay::OverlayEvent::Routed(id)
                if [
                    ui_runtime::UiOverlayId::EXPLORER_MENU,
                    ui_runtime::UiOverlayId::EDITOR_MENU,
                    ui_runtime::UiOverlayId::TAB_MENU,
                    ui_runtime::UiOverlayId::APP_MENU,
                ].contains(id))
        })
    }

    fn apply_context_menu_overlay_close(&mut self, route: &ui_runtime::UiRoute) -> bool {
        let mut closed = false;
        for event in &route.overlay_events {
            let mobius_ui::overlay::OverlayEvent::Closed(id) = event else {
                continue;
            };
            if *id == ui_runtime::UiOverlayId::EXPLORER_MENU {
                self.explorer_state.explorer_menu = None;
                closed = true;
            } else if *id == ui_runtime::UiOverlayId::EDITOR_MENU {
                self.panels_state.editor_menu = None;
                closed = true;
            } else if *id == ui_runtime::UiOverlayId::TAB_MENU {
                self.tabs_state.tab_menu = None;
                closed = true;
            } else if *id == ui_runtime::UiOverlayId::APP_MENU {
                self.tabs_state.app_menu = None;
                closed = true;
            }
        }
        closed
    }

    fn app_menu_route_returns_to_title_bar(
        &self,
        route: &ui_runtime::UiRoute,
        window: &Window,
    ) -> bool {
        let app_menu_closed = route.overlay_events.iter().any(|event| {
            matches!(event, mobius_ui::overlay::OverlayEvent::Closed(id)
                if *id == ui_runtime::UiOverlayId::APP_MENU)
        });
        app_menu_closed
            && self.cursor.is_some_and(|point| {
                self.window_layout(self.window_size(window.scale_factor()))
                    .menu_bar
                    .contains(point)
            })
    }
    /// The window is asked to close.
    pub(crate) fn on_the_window_is_closed(
        &mut self,
        window: &Window,
        index: usize,
        event_loop: &ActiveEventLoop,
    ) {
        // A window that has files with changes in it asks first:
        // closing the window must not throw the work of the person
        // away without giving them a chance to keep it.
        self.sync_dirty_flags();
        if let Some(tab) = self.the_first_dirty_tab() {
            self.tabs_state.closing_the_window = true;
            self.panels_state.prompt = Some(Prompt::CloseDirty { tab });
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return;
        }
        // The shape of the window, and the place the person was
        // reading, are written one last time: the caret moves without
        // a change of the layout, so this is the moment it is known.
        self.save_session();
        // The window goes; the other windows stay.
        self.close_the_window(index, event_loop);
    }

    /// The window has another size: the surface is given it.
    pub(crate) fn on_the_window_is_resized(&mut self, window: &Window) {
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
        self.invalidate_window(window, app_invalidation::Invalidation::Layout);
    }

    /// The monitor has another scale: the window has a new size in physical pixels.
    pub(crate) fn on_the_scale_of_the_monitor_changed(&mut self, window: &Window) {
        // The scale of the monitor changed: the window has a new size
        // in physical pixels, and the surface has to be given it, or
        // the window keeps showing a picture of the old size. The
        // size of the text stays the size the person chose.
        let size = window.inner_size();
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.resize(size);
        }
        self.invalidate_window(window, app_invalidation::Invalidation::Layout);
    }

    /// The input method says something: the text is composed, committed or let go.
    pub(crate) fn on_the_ime(&mut self, window: &Window, ime: Ime) {
        self.caret_blink_epoch = std::time::Instant::now();
        if self.handle_ime(ime) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
    }

    pub(crate) fn handle_ime(&mut self, ime: Ime) -> bool {
        if self.language_state.document_preview.is_some() {
            return false;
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
                let before = self.panes[front_tab(&self.groups)]
                    .editor
                    .buffer()
                    .version();
                if let Some(find) = self.find.as_mut() {
                    find.type_text(&self.panes[front_tab(&self.groups)].editor, &text);
                } else if self.agent_state.agent_panel_open && self.agent_state.agent_input_focused
                {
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
                } else if self.console_receives_input()
                    && let Some(mut console) = self.debug_state.console.take()
                {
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
        true
    }

    /// The keys that are held down have changed.
    pub(crate) fn on_the_modifiers_changed(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers.state();
        // A box of text is over when the keys that made it are let
        // go: what is left is a plain selection on every line.
        if !(self.modifiers.control_key() && self.modifiers.shift_key() && self.modifiers.alt_key())
        {
            self.end_the_column_selection();
        }
    }

    /// The mouse moved: the cursor is remembered and the panel under it is found.
    pub(crate) fn on_the_cursor_moved(&mut self, window: &Window, position: PhysicalPosition<f64>) {
        let scale_factor = window.scale_factor();
        let point = Point {
            x: position.x as f32 / scale_factor as f32,
            y: position.y as f32 / scale_factor as f32,
        };
        self.cursor = Some(point);
        self.ui.route(&ui_event::UiEvent::PointerMoved {
            position: [point.x, point.y],
        });
        let size = self.window_size(scale_factor);
        #[cfg(windows)]
        if !window.is_maximized()
            && let Some(direction) = Self::window_resize_direction(point, size)
        {
            window.set_cursor(match direction {
                ResizeDirection::East | ResizeDirection::West => CursorIcon::EwResize,
                ResizeDirection::North | ResizeDirection::South => CursorIcon::NsResize,
                ResizeDirection::NorthEast | ResizeDirection::SouthWest => CursorIcon::NeswResize,
                ResizeDirection::NorthWest | ResizeDirection::SouthEast => CursorIcon::NwseResize,
            });
            return;
        }
        if let Some(area) = self.document_preview_area(size)
            && let Some(preview) = &mut self.language_state.document_preview
        {
            preview.drag(
                Point {
                    x: point.x - area.origin.x,
                    y: point.y - area.origin.y,
                },
                area.size,
            );
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return;
        }
        let edge = self.layout_state.resizing_panel.or_else(|| {
            if self.a_modal_is_open() {
                return None;
            }
            panel_edge_at(&self.window_layout(self.window_size(scale_factor)), point)
        });
        window.set_cursor(match edge {
            Some(PanelEdge::Sidebar | PanelEdge::Agent | PanelEdge::Split(_, Axis::Side)) => {
                CursorIcon::EwResize
            }
            Some(PanelEdge::Bottom | PanelEdge::Split(_, Axis::Stacked)) => CursorIcon::NsResize,
            None => CursorIcon::Default,
        });
        self.drag_body(scale_factor);
        let layout = self.window_layout(self.window_size(scale_factor));
        self.remember_the_drop_target(layout.sidebar_content());
        // The hover comes by itself: the pointer that rests on the text
        // brings the tip of the thing it is on. The window wakes up every
        // hundred milliseconds anyway, and that is when the question is
        // asked.
        self.remember_where_the_pointer_rests(point, size);
        self.invalidate_window(window, app_invalidation::Invalidation::Layout);
    }

    /// The pointer went out of the window.
    ///
    /// The tip of the thing the pointer was on goes away with it: a tip
    /// that stays on the screen after the pointer has left says that the
    /// pointer is still there.
    pub(crate) fn on_the_cursor_left(&mut self, window: &Window) {
        self.cursor = None;
        self.ui.tooltip.close();
        self.invalidate_window(window, app_invalidation::Invalidation::Layout);
    }

    /// Remembers where the pointer rests, and for how long.
    ///
    /// The hover is asked for when the pointer has not moved for a moment:
    /// the person is looking at something, and the tip of it is wanted.
    fn remember_where_the_pointer_rests(&mut self, point: Point, size: Size) {
        match self.the_place_under_the_pointer(point, size) {
            Some((offset, local)) => {
                // The pointer is at the same place as before: the moment it
                // stopped there is the one that was remembered.
                let same = self
                    .language_state
                    .hover_resting_at
                    .is_some_and(|(_, old, _)| old == offset);
                if !same {
                    self.language_state.hover_resting_at = Some((Instant::now(), offset, local));
                }
            }
            None => {
                // The pointer is off the text: there is nothing to ask about.
                self.language_state.hover_resting_at = None;
                self.language_state.hover_asked_at = None;
                if self.language_state.hover_point.is_some() {
                    self.language_state.hover = None;
                    self.language_state.hover_point = None;
                }
            }
        }
    }

    pub(crate) fn editor_carets_hidden(&self) -> bool {
        self.window_focused
            && self.the_keyboard() == Keyboard::Text
            && self.input.preedit().is_empty()
            && self.caret_blink_epoch.elapsed().as_millis() % 1000 >= 500
    }

    /// Whether the caret in the AI composer is in the visible half of its cycle.
    pub(crate) fn agent_caret_visible(&self) -> bool {
        self.window_focused
            && self.agent_state.agent_panel_open
            && self.agent_state.agent_input_focused
            && self.the_keyboard() == Keyboard::AgentInput
            && self.caret_blink_epoch.elapsed().as_millis() % 1000 < 500
    }

    /// The window came to the front, or it went away.
    pub(crate) fn on_the_window_is_focused(&mut self, window: &Window, focused: bool) {
        self.window_focused = focused;
        self.caret_blink_epoch = std::time::Instant::now();
        if !focused {
            self.ui.route(&ui_event::UiEvent::FocusLost);
            self.layout_state.resizing_panel = None;
            self.layout_state.minimap_drag = None;
            self.tabs_state.tab_drag = None;
            self.explorer_state.explorer_drag = None;
            self.panes[front_tab(&self.groups)].view.release();
            // The window is not in front any more: the work that is
            // not on the screen is written to disk, when that is how
            // the person asked for it to be written.
            if self.settings_state.auto_save_mode == auto_save::Mode::OnWindowChange {
                self.save_the_dirty_ones("status.window_focus_lost");
            }
        }
        self.invalidate_window(window, app_invalidation::Invalidation::Paint);
    }

    /// The window is covered by other windows.
    pub(crate) fn on_the_window_is_covered(&mut self, window: &Window, occluded: bool) {
        // The window is covered by other windows: the system does not
        // draw it, and what it shows is the picture of the last time
        // it was in front — or nothing at all, when the frames of
        // that time were thrown away as well. When the window is in
        // front again, it is drawn again.
        if !occluded {
            self.invalidate_window(window, app_invalidation::Invalidation::Paint);
        }
    }

    /// A button of the mouse was pressed or let go.
    pub(crate) fn on_the_mouse(
        &mut self,
        window: &Window,
        window_index: usize,
        event_loop: &ActiveEventLoop,
        state: ElementState,
        button: MouseButton,
    ) {
        self.sync_command_palette_overlay(window);
        self.sync_context_menu_overlays(window);
        self.sync_app_menu_overlay(window);
        if state == ElementState::Released
            && let Some(point) = self.cursor
        {
            let button = match button {
                MouseButton::Left => ui_event::PointerButton::Primary,
                MouseButton::Right => ui_event::PointerButton::Secondary,
                MouseButton::Middle => ui_event::PointerButton::Middle,
                MouseButton::Back => ui_event::PointerButton::Other(4),
                MouseButton::Forward => ui_event::PointerButton::Other(5),
                MouseButton::Other(value) => ui_event::PointerButton::Other(value),
            };
            let route = self.ui.route(&ui_event::UiEvent::PointerUp {
                position: [point.x, point.y],
                button,
            });
            self.apply_command_palette_overlay_close(&route);
            self.apply_context_menu_overlay_close(&route);
            if route.consumed {
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return;
            }
        }
        if state == ElementState::Pressed
            && let Some(point) = self.cursor
        {
            let button = match button {
                MouseButton::Left => ui_event::PointerButton::Primary,
                MouseButton::Right => ui_event::PointerButton::Secondary,
                MouseButton::Middle => ui_event::PointerButton::Middle,
                MouseButton::Back => ui_event::PointerButton::Other(4),
                MouseButton::Forward => ui_event::PointerButton::Other(5),
                MouseButton::Other(value) => ui_event::PointerButton::Other(value),
            };
            let route = self.ui.route(&ui_event::UiEvent::PointerDown {
                position: [point.x, point.y],
                button,
            });
            self.apply_command_palette_overlay_close(&route);
            self.apply_context_menu_overlay_close(&route);
            let return_to_title_bar = self.app_menu_route_returns_to_title_bar(&route, window);
            if route.consumed
                && !Self::command_palette_route_is_internal(&route)
                && !Self::context_menu_route_is_internal(&route)
                && !return_to_title_bar
            {
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return;
            }
        }
        if state == ElementState::Pressed {
            self.caret_blink_epoch = std::time::Instant::now();
            self.cancel_pending_git_overlay();
        }
        if button == MouseButton::Left && state == ElementState::Released {
            if let Some(drag) = self.layout_state.minimap_drag.as_mut() {
                drag.following = false;
            }
        }
        let size = self.window_size(window.scale_factor());
        if let Some(area) = self.document_preview_area(size) {
            if button == MouseButton::Left && state == ElementState::Released {
                if let Some(preview) = &mut self.language_state.document_preview {
                    preview.release();
                }
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return;
            }
            if let Some(point) = self.cursor.filter(|point| area.contains(*point)) {
                if button == MouseButton::Left
                    && let Some(preview) = &mut self.language_state.document_preview
                {
                    let local = Point {
                        x: point.x - area.origin.x,
                        y: point.y - area.origin.y,
                    };
                    if document_preview::Preview::close_hit(local, area.size) {
                        self.close_the_document_preview();
                    } else {
                        preview.press(local, area.size);
                    }
                    self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                }
                return;
            }
            if state == ElementState::Pressed {
                // The switch between the source and the preview is on the row
                // above the text, and that row is not covered by the preview.
                // A click on it switches the view; it is not a click that
                // leaves the preview behind.
                let on_the_switch = self
                    .cursor
                    .zip(self.document_toggle_area(size))
                    .is_some_and(|(point, switch)| switch.contains(point));
                if !on_the_switch {
                    self.close_the_document_preview();
                }
            }
        }
        if button == MouseButton::Left {
            let scale_factor = window.scale_factor();
            match state {
                ElementState::Pressed => {
                    let size = self.window_size(scale_factor);
                    #[cfg(windows)]
                    if !window.is_maximized()
                        && let Some(direction) = self
                            .cursor
                            .and_then(|point| Self::window_resize_direction(point, size))
                    {
                        let _ = window.drag_resize_window(direction);
                        return;
                    }
                    let layout = self.window_layout(size);
                    let hit = self
                        .cursor
                        .and_then(|cursor| {
                            let renderer = self.renderer.as_mut()?;
                            Some(menu_bar::title_bar_hit(
                                layout.menu_bar,
                                cursor,
                                &mut RendererMeasurer::new(renderer, TextFamily::SansSerif),
                            ))
                        })
                        .flatten();
                    match hit {
                        Some(menu_bar::TitleBarHit::Menu(index)) => self.open_app_menu(index),
                        Some(menu_bar::TitleBarHit::CommandCenter) => self.open_quick_open(),
                        Some(menu_bar::TitleBarHit::Layout) => {
                            if let Some(index) =
                                menu_bar::MENUS.iter().position(|menu| menu.title == "View")
                            {
                                self.open_app_menu(index);
                            }
                        }
                        Some(menu_bar::TitleBarHit::LayoutCommand(command)) => {
                            self.dispatch_action(
                                app_action::Action::command(command),
                                app_action::DispatchContext::new(app_action::DispatchSource::Menu),
                            );
                        }
                        Some(menu_bar::TitleBarHit::Drag) => {
                            let _ = window.drag_window();
                        }
                        Some(menu_bar::TitleBarHit::Minimize) => window.set_minimized(true),
                        Some(menu_bar::TitleBarHit::Maximize) => {
                            window.set_maximized(!window.is_maximized())
                        }
                        Some(menu_bar::TitleBarHit::Close) => {
                            self.on_the_window_is_closed(window, window_index, event_loop)
                        }
                        None => self.press_body(scale_factor),
                    }
                }
                ElementState::Released => {
                    if let Some(edge) = self.layout_state.resizing_panel.take() {
                        if matches!(edge, PanelEdge::Bottom) {
                            self.save_bottom_panel();
                        }
                        self.save_session();
                    }
                    // The pull of the box of text is over: the box stays, the
                    // pull does not.
                    self.panes[front_tab(&self.groups)].column_drag = false;
                    self.finish_tab_drag(scale_factor);
                    let layout = self.window_layout(self.window_size(scale_factor));
                    self.finish_explorer_drag(layout.sidebar_content());
                    self.panes[front_tab(&self.groups)].view.release();
                }
            }
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        } else if button == MouseButton::Middle && state == ElementState::Pressed {
            // The middle button pastes what is in the clipboard where the
            // pointer is, the way it does in VS Code on the machines that
            // have a middle button.
            if let Some(cursor) = self.cursor {
                self.paste_at_the_pointer(cursor, size);
            }
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        } else if button == MouseButton::Right && state == ElementState::Pressed {
            // The menu of the bar gives up its place: two menus at
            // once would have the person looking at the wrong one.
            self.tabs_state.app_menu = None;
            if !self.press_tab_context_menu(window.scale_factor()) {
                self.press_explorer_context_menu(window.scale_factor());
                // The tree of the files has a menu of its own; where it did
                // not open one, the text of the document has one, the way it
                // has in VS Code.
                if self.explorer_state.explorer_menu.is_none() {
                    self.press_editor_context_menu(size);
                }
            }
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
    }

    #[cfg(windows)]
    fn window_resize_direction(point: Point, size: Size) -> Option<ResizeDirection> {
        const EDGE: f32 = 5.0;
        let left = point.x < EDGE;
        let right = point.x >= size.width - EDGE;
        let top = point.y < EDGE;
        let bottom = point.y >= size.height - EDGE;
        match (left, right, top, bottom) {
            (true, _, true, _) => Some(ResizeDirection::NorthWest),
            (_, true, true, _) => Some(ResizeDirection::NorthEast),
            (true, _, _, true) => Some(ResizeDirection::SouthWest),
            (_, true, _, true) => Some(ResizeDirection::SouthEast),
            (true, _, _, _) => Some(ResizeDirection::West),
            (_, true, _, _) => Some(ResizeDirection::East),
            (_, _, true, _) => Some(ResizeDirection::North),
            (_, _, _, true) => Some(ResizeDirection::South),
            _ => None,
        }
    }

    /// The wheel of the mouse turned.
    pub(crate) fn on_the_wheel(&mut self, window: &Window, delta: MouseScrollDelta) {
        let size = self.window_size(window.scale_factor());
        // Ctrl with the wheel makes the text bigger or smaller, the way it
        // does in VS Code. It does it over the text of the document: over
        // the panels the wheel scrolls them, as it always did.
        if self.modifiers.control_key()
            && let Some(point) = self.cursor
        {
            let layout = self.window_layout(size);
            let over_the_text = layout
                .columns
                .iter()
                .any(|place| place.body.contains(point));
            if over_the_text {
                let up = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y < 0.0,
                    MouseScrollDelta::PixelDelta(pixels) => pixels.y < 0.0,
                };
                let zoom = if up {
                    self.settings_state.user_zoom.bigger()
                } else {
                    self.settings_state.user_zoom.smaller()
                };
                self.set_zoom(zoom);
                self.say_the_size();
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return;
            }
        }
        let panel = self.window_layout(size).agent_panel;
        if panel.size.width > 0.0 && self.cursor.is_some_and(|point| panel.contains(point)) {
            let pixels = match delta {
                MouseScrollDelta::LineDelta(_, y) => y * 60.0,
                MouseScrollDelta::PixelDelta(pixels) => (pixels.y / window.scale_factor()) as f32,
            };
            let limit = self.agent_state.agent_scroll_limit.get();
            let offset =
                (self.agent_state.agent_scroll.get().unwrap_or(limit) - pixels).clamp(0.0, limit);
            self.agent_state
                .agent_scroll
                .set((offset < limit).then_some(offset));
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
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
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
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
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return;
        }
        if self.layout_state.sidebar.section == Section::Builtin(Activity::Files)
            && let Some(point) = self.cursor
            && let Some(count) = self.remote_row_count().or_else(|| {
                self.explorer_state
                    .tree
                    .as_ref()
                    .map(|tree| tree.nodes().len())
            })
        {
            let area = self
                .window_layout(self.window_size(window.scale_factor()))
                .sidebar_content();
            if area.size.width > 0.0 && area.contains(point) {
                let remote = self.remote_row_count().is_some();
                let (height, scroll) = if remote {
                    (
                        (area.size.height - 2.0 * sidebar::ROW_HEIGHT).max(0.0),
                        &mut self.git_state.remote.scroll,
                    )
                } else {
                    (area.size.height, &mut self.explorer_state.explorer_scroll)
                };
                let list = mobius_ui::list::ListViewport::new(count, height, sidebar::ROW_HEIGHT);
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => (lines * 3.0).round() as isize,
                    MouseScrollDelta::PixelDelta(pixels) => {
                        (pixels.y / f64::from(sidebar::ROW_HEIGHT)).round() as isize
                    }
                };
                *scroll = list.scroll(*scroll, -lines);
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return;
            }
        }
        if self.visible_bottom_tab() == Some(BottomTab::Problems)
            && let Some(point) = self.cursor
        {
            let size = self.window_size(window.scale_factor());
            let area = bottom_panel::content(self.window_layout(size).bottom_panel);
            if area.size.height > 0.0 && area.contains(point) {
                let lines = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => (lines * 3.0).round() as isize,
                    MouseScrollDelta::PixelDelta(pixels) => {
                        (pixels.y / f64::from(sidebar::ROW_HEIGHT)).round() as isize
                    }
                };
                let visible = (area.size.height / sidebar::ROW_HEIGHT).floor() as usize;
                let maximum = self.diagnostic_rows().len().saturating_sub(visible.max(1));
                self.layout_state.problem_scroll = self
                    .layout_state
                    .problem_scroll
                    .min(maximum)
                    .saturating_add_signed(-lines)
                    .min(maximum);
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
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
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return;
        }
        let lines = self.vertical_wheel_lines(delta, window.scale_factor());
        if lines != 0.0 {
            let visible_lines = self.visible_lines(window.scale_factor());
            self.scroll_body_by_wheel(lines, visible_lines);
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
    }

    /// A key was pressed. The panel that is on top takes it; otherwise the text does.
    pub(crate) fn on_a_key(&mut self, window: &Window, event: KeyEvent) {
        self.sync_command_palette_overlay(window);
        self.sync_context_menu_overlays(window);
        self.sync_app_menu_overlay(window);
        if event.logical_key == Key::Named(NamedKey::Escape) {
            let route = self.ui.route(&ui_event::UiEvent::KeyDown {
                chord: mobius_ui::command::KeyChord::new(
                    mobius_ui::command::Key::Escape,
                    mobius_ui::command::Modifiers::default(),
                ),
                repeat: event.repeat,
            });
            self.apply_command_palette_overlay_close(&route);
            self.apply_context_menu_overlay_close(&route);
            if route.consumed {
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return;
            }
        }
        if event.state == ElementState::Pressed {
            self.caret_blink_epoch = std::time::Instant::now();
            self.cancel_pending_git_overlay();
            // The tip of the thing the pointer is on goes away when a key
            // is pressed: the person is doing something else now, and a
            // tip that stays on the screen is in the way of it.
            // VS Code does the same
            // (`vscode-main/src/vs/workbench/browser/parts/compositebarActions.ts:269-271`).
            let tip_was_there = self.ui.tooltip.tip().is_some() || self.ui.tooltip.is_waiting();
            self.ui.tooltip.close();
            if tip_was_there {
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            }
        }
        if self.the_key_goes_to_a_box(window, &event) {
            return;
        }
        if self.the_key_goes_to_a_panel(window, &event) {
            return;
        }
        if self.the_key_goes_to_a_part_of_the_window(window, &event) {
            return;
        }
        self.the_key_goes_to_the_text(window, event);
    }

    /// Whether a box that is over the window took the key.
    pub(crate) fn the_key_goes_to_a_box(&mut self, window: &Window, event: &KeyEvent) -> bool {
        if let Some(area) = self.document_preview_area(self.window_size(window.scale_factor())) {
            if self
                .command_of_the_key(&event.logical_key.as_ref())
                .as_deref()
                == Some("editor.documentPreview")
            {
                self.close_the_document_preview();
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return true;
            }
            if matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Escape)) {
                self.close_the_document_preview();
                self.invalidate_window(window, app_invalidation::Invalidation::Layout);
                return true;
            }
            let preview = self
                .language_state
                .document_preview
                .as_mut()
                .expect("preview area belongs to an open preview");
            let height = area.size.height;
            match event.logical_key.as_ref() {
                Key::Named(NamedKey::ArrowDown) => preview.scroll(1, height),
                Key::Named(NamedKey::ArrowUp) => preview.scroll(-1, height),
                Key::Named(NamedKey::PageDown) => preview.scroll(15, height),
                Key::Named(NamedKey::PageUp) => preview.scroll(-15, height),
                Key::Named(NamedKey::Home) => preview.scroll(isize::MIN, height),
                Key::Named(NamedKey::End) => preview.scroll(isize::MAX, height),
                _ => {}
            }
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.search_state.replace_review.is_some() {
            if !event.repeat {
                self.handle_replace_review(&event.logical_key.as_ref());
            }
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // A key is not a click: the clicks that were made in a row are
        // over, so that the next click is a first click again.
        self.clicks.forget();
        if self.handle_tab_menu_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.handle_explorer_menu_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The menu of the editor takes every key while it is open: the
        // arrows walk its items and Enter runs the one that is pointed at.
        if self.handle_editor_menu_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The menu of the bar takes every key while it is open.
        if self.handle_app_menu_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // While the window is asking a question, it takes every key.
        if self.handle_prompt_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The list of the messages takes every key while it is open.
        if self.handle_the_list_of_the_messages(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The comparison of the file on disk with the buffer takes
        // the escape key: the person is looking at the two versions,
        // and the escape key is how they say they have seen enough.
        if self.panels_state.compare.is_some()
            && matches!(event.logical_key.as_ref(), Key::Named(NamedKey::Escape))
        {
            self.panels_state.compare = None;
            self.status = Some("比较关掉了".to_owned());
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.handle_explorer_edit_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The box that filters the files of the tree takes every key
        // while it is open: a name that is written in it is not a
        // command of the editor.
        if self.handle_the_filter_of_the_tree(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The list that floats over the body takes every key while it is
        // open: the arrows walk it and Enter picks one of its things.
        if self.handle_list_box_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The boxes that change the folders of the workspace take every
        // key while they are open: a path that is typed into the
        // document is not a path.
        if self.handle_workspace_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The boxes that change the extensions take every key as well:
        // a path that is typed into the document is not a path, and an
        // extension that is picked out of the document is not one.
        if self.handle_extension_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The picker of the tasks takes every key while it is open.
        if self.handle_task_picker_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The picker of the terminal profiles takes every key while
        // it is open.
        if self.handle_profile_picker_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The panel that lists the commands takes every key while it
        // is open.
        false
    }

    /// Whether a panel of the window took the key.
    pub(crate) fn the_key_goes_to_a_panel(&mut self, window: &Window, event: &KeyEvent) -> bool {
        if self.handle_palette_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The developer panel takes every key while it is open.
        if self.handle_developer_key(&event.logical_key.as_ref(), window.scale_factor()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The page of a video takes Space and the arrows while it is in front.
        if self.handle_video_key(&event.logical_key.as_ref(), event.repeat) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The pages of the editor take every key while they are in
        // front, and Ctrl+, opens the settings.
        if self.handle_page_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The console of the debugger takes every key while it is
        // open: what is typed into it is not typed into the document.
        if self.handle_console_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The box that asks which configuration to run takes every
        // key while it is open.
        if self.handle_launch_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Ctrl+Shift+G opens the panel of the changes. While the
        // panel is open it takes every key.
        if self.handle_git_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Ctrl+Shift+F opens the panel that finds text in the files.
        // While the panel is open it takes every key.
        if self.handle_search_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.handle_quick_open_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Ctrl+T opens the panel that lists the symbols of the
        // project. While the panel is open it takes every key.
        if self.handle_symbol_panel_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Ctrl+F9 asks for the condition of the breakpoint on the
        // line of the caret. While the box is open it takes every
        // key.
        false
    }

    /// Whether one of the parts of the window took the key.
    pub(crate) fn the_key_goes_to_a_part_of_the_window(
        &mut self,
        window: &Window,
        event: &KeyEvent,
    ) -> bool {
        if self.handle_breakpoint_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Ctrl+Shift+E asks for an expression to be worked out. While
        // the box is open it takes every key.
        if self.handle_debug_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The box that asks for a command takes every key while it is
        // open. It is opened by the command (terminal.runCommand): the key
        // it had belongs to the panel of the output now.
        if self.handle_command_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Ctrl+` opens the terminal. While the terminal has the
        // focus, what is typed goes into it.
        if self.handle_terminal_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // Alt+Enter asks the server what it offers to do about the
        // place of the caret.
        if self.handle_action_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The activity bar takes the keyboard when the person says so.
        if self.handle_activity_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The tree of the Explorer takes the keys while it has them:
        // the arrows walk the rows, Enter opens them, Backspace goes to
        // the folder above.
        if self.handle_explorer_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The find bar has the keyboard while it is open. The paste of the
        // clipboard is a command of the editor, and the command would put the
        // text into the document behind the bar; the person meant to paste it
        // into the query they are writing.
        if self.the_find_bar_takes_the_key_first(&event.logical_key.as_ref())
            && self.handle_find_bar_key(&event.logical_key.as_ref(), event.text.as_deref())
        {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The key may be the key of a command of the editor. The
        // route does not know the commands one by one: it asks the
        // registry.
        let outcome = self.dispatch_the_command_of_the_key(&event.logical_key.as_ref());
        if outcome.handled {
            self.invalidate_window(window, outcome.invalidation);
            return true;
        }
        // Ctrl+Shift+B builds the project; Esc closes the output of
        // the task.
        if self.handle_task_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // A rename that waits for the user to say yes takes every
        // key: nothing may happen behind it that the user cannot
        // see.
        if self.handle_rename_preview_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // While the box that asks for the new name is open, the keys
        // go to it.
        if self.handle_rename_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The box that asks for the path to write to takes every key
        // while it is open: a path that is typed into the document is
        // not a path.
        if self.handle_save_as_box_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.handle_agent_input_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.handle_agent_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        if self.handle_find_key(&event.logical_key.as_ref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // While the filter of the problems panel has the keyboard, the
        // keys go to it.
        if self.handle_problem_filter_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // While the find bar is open, the keys go to the bar.
        if self.handle_find_bar_key(&event.logical_key.as_ref(), event.text.as_deref()) {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        // The list of completions and the request for one belong to
        // the language server.
        if self.handle_lsp_key(&event.logical_key.as_ref()) {
            self.tell_server_about_the_change();
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
            return true;
        }
        false
    }

    /// The key was not taken by a panel: the text of the document gets it.
    pub(crate) fn the_key_goes_to_the_text(&mut self, window: &Window, event: KeyEvent) {
        // A panel that is open takes the keyboard with it. What is typed
        // while the comparison of the file with the disk is on the screen
        // is not typed into the file behind it.
        if !self.the_text_may_receive_the_key() {
            return;
        }
        let scale_factor = window.scale_factor();
        // The layout is measured from the text on screen, so it has
        // to be current before the caret is moved.
        self.rebuild_layout(scale_factor);
        // A file that is too big for the editor to keep up with is
        // read-only: it can be read and searched in, but it is not
        // changed. The keys that move the caret still work.
        if self.the_front_file_is_read_only() && the_key_changes_the_text(&event.logical_key) {
            self.refuse_the_change_to_a_read_only_file();
            self.invalidate_window(window, app_invalidation::Invalidation::Paint);
            return;
        }
        if !matches!(
            event.logical_key.as_ref(),
            Key::Named(NamedKey::ArrowUp | NamedKey::ArrowDown)
        ) {
            self.panes[front_tab(&self.groups)]
                .view
                .reset_caret_positions();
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
            Key::Named(NamedKey::Backspace) => {
                self.panes[front_tab(&self.groups)].editor.backspace()
            }
            Key::Named(NamedKey::Delete) => {
                self.panes[front_tab(&self.groups)].editor.delete_forward()
            }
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
                // The enter key does what the language says it does: the
                // rules of the language decide whether the line grows, and
                // what is written on it.
                let indent = self.the_indentation_of_the_front_pane();
                let configuration = self.the_configuration_of_the_front_pane();
                let inserted = smart_edit::enter(
                    &mut self.panes[front_tab(&self.groups)].editor,
                    &indent,
                    configuration,
                );
                if let Ok(text) = &inserted {
                    typed = Some(text.clone());
                }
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
                // The language says which pairs close themselves.
                let configuration = self.the_configuration_of_the_front_pane();
                let editor = &mut self.panes[front_tab(&self.groups)].editor;
                // What typing the character does: it may go around the
                // selection, it may bring its pair with it, or it may
                // go in as it is.
                let outcome = smart_edit::type_text(editor, &text, configuration).map(|written| {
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
        self.keep_changed_editor_input_visible(scale_factor, previous_caret, previous_version);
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
        self.invalidate_window(window, app_invalidation::Invalidation::Layout);
    }

    /// The window is to be drawn again.
    pub(crate) fn on_the_redraw(&mut self, window: &Window, event_loop: &ActiveEventLoop) {
        if let Some(entry) = self
            .windows
            .iter_mut()
            .find(|entry| entry.id == window.id())
        {
            let _ = entry.invalidation.take();
        }
        let frame_started = Instant::now();
        self.pump_the_frame(window);
        let pump_us = frame_started.elapsed().as_micros() as u64;
        let scene_started = Instant::now();
        // The scene is built from the state of the editor: the state is
        // read there, before the renderer is borrowed.
        let Some((scene, scale_factor)) = self.the_scene_of_the_window(window) else {
            return;
        };
        // The renderer is borrowed once more: the scene is drawn now.
        let Some(renderer) = self.renderer.as_mut() else {
            return;
        };
        let scene_us = scene_started.elapsed().as_micros() as u64;
        let render_started = Instant::now();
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
        let total = frame_started.elapsed();
        if total >= std::time::Duration::from_millis(16) {
            tracing::debug!(
                target: "mobius_perf",
                pump_us,
                scene_us,
                render_us = render_started.elapsed().as_micros() as u64,
                total_us = total.as_micros() as u64,
                "slow redraw"
            );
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

    /// The picture of the window, as the renderer draws it.
    ///
    /// The state of the editor is read here, before the renderer is
    /// borrowed: the scene borrows the panes of the window, and the
    /// renderer measures the text of them.
    fn the_scene_of_the_window(&mut self, window: &Window) -> Option<(FrameScene, f64)> {
        self.upload_pending_images();
        // The status bar is read before the renderer is borrowed.
        let status = self.status_bar_text();
        // The lines of the developer panel are read before the
        // renderer is borrowed as well.
        let developer_lines = self
            .dev_state
            .developer
            .as_ref()
            .map(|_| self.developer_lines());
        // The output of the task is read before the renderer is
        // borrowed as well.
        let bottom_tab = self.visible_bottom_tab();
        let TheShapeOfTheWindow {
            scale_factor,
            layout,
            focus_bounds,
            sidebar_rows,
            problems,
            sidebar_title,
            sidebar_actions,
        } = self.the_shape_of_the_window(window, bottom_tab);
        // The title of the window says which file is on screen: two
        // editors open on the same machine are told apart by it.
        let title = self.window_title();
        if self.session_state.last_title.as_deref() != Some(title.as_str()) {
            window.set_title(&title);
            self.session_state.last_title = Some(title);
        }
        let ThePartsOfTheWindow {
            badges,
            extension_views,
            columns,
            completion_is_current,
            ghost,
        } = self.the_parts_of_the_window();
        let explorer_focus = focus_bounds.is_some() && self.the_keyboard() == Keyboard::Explorer;
        let search_caret_visible = self.search_caret_visible();
        let agent_caret_visible = self.agent_caret_visible();
        let editor_carets_hidden = self.editor_carets_hidden();
        // The tip of the thing the pointer is on. It is worked out before
        // the renderer is borrowed: the tip is a piece of state of the
        // window, and the words of it are measured by the renderer.
        let tip = self.the_tip_under_the_pointer(&layout, &badges, &extension_views);
        let viewport = Rect::new(0.0, 0.0, layout.size.width, layout.size.height);
        // The output of the task is read before the renderer is borrowed
        // as well. It is read here, after the tip: the tip is a piece of
        // state of the window, and the state of the window cannot be
        // borrowed and written at the same time.
        let task_panel = the_task_panel_of_the_window(&self.tasks_state, bottom_tab);
        // The panel of the debugger is read before the renderer is
        // borrowed as well.
        let debug_panel = the_debug_panel_of_the_window(&self.debug_state);
        let renderer = self.renderer.as_mut()?;
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            return None;
        }
        renderer.resize(size);
        let title_bar_logo = self.front_window.and_then(|index| {
            let entry = self.windows.get_mut(index)?;
            if entry
                .title_bar_logo
                .is_none_or(|id| !renderer.textures_mut().contains(id))
            {
                entry.title_bar_logo = renderer
                    .insert_image(64, 64, include_bytes!("../../../../assets/logo.rgba"))
                    .ok();
            }
            entry.title_bar_logo
        });
        let (prompt_text, conflict) = the_prompt_and_the_conflicts(&self.panels_state);
        // The title of the side bar is worked out before the scene is
        // built: the scene borrows the panes of the window.
        let mut scene = build_scene(
            renderer,
            scale_factor as f32,
            layout,
            &mut self.panes,
            &columns,
            &self.input,
            Chrome {
                title_bar_logo,
                cursor: self.cursor,
                document_preview: self.language_state.document_preview.as_mut(),
                theme: &self.theme.palette,
                replace_review: self.search_state.replace_review.as_ref(),
                bottom_tab,
                problems: &problems,
                problem_filter: &self.layout_state.problem_filter,
                focus_bounds,
                agent: &self.agent_state,
                explorer_focus,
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
                completion: self
                    .language_state
                    .completion
                    .as_ref()
                    .filter(|_| completion_is_current),
                ghost: ghost.as_deref(),
                hover: self.language_state.hover.as_deref(),
                hover_point: self.language_state.hover_point,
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
                command: self
                    .panels_state
                    .command_box
                    .as_ref()
                    .map(|box_| box_.field()),
                breakpoint_box: self
                    .debug_state
                    .breakpoint_box
                    .as_ref()
                    .map(|box_| box_.field()),
                expression: self
                    .debug_state
                    .debug_expression
                    .as_ref()
                    .map(|box_| box_.field()),
                add_folder: self.panels_state.add_folder_box.as_ref(),
                save_as: self.panels_state.save_as_box.as_ref(),
                compare: self.panels_state.compare.as_ref(),
                // The name of a new file or folder, and the new name of
                // one that is there, are typed in the tree: only the
                // question about a deletion floats over the text.
                explorer_edit: self
                    .explorer_state
                    .explorer_edit
                    .as_ref()
                    .filter(|(edit, _)| matches!(edit, ExplorerEdit::Delete(_)))
                    .map(|(_, box_)| box_),
                explorer_filter: self.explorer_state.explorer_filter.as_ref(),
                explorer_drop_target: self.explorer_state.explorer_drop_target.as_deref(),
                explorer_menu: self.explorer_state.explorer_menu.as_ref(),
                tab_menu: self.tabs_state.tab_menu.as_ref(),
                editor_menu: self.panels_state.editor_menu.as_ref(),
                app_menu: self.tabs_state.app_menu.as_ref(),
                remove_root: self.panels_state.remove_root_box.as_ref(),
                list_box: self.panels_state.list_box.as_ref(),
                extension_box: self.extensions_state.extension_box.as_ref(),
                extension_pick: self.extensions_state.extension_pick_box.as_ref(),
                market: self.extensions_state.market_box.as_ref(),
                search: self.search_state.search.as_ref(),
                search_caret_visible,
                agent_caret_visible,
                editor_carets_hidden,
                symbol_panel: self.search_state.symbol_panel.as_ref(),
                quick_open: self.search_state.quick_open.as_ref(),
                palette: self.search_state.palette.as_ref(),
                task_picker: self.tasks_state.task_picker.as_ref(),
                profile_picker: self.tasks_state.profile_picker.as_ref(),
                developer: self.dev_state.developer.as_ref(),
                developer_lines: developer_lines.as_deref().unwrap_or(&[]),
                debug: debug_panel,
                console: self.debug_state.console.as_ref(),
                console_output: self
                    .debug_state
                    .debug
                    .as_ref()
                    .map(|debug| debug.output.as_slice())
                    .unwrap_or(&[]),
                launch: self.debug_state.launch_picker.as_ref(),
                conflicts: conflict,
            },
        );
        // The tip is drawn over the window: it floats over the document,
        // the way it floats over the document in VS Code.
        if let Some(tip) = tip.as_ref() {
            ui_tooltip::draw(&mut scene, viewport, tip, renderer, &self.theme.palette);
        }
        Some((scene, scale_factor))
    }

    /// The shape of the window: where its parts are, and what the side
    /// bar shows.
    ///
    /// It is read before the renderer is borrowed, and the frame builder
    /// is given it as it is.
    fn the_shape_of_the_window(
        &self,
        window: &Window,
        bottom_tab: Option<BottomTab>,
    ) -> TheShapeOfTheWindow {
        // The breakpoints in the margin belong to the file that the
        // column shows, so they are worked out with the columns.
        let scale_factor = window.scale_factor();
        // Where the parts of the window are, and what the side bar
        // shows, are worked out before the renderer is borrowed.
        let size = self.window_size(scale_factor);
        let layout = self.window_layout(size);
        let focus_bounds = self.workbench_focus_bounds(&layout);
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
        TheShapeOfTheWindow {
            scale_factor,
            layout,
            focus_bounds,
            sidebar_rows,
            problems,
            sidebar_title,
            sidebar_actions,
        }
    }

    pub(crate) fn workbench_focus_bounds(&self, layout: &WindowLayout) -> Option<Rect> {
        if !self.window_focused || self.a_modal_is_open() {
            return None;
        }
        let bounds = match self.the_keyboard() {
            Keyboard::AgentInput => layout.agent_panel,
            Keyboard::ActivityBar => layout.activity_bar,
            Keyboard::Explorer => layout.sidebar,
            Keyboard::Terminal | Keyboard::Console => layout.bottom_panel,
            Keyboard::Text | Keyboard::Document | Keyboard::Page => {
                layout.column(self.groups.active())?.tab_bar
            }
            Keyboard::Modal(_) => return None,
        };
        (bounds.size.width > 0.0 && bounds.size.height > 0.0).then_some(bounds)
    }

    /// The parts of the window that are not its shape: the numbers on the
    /// activities, the columns of the files, and the text the model offers.
    fn the_parts_of_the_window(&self) -> ThePartsOfTheWindow {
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
        ThePartsOfTheWindow {
            badges,
            extension_views,
            columns,
            completion_is_current,
            ghost,
        }
    }

    /// The work that happens while the window waits: the answers of the threads, the files on disk.
    pub(crate) fn pump_the_frame(&mut self, window: &Window) {
        if self.animate_minimap_drag() {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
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
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
        // The language server answers on its own thread, so its
        // answers are collected the same way.
        if self.pump_lsp() {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
        // The task talks on a thread of its own as well.
        if self.pump_task() {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
        // The debug adapter talks on a thread of its own as well.
        if self.pump_debug() {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
        // The highlighter answers on its own thread as well. The
        // answer belongs to a version of the text: an answer that
        // arrives after the text changed again is dropped.
        if self.pump_syntax() {
            self.invalidate_window(window, app_invalidation::Invalidation::Paint);
        }
        // The files on disk are looked at now and then, so a file
        // that changed behind the editor's back is noticed.
        if self.poll_disk() {
            self.invalidate_window(window, app_invalidation::Invalidation::Layout);
        }
        // What the editor says about itself goes into the log of the
        // run, once per change.
        self.log_the_status_if_it_changed();
        // The hover comes by itself: the pointer rested on the text for a
        // moment, and the server is asked what is under it. VS Code asks it
        // the same way.
        self.ask_the_server_about_the_place_under_the_pointer();
    }

    /// Asks the server what is under the pointer, when the pointer has rested.
    ///
    /// The same place is not asked about twice: the answer would be the same
    /// answer, and the server does not need to be asked for it again.
    fn ask_the_server_about_the_place_under_the_pointer(&mut self) {
        let Some((when, offset, point)) = self.language_state.hover_resting_at else {
            return;
        };
        if when.elapsed() < Duration::from_millis(500) {
            return;
        }
        if self.language_state.hover_asked_at == Some(offset) {
            return;
        }
        self.language_state.hover_asked_at = Some(offset);
        self.request_the_hover_at(offset, Some(point));
    }
}

/// The shape of the window: where its parts are, and what the side bar
/// shows.
///
/// It is read before the renderer is borrowed, and the frame builder is
/// given it as it is.
struct TheShapeOfTheWindow {
    /// The scale the window is drawn at.
    scale_factor: f64,
    /// Where the parts of the window are.
    layout: WindowLayout,
    /// The part of the window that has the keyboard.
    focus_bounds: Option<Rect>,
    /// The rows of the side bar.
    sidebar_rows: Vec<SideBarRow>,
    /// The rows of the panel of the problems.
    problems: Vec<SideBarRow>,
    /// The title of the side bar.
    sidebar_title: String,
    /// The buttons of the title bar of the side bar.
    sidebar_actions: Vec<sidebar::TitleAction>,
}

/// The parts of the window that are not its shape.
struct ThePartsOfTheWindow {
    /// The numbers that are drawn on the activities.
    badges: Badges,
    /// The sections that the extensions added to the side bar.
    extension_views: Vec<Section>,
    /// The columns of the files.
    columns: Vec<ColumnData>,
    /// Whether the list of the completions belongs to the file on screen.
    completion_is_current: bool,
    /// The text the model offers at the caret.
    ghost: Option<String>,
}

/// The panel of the task that is at the bottom of the window.
///
/// The state of the tasks is borrowed, and not the window: the renderer
/// is borrowed right after, and the two must not fight.
fn the_task_panel_of_the_window(
    tasks_state: &TasksState,
    bottom_tab: Option<BottomTab>,
) -> Option<TaskPanel<'_>> {
    match bottom_tab {
        Some(BottomTab::Output) if !tasks_state.task_title.is_empty() => Some(TaskPanel {
            terminal: false,
            terminal_cursor: None,
            lines: &tasks_state.task_output.lines,
            state: &tasks_state.task_output.state,
            title: &tasks_state.task_title,
            input: None,
            focused: false,
            terminals: &[],
            active_terminal: 0,
            shell_note: "",
        }),
        Some(BottomTab::Terminal) if !tasks_state.terminals.is_empty() => {
            // The terminals are read as the field they are, and
            // not through a method: the renderer is borrowed
            // right after, and the two must not fight.
            let terminals = &tasks_state.terminals;
            let at = tasks_state.active_terminal;
            terminals.get(at).map(|session| TaskPanel {
                terminal: true,
                terminal_cursor: session.cursor,
                lines: &session.output.lines,
                state: &session.output.state,
                title: "终端",
                input: None,
                focused: tasks_state.terminal_has_focus,
                terminals: &tasks_state.terminal_tabs,
                active_terminal: tasks_state.active_terminal,
                shell_note: &tasks_state.terminal_note,
            })
        }
        _ => None,
    }
}

/// The panel of the debugger, when a session is running.
///
/// The state of the debugger is borrowed, and not the window: the renderer
/// is borrowed right after, and the two must not fight.
fn the_debug_panel_of_the_window(debug_state: &DebugSessionState) -> Option<DebugPanel<'_>> {
    debug_state.debug.as_ref().map(|debug| DebugPanel {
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
    })
}

/// The question the window is asking, and the conflicts that wait for an
/// answer.
///
/// The state of the panels is borrowed, and not the window: the renderer is
/// borrowed right after, and the two must not fight.
fn the_prompt_and_the_conflicts(
    panels_state: &PanelsState,
) -> (Option<String>, Option<ConflictView>) {
    let prompt_text = panels_state.prompt.as_ref().map(|prompt| prompt.text());
    let conflict = panels_state.conflicts.as_ref().map(|pending| ConflictView {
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
    (prompt_text, conflict)
}
