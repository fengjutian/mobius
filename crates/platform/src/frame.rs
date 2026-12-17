//! The frame builder: turns the state of the editor into one `FrameScene`.
//!
//! The renderer knows nothing about files, panels or the agent: it is handed
//! an immutable picture of one frame. This module is the one that draws that
//! picture, panel by panel, out of the state the window owns.

use crate::*;
use mobius_agent_ui::AgentPanel;

/// The parts of the frame that are not the text body.
pub(crate) struct Chrome<'a> {
    pub(crate) title_bar_logo: Option<mobius_render::ImageId>,
    /// The pointer in window coordinates, used for chrome hover feedback.
    pub(crate) cursor: Option<Point>,
    pub(crate) document_preview: Option<&'a mut document_preview::Preview>,
    /// The colors of the window, from the theme that is in force.
    pub(crate) theme: &'a theme::Palette,
    pub(crate) replace_review: Option<&'a ReplaceReview>,
    pub(crate) bottom_tab: Option<BottomTab>,
    pub(crate) problems: &'a [SideBarRow],
    /// The filter of the problems panel.
    ///
    /// It is drawn as a row above the problems, the way the find box of the
    /// side bar is drawn above the files.
    pub(crate) problem_filter: &'a problem_filter::ProblemFilter,
    pub(crate) focus_bounds: Option<Rect>,
    /// The agent, as one piece of state.
    ///
    /// The frame builder does not copy the session, the input box and the
    /// scroll position out of the editor: it draws them from the state the
    /// window owns, and the accessors below hand them out with the types the
    /// drawing code was written against.
    pub(crate) agent: &'a AgentState,
    /// Whether the tree of the Explorer owns the keyboard.
    pub(crate) explorer_focus: bool,
    /// The status bar at the bottom of the window.
    pub(crate) status: StatusBar,
    /// The messages that float over the window.
    pub(crate) toasts: &'a toast::Toasts,
    /// The section of the side bar that is on screen.
    pub(crate) sidebar: SideBar,
    /// The title of that section.
    ///
    /// It is the name of the section, unless a workspace is open: then it is
    /// the name of the workspace.
    pub(crate) sidebar_title: String,
    pub(crate) translator: &'a i18n::Translator,
    /// The rows of that section.
    pub(crate) sidebar_rows: &'a [SideBarRow],
    /// The buttons of the title bar of that section.
    ///
    /// They are the buttons the extensions put there; the sections of the
    /// editor have none.
    pub(crate) sidebar_actions: &'a [sidebar::TitleAction],
    /// The numbers that are drawn on the activities.
    pub(crate) badges: Badges,
    /// The views the extensions added, as sections of the side bar.
    ///
    /// They are drawn on the activity bar after the editor's own sections.
    pub(crate) extension_views: &'a [Section],
    /// The find bar, when it is open.
    pub(crate) find: Option<&'a FindBar>,
    /// The box that asks for the new name, when it is open.
    pub(crate) rename: Option<&'a RenameBox>,
    /// The difference of a rename that waits for the user to say yes.
    pub(crate) rename_preview: Option<&'a RenamePreview>,
    /// The list of completions, when it is open.
    pub(crate) completion: Option<&'a CompletionPopup>,
    /// The text the model offers at the caret, when there is one.
    pub(crate) ghost: Option<&'a str>,
    /// The language-server hover shown beside the caret.
    pub(crate) hover: Option<&'a str>,
    /// Where the hover is drawn: the pointer that asked for it, or the caret.
    pub(crate) hover_point: Option<Point>,
    /// The tip of the call the caret is in, shown beside the caret.
    pub(crate) signature_help: Option<&'a str>,
    /// The things the server offers to do, when the list is open.
    pub(crate) actions: Option<&'a ActionPopup>,
    /// The output of the task, when the panel is open.
    pub(crate) task_panel: Option<TaskPanel<'a>>,
    /// The column that has the keyboard.
    ///
    /// The panels that float over the window are drawn over it, and the
    /// keys go to the file it shows.
    pub(crate) active_column: usize,
    /// The question the window is asking, if it is asking one.
    pub(crate) prompt: Option<&'a str>,
    /// The page of the settings, when a column shows it.
    pub(crate) settings_page: Option<&'a SettingsPage>,
    /// The folders shown on the welcome page.
    pub(crate) recent_projects: &'a [PathBuf],
    /// The page of the keys of the commands, when a column shows it.
    pub(crate) shortcuts_page: Option<&'a ShortcutsPage>,
    /// The panel of the changes of the repository, when it is open.
    pub(crate) git: Option<&'a GitPanel>,
    /// The box that asks for the message of a commit, when it is open.
    pub(crate) commit: Option<&'a RenameBox>,
    /// The box that asks git something, when it is open.
    ///
    /// It asks for the name of a branch to make, or whether the branch may
    /// be pushed. It is a box of its own, and it is drawn over the panel of
    /// the changes: a name that is typed into the void is a name that is
    /// nowhere.
    pub(crate) git_box: Option<&'a GitBox>,
    /// The box that asks for a command, when it is open.
    pub(crate) command: Option<&'a RenameBox>,
    /// The box that asks about a breakpoint, when it is open.
    pub(crate) breakpoint_box: Option<&'a RenameBox>,
    /// The box that asks for an expression, when it is open.
    pub(crate) expression: Option<&'a RenameBox>,
    /// The box that asks for the path of the folder to add to the workspace.
    pub(crate) add_folder: Option<&'a RenameBox>,
    /// The box that asks for the path to write the file to.
    pub(crate) save_as: Option<&'a RenameBox>,
    /// The comparison of the file on disk with the buffer.
    pub(crate) compare: Option<&'a Compare>,
    /// The input or confirmation box of an Explorer file operation.
    pub(crate) explorer_edit: Option<&'a RenameBox>,
    /// The box that filters the files of the Explorer, when it is open.
    pub(crate) explorer_filter: Option<&'a RenameBox>,
    /// The row a file that is being dragged would land in.
    pub(crate) explorer_drop_target: Option<&'a Path>,
    /// The context menu of the selected Explorer entry.
    pub(crate) explorer_menu: Option<&'a ExplorerMenu>,
    /// The context menu of an editor tab.
    pub(crate) tab_menu: Option<&'a TabMenu>,
    /// The menu of the right button of the editor.
    pub(crate) editor_menu: Option<&'a EditorMenu>,
    /// The menu of the bar that is open.
    pub(crate) app_menu: Option<&'a MenuState>,
    /// The box that asks which folder of the workspace is taken out.
    ///
    /// It is a list of the roots of the workspace, and the one that is picked
    /// is the one that goes.
    pub(crate) remove_root: Option<&'a RootBox>,
    /// The list that floats over the body.
    pub(crate) list_box: Option<&'a ListBox>,
    /// The box that asks for the folder of the extension to install.
    pub(crate) extension_box: Option<&'a RenameBox>,
    /// The box that asks which extension is taken away.
    ///
    /// It is a list of the extensions that are installed, and the picked one
    /// is the one that goes.
    pub(crate) extension_pick: Option<&'a ExtensionBox>,
    /// The box that lists the extensions of the markets.
    ///
    /// It is a list of what the markets have, and the picked one is the one
    /// that is installed.
    pub(crate) market: Option<&'a MarketBox>,
    /// The panel that finds text in the files, when it is open.
    pub(crate) search: Option<&'a SearchPanel>,
    pub(crate) search_caret_visible: bool,
    pub(crate) agent_caret_visible: bool,
    pub(crate) editor_carets_hidden: bool,
    /// The panel that lists the symbols of the project, when it is open.
    pub(crate) symbol_panel: Option<&'a SymbolPanel>,
    /// The Ctrl+P file picker.
    pub(crate) quick_open: Option<&'a QuickOpen>,
    /// The panel that lists the commands, when it is open.
    pub(crate) palette: Option<&'a CommandPalette>,
    /// The picker of the tasks, when it is open.
    pub(crate) task_picker: Option<&'a TaskPicker>,
    /// The picker of the terminal profiles, when it is open.
    pub(crate) profile_picker: Option<&'a profile_picker::ProfilePicker>,
    /// The panel that shows what the editor is doing inside, when it is open.
    pub(crate) developer: Option<&'a DeveloperPanel>,
    /// The lines of that panel, as they are drawn.
    pub(crate) developer_lines: &'a [DeveloperLine],
    /// The panel of the debugger, when there is a session.
    pub(crate) debug: Option<DebugPanel<'a>>,
    /// The console of the debugger, when it is open.
    pub(crate) console: Option<&'a Console>,
    /// What the adapter has said, for the console.
    pub(crate) console_output: &'a [String],
    /// The box that asks which configuration to run, when it is open.
    pub(crate) launch: Option<&'a launch::Picker>,
    /// The conflicts between the buffer and a proposed change.
    pub(crate) conflicts: Option<ConflictView>,
}

impl<'a> Chrome<'a> {
    /// The session of the agent, when one is running.
    fn agent(&self) -> Option<&'a AgentSession> {
        self.agent.agent.as_ref()
    }

    /// Why the session could not be started, when that happened.
    fn agent_error(&self) -> Option<&'a str> {
        self.agent.agent_error.as_deref()
    }

    /// The history of the agent, when the person asked to see it.
    fn agent_history_text(&self) -> Option<&'a str> {
        self.agent.agent_history_text.as_deref()
    }

    /// The question being written in the AI conversation panel.
    fn agent_input(&self) -> &'a RenameBox {
        &self.agent.agent_input
    }

    /// Whether the AI conversation input owns the keyboard.
    fn agent_input_focused(&self) -> bool {
        self.agent.agent_input_focused
    }

    fn active_conversation(&self) -> Option<&'a mobius_agent_ui::conversation::Conversation> {
        self.agent.conversations.active()
    }

    fn agent_attachment_count(&self) -> usize {
        self.agent.pending_attachments.len()
    }

    fn agent_links(&self) -> &'a std::cell::RefCell<Vec<AgentLink>> {
        &self.agent.agent_links
    }

    /// Where the conversation is scrolled to.
    fn agent_scroll(&self) -> &'a std::cell::Cell<Option<f32>> {
        &self.agent.agent_scroll
    }

    /// How far the conversation can be scrolled.
    fn agent_scroll_limit(&self) -> &'a std::cell::Cell<f32> {
        &self.agent.agent_scroll_limit
    }
}

/// What the panel shows about the conflicts.
pub(crate) struct ConflictView {
    /// How many conflicts there are.
    pub(crate) total: usize,
    /// Which one the keys act on, counting from zero.
    pub(crate) selected: usize,
    /// The two sides of each conflict.
    pub(crate) items: Vec<ConflictItem>,
}

/// The two sides of one conflict.
pub(crate) struct ConflictItem {
    /// What the buffer has.
    pub(crate) ours: String,
    /// What the agent proposed.
    pub(crate) theirs: String,
}

/// The matches of a search that was not run.
pub(crate) const NO_MATCHES: &[Range<TextOffset>] = &[];

/// Draws the chrome of one column: its strip of tabs and the row that says
/// where the file is.
///
/// The strip of tabs and the path of the file are part of the window, not of
/// the text: they are drawn around it. The strip is laid out here so that the
/// place of a tab is worked out the same way twice — once to draw it, once to
/// click it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_the_chrome_of_a_column(
    scene: &mut FrameScene,
    viewport: Rect,
    layout: &ColumnLayout,
    tabs: &[(Tab, bool)],
    active: usize,
    crumbs: &[breadcrumbs::Crumb],
    logo: Option<mobius_render::ImageId>,
    // The source/preview selector, when the column has one: both labels and
    // whether the preview is what is on screen.
    toggle: Option<(&str, &str, bool)>,
    cursor: Option<Point>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    let strip = shell::TabStrip::layout(tabs, active, layout.tab_bar, ui_measurer);
    push_tab_bar(scene, viewport, layout.tab_bar, &strip.items, logo, theme);

    // The path of the file that is on screen is above the text: it says where
    // the person is, and every piece of it is a place that can be clicked.
    // The switch takes the room it needs from the right end of the row, so
    // that a long path is shortened instead of running under it.
    let row = layout.breadcrumbs;
    let path_row = match toggle {
        Some(_) => Rect::new(
            row.origin.x,
            row.origin.y,
            (row.size.width - document_preview::TOGGLE_ROOM).max(1.0),
            row.size.height,
        ),
        None => row,
    };
    let pieces = breadcrumbs::strip(path_row, crumbs, ui_measurer);
    breadcrumbs::draw(scene, viewport, row, &pieces, theme);
    if let Some((source_label, preview_label, preview_open)) = toggle {
        document_preview::draw_toggle(
            scene,
            viewport,
            document_preview::toggle_rect(row),
            source_label,
            preview_label,
            preview_open,
            cursor,
            ui_measurer,
            theme,
        );
    }
}

/// The marks of git for a file that git knows nothing about.
///
/// It is empty, and it is the same empty map every time: a file that is not
/// in a repository has no marks, and asking about it should not make one.
static NO_GIT_MARKS: std::collections::BTreeMap<usize, git::LineChange> =
    std::collections::BTreeMap::new();

/// Draws the text of one column: the ground, the line numbers, the map and
/// the text itself.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_the_text_of_a_column(
    scene: &mut FrameScene,
    viewport: Rect,
    layout: &ColumnLayout,
    pane: &mut EditorPane,
    overlay: FindOverlay,
    breakpoints: &[BreakpointMark],
    // The text of an input method that is not committed yet. It is drawn only
    // by the box that has the keyboard: a composition that is drawn in the
    // document while the keys go to a box of the window is drawn in the wrong
    // place.
    preedit: &str,
    git_marks: Option<&std::collections::BTreeMap<usize, git::LineChange>>,
    ghost: Option<&str>,
    hide_carets: bool,
    measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    let body = layout.body;
    // The view has to know which regions are folded: the lines of a folded
    // region are not drawn.
    pane.tell_the_view_about_the_folds();
    // The pieces of the pane are borrowed apart: the text is drawn with the
    // view of the file, and the path with the marks of the file.
    let EditorPane {
        editor,
        view,
        highlights,
        marks,
        annotations,
        occurrences,
        bracket,
        folds,
        foldables,
        ..
    } = pane;

    // Only the renderer knows how the text is shaped, so the layout is
    // measured through it.
    view.layout(editor.buffer(), body.size.width, body.size.height, measurer);

    // The highlights were made on the highlighter's own thread; they are the
    // ones that belong to the text that is on screen.
    // The colours of the theme are the colours of the screen: the renderer
    // turns them into the linear ones before they go into the surface, and
    // the surface turns them back into the colours of the theme.
    scene.push_quad(body, theme.window.editor_background, viewport);
    // The line between the numbers of the lines and the text: it has a color
    // of its own, because the color of the cursor is the accent of the editor
    // and a line of that color looks like a cursor on every line.
    scene.push_quad(
        Rect::new(layout.gutter.max_x(), body.origin.y, 1.0, body.size.height),
        theme.window.editor_gutter_separator_background,
        viewport,
    );

    // The line numbers are on the left of the text.
    let current_line = editor.buffer().line_of_offset(editor.caret().0);
    let arrows = folds.arrows(editor.buffer(), foldables);
    let gutter_for_content = Rect::new(
        layout.gutter.origin.x,
        layout.gutter.origin.y - view.view.scroll_y,
        layout.gutter.size.width,
        layout.gutter.size.height + view.view.scroll_y,
    );
    let numbers = gutter::lines_with_git(
        editor.buffer(),
        view.visual_lines(),
        gutter_for_content,
        current_line,
        view.zoom().line_height(),
        &arrows,
        git_marks.unwrap_or(&NO_GIT_MARKS),
    );
    gutter::draw(
        scene,
        layout.gutter,
        gutter_for_content,
        &numbers,
        view.zoom().gutter_font_size(),
        view.zoom().line_height(),
        measurer,
        theme,
    );

    // The map of the whole document is on the right of the text. A column
    // that is too narrow for it has none: the text is worth more.
    let first_line = view.view.first_line;
    let visible_lines = ((body.size.height / view.zoom().line_height()).floor() as usize).max(1);
    if let Some(minimap) = layout.minimap {
        let first_line_fraction = view.view.scroll_y / view.zoom().line_height();
        let map = view.minimap(editor.buffer());
        minimap::draw(
            scene,
            viewport,
            minimap,
            map,
            first_line as f32 + first_line_fraction,
            visible_lines,
            theme,
        );
    }

    view.draw(
        scene,
        editor,
        preedit,
        body,
        BodyOverlay {
            hide_carets,
            find: overlay,
            highlights: highlights.as_slice(),
            marks: marks.as_slice(),
            annotations: annotations.as_slice(),
            occurrences: occurrences.as_slice(),
            bracket: bracket.as_ref().cloned(),
            ghost,
        },
        measurer,
        theme,
    );

    let caret_line = editor.buffer().line_of_offset(editor.caret().0);
    if annotations
        .iter()
        .any(|annotation| editor.buffer().line_of_offset(annotation.range.start) == caret_line)
        && let Some(y) = view.y_of_line(editor.buffer(), caret_line)
    {
        scene.push_text(
            "💡",
            Rect::new(
                layout.gutter.origin.x + layout.gutter.size.width - 20.0,
                body.origin.y + y,
                18.0,
                view.zoom().line_height(),
            ),
            TextStyle {
                clip: layout.gutter,
                color: theme.window.editor_light_bulb_foreground,
                font_size: 13.0,
                line_height: view.zoom().line_height(),
                family: TextFamily::SansSerif,
            },
        );
    }

    // The breakpoints of the file that is on screen are drawn in the margin
    // of the text: a breakpoint that cannot be seen is a breakpoint nobody
    // knows about. A breakpoint with a condition is drawn in another colour:
    // it stops the program only sometimes.
    for mark in breakpoints {
        let index = mark.line as usize;
        if index == 0 || index > editor.buffer().line_count() {
            continue;
        }
        let offset = editor.buffer().line_range(index - 1).start.0;
        if let Some((_, y)) = view.point_of(offset) {
            let colour = if mark.conditional {
                theme.window.editor_breakpoint_conditional_foreground
            } else {
                theme.window.editor_breakpoint_foreground
            };
            crate::icons::draw(
                scene,
                layout.gutter,
                Rect::new(
                    layout.gutter.origin.x + 2.0,
                    body.origin.y + y + 4.0,
                    12.0,
                    12.0,
                ),
                if mark.conditional {
                    crate::icons::Icon::BreakpointConditional
                } else {
                    crate::icons::Icon::CircleFilled
                },
                colour,
            );
            // How many times the program has stopped at this breakpoint is
            // said next to it: a breakpoint that was hit three times is not
            // the same as one that was never hit.
            if let Some(count) = mark.hit_count {
                // The number is short: the strip with the line numbers is
                // narrow, and a long number would lie on the numbers.
                let text = if count >= 100 {
                    "×99+".to_owned()
                } else {
                    format!("×{count}")
                };
                scene.push_text(
                    text,
                    Rect::new(
                        layout.gutter.origin.x + 13.0,
                        body.origin.y + y + 2.0,
                        14.0,
                        14.0,
                    ),
                    TextStyle {
                        clip: layout.gutter,
                        color: theme.window.gutter_hit_count_foreground,
                        font_size: 10.0,
                        line_height: 14.0,
                        family: TextFamily::SansSerif,
                    },
                );
            }
        }
    }
}

/// What one column of the window shows, without the text itself.
pub(crate) struct ColumnData {
    /// The tab in front of the column, by its place in the tab bar.
    ///
    /// It is `None` in a column that shows nothing: the column is still
    /// there, it just has no file in it.
    pub(crate) tab: Option<usize>,
    /// The tabs of the column, with the flag that says which of them have
    /// changes that are not on disk yet.
    pub(crate) tabs: Vec<(Tab, bool)>,
    /// Which of them is in front.
    pub(crate) active: usize,
    /// The breakpoints of the file that the column shows, as they are drawn
    /// in its margin.
    pub(crate) breakpoints: Vec<BreakpointMark>,
    /// What kind of thing the tab in front is.
    ///
    /// A page of the editor is not text: the column that shows it draws the
    /// page and not a document.
    pub(crate) kind: TabKind,
    pub(crate) image: Option<(ImageId, u32, u32)>,
    /// The video the column shows, when its tab is a video.
    pub(crate) video: Option<VideoData>,
}

/// What the page of a video needs to draw itself.
pub(crate) struct VideoData {
    pub(crate) texture: Option<(ImageId, u32, u32)>,
    pub(crate) duration: f64,
    pub(crate) position: f64,
    pub(crate) playing: bool,
    pub(crate) error: Option<String>,
}

pub(crate) fn build_scene(
    renderer: &mut Renderer,
    scale: f32,
    layout: WindowLayout,
    panes: &mut [EditorPane],
    columns: &[ColumnData],
    input: &TextInputState,
    mut chrome: Chrome<'_>,
) -> FrameScene {
    let size = layout.size;
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let mut scene = FrameScene::default();

    // The colors of the window come from the theme that is in force:
    // every part of the window is drawn with them.
    let theme = chrome.theme;

    // The text of an input method that is being composed belongs to the box
    // that has the keyboard. While the input of the AI conversation has it,
    // the document draws no composition: the composition is in that box.
    let document_preedit = if chrome.agent_input_focused() {
        ""
    } else {
        input.preedit()
    };

    // The window is cleared with the color of the theme, so the places that
    // no part of the window covers are not the color of some other theme.
    scene.clear = theme.window.window_background;

    if let Some(review) = chrome.replace_review {
        draw_replace_review(&mut scene, viewport, review, theme);
        return scene;
    }

    // The column that has the keyboard. The panels that float over the
    // window are drawn over it.
    let active_column = chrome.active_column;
    let body = layout
        .columns
        .get(active_column)
        .map(|column| column.body)
        .unwrap_or(viewport);

    if push_covering_panels(&mut scene, renderer, size, viewport, body, &chrome, theme) {
        return scene;
    }

    // The matches the find bar found, and the one it is on. They belong to
    // the column that has the keyboard: the find bar floats over it.
    let (matches, current_match) = match chrome.find {
        Some(find) => (find.matches(), Some(find.current_index())),
        None => (NO_MATCHES, None),
    };
    let find_bar = chrome
        .find
        .map(|find| find_bar_rect(body, find.replacing()));
    let install_box = chrome.extension_box.map(|_| extension_install_rect(body));

    push_the_chrome_of_the_columns(
        &mut scene,
        renderer,
        viewport,
        &layout,
        panes,
        columns,
        active_column,
        chrome.title_bar_logo,
        chrome.document_preview.is_some(),
        chrome.cursor,
        chrome.translator,
        theme,
    );

    // The text of the columns. Each of them has its own text, its own line
    // numbers and its own map of the document: a window with two columns
    // shows two files, not one file twice.
    // The pages of the editor are drawn first: they are not text, they fill
    // the column of the tab they belong to, the way VS Code fills it.
    push_the_preview_and_the_pages(
        &mut scene,
        renderer,
        viewport,
        &layout,
        &mut chrome,
        columns,
        active_column,
        theme,
    );
    push_the_text_of_the_columns(
        &mut scene,
        renderer,
        scale,
        viewport,
        &layout,
        panes,
        columns,
        &chrome,
        active_column,
        document_preedit,
        matches,
        current_match,
        find_bar,
        install_box,
        theme,
    );

    // The panel of the agent is drawn only when it is open: a closed panel
    // takes no room from the text.
    if layout.agent_panel.size.width > 0.0 {
        push_the_agent_of_the_window(&mut scene, renderer, &layout, &chrome, input, theme);
    }

    // The find bar is drawn in the sans-serif face, so it gets a measurer of
    // its own.
    let mut ui_measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);

    push_the_bars_of_the_window(
        &mut scene,
        viewport,
        &layout,
        &chrome,
        &mut ui_measurer,
        theme,
    );
    push_the_side_bar(
        &mut scene,
        viewport,
        &layout,
        &chrome,
        &mut ui_measurer,
        theme,
    );

    push_the_status_of_the_window(
        &mut scene,
        viewport,
        size,
        &layout,
        &chrome,
        &mut ui_measurer,
        theme,
    );

    push_the_boxes_of_the_window(
        &mut scene,
        viewport,
        size,
        body,
        install_box,
        &chrome,
        &mut ui_measurer,
        theme,
    );
    push_the_pickers_of_the_window(
        &mut scene,
        viewport,
        size,
        body,
        &chrome,
        &mut ui_measurer,
        theme,
    );

    push_the_help_of_the_server(
        &mut scene,
        viewport,
        size,
        body,
        panes,
        columns,
        active_column,
        &chrome,
        &mut ui_measurer,
        theme,
    );

    push_the_bottom_panel(
        &mut scene,
        viewport,
        &layout,
        &chrome,
        &mut ui_measurer,
        theme,
    );

    push_the_menu_of_the_window(
        &mut scene,
        viewport,
        &layout,
        &chrome,
        &mut ui_measurer,
        theme,
    );

    // A modal confirmation is the last thing painted. This is also important
    // for exported screenshots, which rebuild the complete scene instead of
    // copying the already presented surface.
    //
    // The panel of the commands is a question of its own: while it is open,
    // the window is not asked anything else, so the question of the window is
    // not drawn.
    if chrome.palette.is_none()
        && let Some(prompt) = chrome.prompt
    {
        push_prompt(&mut scene, viewport, prompt, &mut ui_measurer, theme);
    }

    // The pickers float over the window: the editor is still there behind
    // them, the way it is in VS Code. They are drawn last of the window, so
    // they are over the text of the editor.
    if let Some(picker) = chrome.profile_picker {
        profile_picker::draw(&mut scene, viewport, picker, &mut ui_measurer, theme);
    }
    if let Some(picker) = chrome.task_picker {
        task_picker::draw(&mut scene, viewport, picker, &mut ui_measurer, theme);
    }
    if let Some(picker) = chrome.launch {
        launch::draw(&mut scene, viewport, size, picker, &mut ui_measurer, theme);
    }
    if let Some(palette) = chrome.palette {
        command_palette::draw(&mut scene, viewport, palette, &mut ui_measurer, theme);
    }

    scene
}

/// Draws the panels that cover the window, and says whether one of them
/// did.
///
/// The panel that covers the window is drawn over it, and nothing else of
/// the window is drawn: the person is looking at the panel.
fn push_covering_panels(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    size: Size,
    viewport: Rect,
    body: Rect,
    chrome: &Chrome<'_>,
    theme: &theme::Palette,
) -> bool {
    // A panel that is drawn over the window hides what is under it.
    //
    // The renderer draws every rectangle first and every text after it, so a
    // text that lies under the panel would be drawn *on* it. The window under
    // the panel is therefore left out of the picture, not covered by it.
    // The panel that shows what the editor is doing inside covers the
    // window, the way the settings do.
    if let Some(panel) = chrome.developer {
        developer::draw(scene, viewport, size, panel, chrome.developer_lines, theme);
        return true;
    }

    // The panel of the changes covers the window, the way the settings do.
    if let Some(panel) = chrome.git {
        let mut ui_measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        if chrome.commit.is_some() || chrome.git_box.is_some() {
            // Only the ground of the panel is drawn while a box is open: the
            // text of the panel would lie on top of the box.
            git::draw_background(scene, viewport, theme);
        } else {
            git::draw_panel(scene, viewport, size, panel, &mut ui_measurer, theme);
        }
        // The box that asks for the message of the commit floats over it.
        push_rename_box(scene, size, body, chrome.commit, &mut ui_measurer, theme);
        // The box that asks git something floats over it as well: the name of
        // a branch and the question about a push are written there.
        push_rename_box(
            scene,
            size,
            body,
            chrome.git_box.map(|box_| &box_.input),
            &mut ui_measurer,
            theme,
        );
        return true;
    }

    // The panel that finds text in the files covers the window, the way the
    // panel of the changes does.
    if let Some(panel) = chrome.search
        && chrome.sidebar.section != Section::Builtin(Activity::Search)
    {
        let mut ui_measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        search::draw_panel(scene, viewport, size, panel, &mut ui_measurer, theme);
        return true;
    }
    false
}

/// Draws the strip of tabs and the row that says where the file is, for
/// every column of the window.
#[allow(clippy::too_many_arguments)]
fn push_the_chrome_of_the_columns(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    viewport: Rect,
    layout: &WindowLayout,
    panes: &[EditorPane],
    columns: &[ColumnData],
    active_column: usize,
    logo: Option<mobius_render::ImageId>,
    preview_open: bool,
    cursor: Option<Point>,
    translator: &i18n::Translator,
    theme: &theme::Palette,
) {
    // The chrome of the columns: the strips of tabs and the rows that say where
    // the files are.
    {
        // The strip of tabs is drawn in the sans-serif face, so it gets a
        // measurer of its own.
        let mut ui_measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        for (index, column) in columns.iter().enumerate() {
            let Some(place) = layout.columns.get(index) else {
                continue;
            };
            let Some(tab) = column.tab else {
                continue;
            };
            let Some(pane) = panes.get(tab) else {
                continue;
            };
            // The switch between the source and the preview is the one of the
            // column that has the keyboard: a preview is of the file that is
            // on screen, and the other columns have no preview of their own.
            let toggle = if index == active_column
                && (preview_open
                    || pane
                        .document
                        .as_ref()
                        .is_some_and(|document| document_preview::supports(document.path())))
            {
                Some((
                    translator.t("document.source"),
                    translator.t("document.preview"),
                    preview_open,
                ))
            } else {
                None
            };
            push_the_chrome_of_a_column(
                scene,
                viewport,
                place,
                &column.tabs,
                column.active,
                &pane.crumbs,
                logo,
                toggle,
                cursor,
                &mut ui_measurer,
                theme,
            );
        }
    }
}

/// Draws the preview of the document, and the pages of the editor.
///
/// The pages are drawn first: they are not text, they fill the column of
/// the tab they belong to, the way VS Code fills it.
#[allow(clippy::too_many_arguments)]
fn push_the_preview_and_the_pages(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    viewport: Rect,
    layout: &WindowLayout,
    chrome: &mut Chrome<'_>,
    columns: &[ColumnData],
    active_column: usize,
    theme: &theme::Palette,
) {
    if let Some(preview) = chrome.document_preview.as_deref_mut()
        && let Some(place) = layout.column(active_column)
    {
        preview.draw(scene, renderer, preview_area(place), theme);
    }
    {
        let mut page_measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        for (index, column) in columns.iter().enumerate() {
            let Some(place) = layout.columns.get(index) else {
                continue;
            };
            match column.kind {
                TabKind::Image => {
                    if let Some((image, width, height)) = column.image {
                        draw_image_page(scene, page_area(place), image, width, height, theme);
                    }
                }
                TabKind::Video => {
                    if let Some(video) = column.video.as_ref() {
                        let words = video_player::Words {
                            play: chrome.translator.t("video.play"),
                            pause: chrome.translator.t("video.pause"),
                            loading: chrome.translator.t("video.loading"),
                        };
                        video_player::draw(
                            scene,
                            page_area(place),
                            video.texture,
                            video.duration,
                            video.position,
                            video.playing,
                            video.error.as_deref(),
                            &words,
                            &mut page_measurer,
                            theme,
                        );
                    }
                }
                TabKind::Welcome => welcome::draw(
                    scene,
                    viewport,
                    page_area(place),
                    chrome.recent_projects,
                    &mut page_measurer,
                    theme,
                    chrome.translator,
                ),
                TabKind::Settings => {
                    if let Some(page) = chrome.settings_page {
                        settings::draw(
                            scene,
                            viewport,
                            page_area(place),
                            page,
                            &mut page_measurer,
                            theme,
                        );
                    }
                }
                TabKind::Shortcuts => {
                    if let Some(page) = chrome.shortcuts_page {
                        shortcuts::draw(
                            scene,
                            viewport,
                            page_area(place),
                            page,
                            &mut page_measurer,
                            theme,
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

/// Draws the text of the columns.
///
/// Each of them has its own text, its own line numbers and its own map of
/// the document: a window with two columns shows two files, not one file
/// twice.
#[allow(clippy::too_many_arguments)]
fn push_the_text_of_the_columns(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    scale: f32,
    viewport: Rect,
    layout: &WindowLayout,
    panes: &mut [EditorPane],
    columns: &[ColumnData],
    chrome: &Chrome<'_>,
    active_column: usize,
    document_preedit: &str,
    matches: &[Range<TextOffset>],
    current_match: Option<usize>,
    find_bar: Option<Rect>,
    install_box: Option<Rect>,
    theme: &theme::Palette,
) {
    {
        // Only the renderer knows how the text is shaped, so the layout is
        // measured through it.
        let mut measurer = RendererMeasurer::with_scale(renderer, TextFamily::Monospace, scale);
        for (index, column) in columns.iter().enumerate() {
            let Some(place) = layout.columns.get(index) else {
                continue;
            };
            let Some(tab) = column.tab else {
                continue;
            };
            // A page of the editor is not text: the column that shows it has
            // no document in it.
            if (index == active_column && chrome.document_preview.is_some())
                || matches!(
                    column.kind,
                    TabKind::Welcome
                        | TabKind::Settings
                        | TabKind::Shortcuts
                        | TabKind::Image
                        | TabKind::Video
                )
            {
                continue;
            }
            let Some(pane) = panes.get_mut(tab) else {
                continue;
            };
            let overlay = if index == active_column {
                FindOverlay {
                    // The find bar floats over the body, so the text under it
                    // is left out.
                    bar: install_box.or(find_bar),
                    matches,
                    current: current_match,
                }
            } else {
                FindOverlay {
                    bar: None,
                    matches: NO_MATCHES,
                    current: None,
                }
            };
            // The marks of git belong to the file on screen: they are the
            // lines that changed in it, and they are drawn in the gutter
            // beside the line numbers.
            let git_marks = chrome.git.and_then(|panel| {
                pane.document
                    .as_ref()
                    .and_then(|document| panel.marks_of_the_file(document.path()))
            });
            push_the_text_of_a_column(
                scene,
                viewport,
                place,
                pane,
                overlay,
                &column.breakpoints,
                document_preedit,
                git_marks,
                // The suggestion of the model stands at the caret of the
                // column that has the keyboard.
                if index == active_column {
                    chrome.ghost
                } else {
                    None
                },
                index == active_column && chrome.editor_carets_hidden,
                &mut measurer,
                theme,
            );
        }
        // The lines between the columns: the eye needs to know where one
        // column ends and the other begins. A line between two columns side
        // by side is vertical; a line between a column and the one under it
        // is horizontal.
        for line in &layout.separators {
            scene.push_quad(*line, theme.window.panel_border, viewport);
        }
    }
}

fn draw_image_page(
    scene: &mut FrameScene,
    area: Rect,
    image: ImageId,
    width: u32,
    height: u32,
    theme: &theme::Palette,
) {
    scene.push_quad(area, theme.window.editor_background, area);
    let padding = 24.0;
    let available_width = (area.size.width - padding * 2.0).max(1.0);
    let available_height = (area.size.height - padding * 2.0).max(1.0);
    let scale = (available_width / width as f32)
        .min(available_height / height as f32)
        .min(1.0);
    let shown_width = width as f32 * scale;
    let shown_height = height as f32 * scale;
    let bounds = Rect::new(
        area.origin.x + (area.size.width - shown_width) / 2.0,
        area.origin.y + (area.size.height - shown_height) / 2.0,
        shown_width,
        shown_height,
    );
    scene.push_image(bounds, area, image);
}

/// Draws the panel of the agent.
fn push_the_agent_of_the_window(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    layout: &WindowLayout,
    chrome: &Chrome<'_>,
    input: &TextInputState,
    theme: &theme::Palette,
) {
    if layout.agent_panel.size.width > 0.0 {
        push_agent_panel(
            scene,
            renderer,
            layout,
            chrome.agent(),
            chrome.agent_error(),
            chrome.agent_history_text(),
            chrome.active_conversation(),
            chrome.agent_links(),
            chrome.agent_input(),
            chrome.agent_input_focused(),
            chrome.agent_caret_visible,
            chrome
                .active_conversation()
                .map(|conversation| conversation.mode.label())
                .unwrap_or("Agent"),
            chrome.agent_attachment_count(),
            // The composition of the input method is in the box that has the
            // keyboard, which is this one while it is focused.
            if chrome.agent_input_focused() {
                input.preedit()
            } else {
                ""
            },
            chrome.agent_scroll(),
            chrome.agent_scroll_limit(),
            chrome.conflicts.as_ref(),
            theme,
            chrome.translator,
        );
    }
}

/// Draws the menu bar and the bar with the activities.
fn push_the_bars_of_the_window(
    scene: &mut FrameScene,
    viewport: Rect,
    layout: &WindowLayout,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    menu_bar::draw(
        scene,
        viewport,
        layout.menu_bar,
        chrome.title_bar_logo,
        chrome.app_menu.map(|menu| menu.index()),
        chrome.cursor,
        ui_measurer,
        theme,
    );

    // The bar with the activities is on the left of the window, and the
    // section that was picked is on its right.
    let selected_activity = if layout.agent_panel.size.width > 0.0 {
        Some(Section::Builtin(Activity::Agent))
    } else {
        chrome.sidebar.selected().cloned()
    };
    let bar = activity_bar::ActivityBar::layout(
        layout.activity_bar,
        selected_activity.as_ref(),
        &chrome.badges,
        chrome.extension_views,
    );
    if layout.activity_bar.size.width > 0.0 {
        activity_bar::draw(scene, viewport, layout.activity_bar, &bar.items, theme);
        activity_bar::draw_settings(scene, viewport, layout.activity_bar, theme);
    }
}

/// Draws the section of the side bar that is on screen.
fn push_the_side_bar(
    scene: &mut FrameScene,
    viewport: Rect,
    layout: &WindowLayout,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    if chrome.sidebar.is_open() && layout.sidebar.size.width > 0.0 {
        // The buttons of the title bar are laid out here: the measurer of the
        // text is the one of the panel.
        let buttons = sidebar::title_buttons(
            layout.sidebar,
            &chrome.sidebar_title,
            chrome.sidebar_actions,
            ui_measurer,
        );
        // The caret of a name that is being typed into the tree stands where
        // the next character would go, the way the caret of a box does.
        let name_caret = if chrome
            .sidebar_rows
            .iter()
            .any(|row| matches!(row.action, SideBarAction::Editing(_)))
        {
            chrome.explorer_edit.map(RenameBox::caret)
        } else {
            None
        };
        sidebar::draw(
            scene,
            viewport,
            layout.sidebar,
            &chrome.sidebar_title,
            &buttons,
            chrome.sidebar_rows,
            name_caret,
            chrome.explorer_focus,
            chrome.explorer_drop_target,
            ui_measurer,
            theme,
        );
        // The box that filters the files of the tree stands at the top of the
        // section, under its title: the rows of the tree are under the box.
        if chrome.sidebar.section == Section::Builtin(Activity::Files)
            && let Some(filter) = chrome.explorer_filter
        {
            let area = sidebar::filter_area(layout.sidebar_content());
            sidebar::draw_filter(
                scene,
                viewport,
                area,
                filter.text(),
                filter.caret(),
                chrome.translator.t("panel.explorer.filter"),
                ui_measurer,
                theme,
            );
        }
        // The boxes of the search stand at the top of the side bar, when the
        // search is the section that is picked: a person who wants to replace
        // something has to see the box the replacement is written in.
        if chrome.sidebar.section == Section::Builtin(Activity::Search)
            && let Some(panel) = chrome.search
        {
            search::draw_sidebar_boxes(
                scene,
                viewport,
                panel,
                layout.sidebar_content(),
                chrome.search_caret_visible,
                ui_measurer,
                theme,
                chrome.translator,
            );
        }
    }
}

/// Draws the status bar and the messages that float over the window.
fn push_the_status_of_the_window(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    layout: &WindowLayout,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    // The status bar is at the bottom of the window.
    use crate::ui_element::Element;
    let mut status = status_bar::StatusBarElement::new(&chrome.status, theme);
    status.layout(
        &mut crate::ui_element::LayoutContext { viewport },
        layout.status_bar,
    );
    status.paint(&mut crate::ui_element::PaintContext {
        scene,
        viewport,
        measurer: ui_measurer,
    });

    // The messages float in the corner of the window, above the status bar.
    // The list of the messages takes the corner when it is open: two things
    // in the same corner is one thing too many.
    let area = Rect::new(0.0, 0.0, size.width, layout.status_bar.origin.y.max(0.0));
    toast::draw(scene, viewport, area, chrome.toasts, ui_measurer, theme);
    if chrome.toasts.center_open() {
        toast::draw_center(scene, viewport, area, chrome.toasts, ui_measurer, theme);
    }
}

/// Draws the boxes that float over the body of the window.
#[allow(clippy::too_many_arguments)]
fn push_the_boxes_of_the_window(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    body: Rect,
    install_box: Option<Rect>,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    push_find_bar(
        scene,
        size,
        body,
        chrome.find,
        ui_measurer,
        theme,
        chrome.translator,
    );

    // The box that asks for the new name floats over the body. The box that
    // asks for a command, the box that asks for the condition of a
    // breakpoint, the box that asks for an expression, the box that asks
    // git something and the box that asks for the path of a folder to add are
    // the same box, and only one of them is open.
    push_rename_box(
        scene,
        size,
        body,
        chrome
            .rename
            .or(chrome.command)
            .or(chrome.breakpoint_box)
            .or(chrome.expression)
            .or(chrome.commit)
            .or(chrome.git_box.map(|box_| &box_.input))
            .or(chrome.add_folder)
            .or(chrome.save_as)
            .or(chrome.explorer_edit),
        ui_measurer,
        theme,
    );

    // The comparison of the file on disk with the buffer floats over the body
    // as well: the person is looking at the two versions of the file.
    if let Some(compare) = chrome.compare {
        compare::draw(scene, viewport, body, &compare.path, &compare.rows, theme);
    }
    // The difference of a rename waits for the user to say yes: it is drawn
    // over the body, because the difference is what the person is looking at
    // before the name is changed.
    push_rename_preview(scene, viewport, body, chrome.rename_preview, theme);

    if let (Some(input), Some(rect)) = (chrome.extension_box, install_box) {
        draw_rename_box(scene, viewport, rect, input, ui_measurer, theme);
    }
}

/// Draws the pickers that float over the body of the window.
fn push_the_pickers_of_the_window(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    body: Rect,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    // The box that asks which folder of the workspace is taken out floats over
    // the body as well: it is a list of the roots, and the picked one is the
    // one that goes.
    push_root_box(scene, size, body, chrome.remove_root, ui_measurer, theme);

    // The list of the things a person is to pick from floats over the body as
    // well: the files that were opened lately, or the encodings.
    push_list_box(scene, size, body, chrome.list_box, ui_measurer, theme);

    // The box that asks which extension is taken away floats over the body as
    // well: it is a list of the extensions, and the picked one is the one
    // that goes.
    push_extension_box(scene, size, body, chrome.extension_pick, ui_measurer, theme);

    // The box that lists the extensions of the markets floats over the body as
    // well: it is a list of what the markets have, and the picked one is the
    // one that is installed.
    push_market_box(scene, size, body, chrome.market, ui_measurer, theme);

    // The panel that lists the symbols floats over the body as well.
    if let Some(panel) = chrome.symbol_panel {
        symbol_panel::draw_panel(scene, viewport, size, body, panel, ui_measurer, theme);
    }
    if let Some(panel) = chrome.quick_open {
        quick_open::draw(scene, viewport, body, panel, ui_measurer, theme);
    }

    if let Some(menu) = chrome.explorer_menu {
        explorer_menu::draw(scene, viewport, menu, theme);
    }
    if let Some(menu) = chrome.tab_menu {
        tab_menu::draw(scene, viewport, menu, theme);
    }
    if let Some(menu) = chrome.editor_menu {
        editor_menu::draw(scene, viewport, menu, theme);
    }
}

/// Draws the list of the completions and the tips of the server.
///
/// They float under the caret. They belong to the column that has the
/// keyboard: the caret is in that column.
#[allow(clippy::too_many_arguments)]
fn push_the_help_of_the_server(
    scene: &mut FrameScene,
    viewport: Rect,
    size: Size,
    body: Rect,
    panes: &mut [EditorPane],
    columns: &[ColumnData],
    active_column: usize,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    // The list of completions floats under the caret. It belongs to the column
    // that has the keyboard: the caret is in that column.
    let active_tab = columns.get(active_column).and_then(|column| column.tab);
    if let Some(popup) = chrome.completion
        && let Some(tab) = active_tab
        && let Some(pane) = panes.get_mut(tab)
        && let Some(point) = pane.view.point_of(pane.editor.caret().0)
    {
        completion::draw(
            scene,
            Rect::new(0.0, 0.0, size.width, size.height),
            body,
            popup,
            point,
            ui_measurer,
            theme,
        );
    }

    if let Some(text) = chrome.hover
        && let Some(tab) = active_tab
        && let Some(pane) = panes.get_mut(tab)
    {
        // The hover that the pointer asked for is drawn where the pointer
        // is; the one that the key asked for is drawn beside the caret.
        let point = chrome
            .hover_point
            .map(|point| (point.x, point.y))
            .or_else(|| pane.view.point_of(pane.editor.caret().0));
        if let Some(point) = point {
            push_hover(scene, viewport, body, point, text, theme);
        }
    }

    // The tip of the call the caret is in floats under the caret as well.
    if let Some(text) = chrome.signature_help
        && let Some(tab) = active_tab
        && let Some(pane) = panes.get_mut(tab)
        && let Some(point) = pane.view.point_of(pane.editor.caret().0)
    {
        push_hover(scene, viewport, body, point, text, theme);
    }

    // The list of the things the server offers floats under the caret as
    // well.
    if let Some(popup) = chrome.actions
        && let Some(tab) = active_tab
        && let Some(pane) = panes.get_mut(tab)
        && let Some(point) = pane.view.point_of(pane.editor.caret().0)
    {
        code_action::draw(
            scene,
            Rect::new(0.0, 0.0, size.width, size.height),
            body,
            popup,
            point,
            ui_measurer,
            theme,
        );
    }
}

/// Draws the panel at the bottom of the window.
fn push_the_bottom_panel(
    scene: &mut FrameScene,
    viewport: Rect,
    layout: &WindowLayout,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    // The console of the debugger takes the bottom of the window while it is
    // open: it is what the person types into, and the panels of the task and
    // of the debugger take the same room.
    if layout.bottom_height > bottom_panel::HEADER
        && let Some(tab) = chrome.bottom_tab
    {
        let panel = layout.bottom_panel;
        let body = bottom_panel::content(panel);
        scene.push_quad(body, theme.window.panel_background, viewport);
        match tab {
            BottomTab::Problems => {
                // The filter sits above the problems and takes a row of its
                // own: the problems below it are the ones it lets through.
                let filter_row = Rect::new(
                    body.origin.x,
                    body.origin.y,
                    body.size.width,
                    problem_filter::ROW_HEIGHT,
                );
                let list = Rect::new(
                    body.origin.x,
                    body.origin.y + problem_filter::ROW_HEIGHT,
                    body.size.width,
                    (body.size.height - problem_filter::ROW_HEIGHT).max(0.0),
                );
                problem_filter::draw(scene, filter_row, chrome.problem_filter, theme);
                sidebar::draw_rows(
                    scene,
                    list,
                    list,
                    chrome.problems,
                    None,
                    false,
                    None,
                    ui_measurer,
                    theme,
                )
            }
            BottomTab::Output | BottomTab::Terminal => {
                if let Some(task) = chrome.task_panel.as_ref() {
                    push_task_panel(scene, body, task, ui_measurer, theme);
                } else {
                    let message = if tab == BottomTab::Output {
                        "暂无任务输出"
                    } else {
                        "点击终端标签启动会话"
                    };
                    bottom_panel::draw_message(scene, body, message, theme);
                }
            }
            BottomTab::DebugConsole => {
                if let Some(console) = chrome.console {
                    console::draw(
                        scene,
                        body,
                        body,
                        console,
                        chrome.console_output,
                        ui_measurer,
                        theme,
                    );
                } else if let Some(debug) = chrome.debug.as_ref() {
                    debug::draw_panel(scene, body, body, debug, theme);
                } else {
                    bottom_panel::draw_message(
                        scene,
                        body,
                        "启动调试会话后即可查看输出和求值",
                        theme,
                    );
                }
            }
        }
        bottom_panel::draw(scene, panel, tab, chrome.badges.problems, theme);
    }
}

/// Draws the focus border and the menu of the bar.
///
/// The menu of the bar floats over everything else: it is what the person
/// is looking at now.
fn push_the_menu_of_the_window(
    scene: &mut FrameScene,
    viewport: Rect,
    layout: &WindowLayout,
    chrome: &Chrome<'_>,
    ui_measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    if let Some(area) = chrome.focus_bounds
        && area.size.width > 0.0
        && area.size.height > 0.0
        && !layout.columns.iter().any(|column| column.tab_bar == area)
    {
        scene.push_quad(
            Rect::new(area.origin.x, area.origin.y, area.size.width, 2.0),
            theme.window.focus_border,
            viewport,
        );
    }

    // The menu of the bar floats over everything else: it is what the person
    // is looking at now.
    if let Some(menu) = chrome.app_menu {
        menu_bar::draw_menu(scene, viewport, layout.menu_bar, menu, ui_measurer, theme);
    }
}

/// Draws language information beside the caret.
pub(crate) fn push_hover(
    scene: &mut FrameScene,
    viewport: Rect,
    body: Rect,
    caret: (f32, f32),
    text: &str,
    theme: &theme::Palette,
) {
    let width = 460.0_f32.min(body.size.width.max(1.0));
    let lines = text.lines().count().clamp(1, 12) as f32;
    let height = lines * 19.0 + 20.0;
    let panel = crate::popup_menu_layout::at_caret(body, caret, [width, height], 24.0);
    let Point { x, y } = panel.origin;
    // The tip floats over the text of the document: it is drawn in the round
    // that comes after the text, or the text of the document would be
    // painted over it.
    let mut painter =
        crate::ui_painter::UiPainter::new(scene, viewport, crate::ui_painter::PaintLayer::Overlay);
    painter.fill_rounded(panel, theme.window.widget_background, 4.0);
    painter.fill(Rect::new(x, y, width, 1.0), theme.window.focus_border);
    painter.text_style(
        text.to_owned(),
        Rect::new(x + 10.0, y + 8.0, width - 20.0, height - 16.0),
        TextStyle {
            clip: panel,
            color: theme.window.list_foreground,
            font_size: 13.0,
            line_height: 19.0,
            family: TextFamily::Monospace,
        },
    );
}

/// The tabs of a column, with the flag that says which of them have changes.
///
/// They are the tabs of **one** column: a column has its own tabs, and the
/// ones of the other column are not on its strip.
pub(crate) fn tabs_of_a_column(tabs: &TabBar, groups: &Groups, column: usize) -> Vec<(Tab, bool)> {
    groups
        .tabs_of(column)
        .iter()
        .filter_map(|place| {
            let tab = tabs.tabs().get(*place)?;
            Some((tab.clone(), tab.dirty))
        })
        .collect()
}

/// Which of the tabs of a column is in front.
pub(crate) fn front_of_a_column(groups: &Groups, column: usize) -> usize {
    let Some(front) = groups.front_of(column) else {
        return 0;
    };
    groups
        .tabs_of(column)
        .iter()
        .position(|place| *place == front)
        .unwrap_or(0)
}

/// The tab in front of the active column, by its place in the tab bar.
///
/// It is a free function and not a method of the window on purpose: the
/// panes of the window and the groups of the window are two different
/// fields, and borrowing one of them must not borrow the other.
pub(crate) fn front_tab(groups: &Groups) -> usize {
    groups.front().unwrap_or(0)
}

/// Where a place that was found is, in words.
///
/// A place that was found by writing is one line, and a place that was found
/// by meaning is a block of lines that is as near as the model could get to
/// what was asked for. The two are told apart, because a person who is told
/// "line 12" and shown a block of forty lines has been told something that
/// does not fit.
pub(crate) fn where_the_place_is(hit: &mobius_workspace::search::SearchHit) -> String {
    match (hit.end_line, hit.score) {
        (Some(end), Some(score)) => format!("第 {}–{} 行 · 像 {score}%", hit.line, end),
        (Some(end), None) => format!("第 {}–{} 行", hit.line, end),
        (None, Some(score)) => format!("第 {} 行 · 像 {score}%", hit.line),
        (None, None) => format!("第 {} 行", hit.line),
    }
}

/// Draws the tab strip.
///
/// The tab that is on screen is lighter than the others, and a tab with
/// unsaved changes carries a dot: a tab that is not marked is a tab whose
/// changes the user cannot see.
pub(crate) fn push_tab_bar(
    scene: &mut FrameScene,
    viewport: Rect,
    strip: Rect,
    items: &[shell::TabItem],
    logo: Option<mobius_render::ImageId>,
    theme: &theme::Palette,
) {
    scene.push_quad(strip, theme.window.tab_bar_background, viewport);
    scene.push_quad(
        Rect::new(
            strip.origin.x,
            strip.origin.y + strip.size.height - 1.0,
            strip.size.width,
            1.0,
        ),
        theme.window.tab_bar_border,
        viewport,
    );

    for item in items {
        let rect = item.rect;
        if item.active {
            // Build the rounded top corners in pixel rows. The bottom edge
            // meets the editor surface and covers the strip divider.
            for (row, inset) in [5.0, 3.0, 2.0, 1.0, 1.0].into_iter().enumerate() {
                let y = rect.origin.y + row as f32;
                scene.push_quad(
                    Rect::new(rect.origin.x + inset, y, rect.size.width - 2.0 * inset, 1.0),
                    theme.window.tab_bar_border,
                    strip,
                );
                if row > 0 {
                    scene.push_quad(
                        Rect::new(
                            rect.origin.x + inset + 1.0,
                            y,
                            rect.size.width - 2.0 * (inset + 1.0),
                            1.0,
                        ),
                        theme.window.tab_active_background,
                        strip,
                    );
                }
            }
            scene.push_quad(
                Rect::new(
                    rect.origin.x,
                    rect.origin.y + 5.0,
                    rect.size.width,
                    rect.size.height - 5.0,
                ),
                theme.window.tab_bar_border,
                strip,
            );
            scene.push_quad(
                Rect::new(
                    rect.origin.x + 1.0,
                    rect.origin.y + 5.0,
                    rect.size.width - 2.0,
                    rect.size.height - 5.0,
                ),
                theme.window.tab_active_background,
                strip,
            );
        }
        // A file is marked with its type, while an editor page is marked with
        // what it is. The same file marks are used in the explorer so a kind
        // keeps its shape and colour everywhere.
        let mark = if item.kind == TabKind::Settings {
            Some(icons::Icon::Settings)
        } else {
            None
        };
        let mark_room = shell::tab_icon_room(item.kind);
        if item.kind == TabKind::Welcome
            && let Some(logo) = logo
        {
            scene.push_image(
                Rect::new(
                    rect.origin.x + shell::TAB_PADDING,
                    rect.origin.y + (rect.size.height - 16.0) / 2.0,
                    16.0,
                    16.0,
                ),
                strip,
                logo,
            );
        } else if let Some(path) = item.path.as_deref() {
            crate::file_icons::draw_path(
                scene,
                viewport,
                Rect::new(
                    rect.origin.x + shell::TAB_PADDING,
                    rect.origin.y + (rect.size.height - crate::file_icons::SIZE) / 2.0,
                    crate::file_icons::SIZE,
                    crate::file_icons::SIZE,
                ),
                path,
                theme,
            );
        }
        let text = Rect::new(
            rect.origin.x + shell::TAB_PADDING + mark_room,
            rect.origin.y + 7.0,
            (rect.size.width - shell::TAB_PADDING * 2.0 - shell::CLOSE_ROOM - mark_room).max(1.0),
            20.0,
        );
        if let Some(mark) = mark {
            icons::draw(
                scene,
                viewport,
                Rect::new(
                    rect.origin.x + shell::TAB_PADDING,
                    rect.origin.y + 9.0,
                    14.0,
                    14.0,
                ),
                mark,
                if item.active {
                    theme.window.tab_active_foreground
                } else {
                    theme.window.tab_inactive_foreground
                },
            );
        }
        scene.push_text(
            item.title.clone(),
            text,
            TextStyle {
                clip: viewport,
                color: if item.active {
                    theme.window.tab_active_foreground
                } else {
                    theme.window.tab_inactive_foreground
                },
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        if let Some(marker) = item.dirty_marker {
            crate::icons::draw(
                scene,
                viewport,
                marker,
                crate::icons::Icon::CircleFilled,
                theme.window.focus_border,
            );
        }
        // The way to close the tab is on the tab: a tab without a visible
        // close button is a tab a person closes by hunting for the key.
        crate::icons::draw(
            scene,
            viewport,
            item.close,
            crate::icons::Icon::Close,
            theme.window.tab_close_foreground,
        );
    }
}

/// Draws the question the window is asking.
///
/// The question is drawn over everything else, because a question that can be
/// missed is not a question.
pub(crate) fn push_prompt(
    scene: &mut FrameScene,
    viewport: Rect,
    text: &str,
    measurer: &mut dyn mobius_ui::TextMeasurer,
    theme: &theme::Palette,
) {
    let (title, actions) = prompt_parts(text);
    let layout = prompt_dialog_layout(viewport, &actions, measurer);
    let panel = crate::button_ui::rect(layout.panel_bounds());
    let title_bounds = crate::button_ui::rect(layout.title_bounds());
    let body = crate::button_ui::rect(layout.body_bounds());

    scene.push_overlay_quad(
        viewport,
        Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.58,
        },
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(
            panel.origin.x + 4.0,
            panel.origin.y + 6.0,
            panel.size.width,
            panel.size.height,
        ),
        Color {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.32,
        },
        viewport,
    );
    scene.push_overlay_quad(panel, theme.window.widget_background, viewport);
    for edge in [
        Rect::new(panel.origin.x, panel.origin.y, panel.size.width, 1.0),
        Rect::new(panel.origin.x, panel.max_y() - 1.0, panel.size.width, 1.0),
        Rect::new(panel.origin.x, panel.origin.y, 1.0, panel.size.height),
        Rect::new(panel.max_x() - 1.0, panel.origin.y, 1.0, panel.size.height),
    ] {
        scene.push_overlay_quad(edge, theme.window.widget_border, viewport);
    }
    scene.push_overlay_quad(
        Rect::new(panel.origin.x, panel.origin.y, 3.0, panel.size.height),
        theme.window.focus_border,
        viewport,
    );
    scene.push_text(
        title.to_owned(),
        title_bounds,
        TextStyle {
            clip: viewport,
            color: theme.window.panel_title_active_foreground,
            font_size: 16.0,
            line_height: title_bounds.size.height,
            family: TextFamily::SansSerif,
        },
    );
    scene.push_text(
        "请选择如何处理，然后再关闭。".to_owned(),
        body,
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: body.size.height,
            family: TextFamily::SansSerif,
        },
    );
    for (index, label) in actions.iter().enumerate() {
        let Some(bounds) = layout.action_bounds(index) else {
            continue;
        };
        let bounds = crate::button_ui::rect(bounds);
        let measured = measurer.measure(label, 12.0);
        let button = crate::button_ui::layout(
            bounds,
            [measured.width, 18.0],
            None,
            [12.0, 7.0],
            0.0,
            mobius_ui::button::ButtonAlignment::Center,
        );
        let primary = index == 0;
        scene.push_overlay_quad(
            bounds,
            if primary {
                theme.window.focus_border
            } else {
                theme.window.button_background
            },
            viewport,
        );
        scene.push_overlay_text(
            (*label).to_owned(),
            crate::button_ui::rect(button.label_bounds()),
            TextStyle {
                clip: bounds,
                color: if primary {
                    theme.window.editor_background
                } else {
                    theme.window.button_foreground
                },
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

pub(crate) fn prompt_action_at(
    viewport: Rect,
    text: &str,
    point: Point,
    measurer: &mut dyn mobius_ui::TextMeasurer,
) -> Option<char> {
    let (_, actions) = prompt_parts(text);
    let layout = prompt_dialog_layout(viewport, &actions, measurer);
    let index = layout.action_at([point.x, point.y])?;
    actions
        .get(index)?
        .chars()
        .find(|character| character.is_ascii_alphabetic())
        .map(|character| character.to_ascii_lowercase())
}

fn prompt_parts(text: &str) -> (&str, Vec<&str>) {
    let mut lines = text.lines();
    let title = lines.next().unwrap_or("需要确认");
    let actions = lines
        .flat_map(|line| line.split(" · "))
        .filter(|label| !label.trim().is_empty())
        .collect();
    (title, actions)
}

fn prompt_dialog_layout(
    viewport: Rect,
    actions: &[&str],
    measurer: &mut dyn mobius_ui::TextMeasurer,
) -> mobius_ui::dialog::DialogLayout {
    let action_widths: Vec<f32> = actions
        .iter()
        .map(|label| {
            let measured = measurer.measure(label, 12.0);
            mobius_ui::button::ButtonLayout::ideal_size(
                [measured.width, 18.0],
                None,
                [12.0, 7.0],
                0.0,
            )[0]
        })
        .collect();
    let style = mobius_ui::dialog::DialogStyle {
        preferred_width: 600.0,
        max_width: 720.0,
        title_height: 30.0,
        footer_height: 32.0,
        ..Default::default()
    };
    mobius_ui::dialog::DialogLayout::new(
        [
            viewport.origin.x,
            viewport.origin.y,
            viewport.size.width,
            viewport.size.height,
        ],
        28.0,
        &action_widths,
        style,
    )
}

#[cfg(test)]
mod prompt_tests {
    use super::*;

    #[test]
    fn every_visible_close_action_can_be_clicked() {
        let viewport = Rect::new(0.0, 0.0, 1200.0, 800.0);
        let text = "这个标签有未保存的修改。\nS 保存并关闭 · D 不保存直接关闭 · Esc 取消";
        let mut measurer = mobius_ui::MonospaceMeasurer::new(7.0);
        let (_, actions) = prompt_parts(text);
        let layout = prompt_dialog_layout(viewport, &actions, &mut measurer);
        let letters: Vec<_> = (0..actions.len())
            .map(|index| {
                let [x, y, width, height] = layout.action_bounds(index).unwrap();
                prompt_action_at(
                    viewport,
                    text,
                    Point {
                        x: x + width / 2.0,
                        y: y + height / 2.0,
                    },
                    &mut measurer,
                )
                .unwrap()
            })
            .collect();
        assert_eq!(letters, ['s', 'd', 'e']);
    }
}

/// The place a page of the editor takes in a column.
///
/// The page fills the column under the strip of tabs: it has no line numbers
/// and no path above it, the way the settings of VS Code have none.
pub(crate) fn page_area(place: &ColumnLayout) -> Rect {
    let top = place.tab_bar.max_y();
    Rect::new(
        place.column.origin.x,
        top,
        place.column.size.width,
        (place.column.max_y() - top).max(1.0),
    )
}

pub(crate) fn preview_area(place: &ColumnLayout) -> Rect {
    Rect::new(
        place.column.origin.x,
        place.body.origin.y,
        place.column.size.width,
        place.body.size.height,
    )
}

/// The place the find bar in the corner of the editor body.
///
/// The bar is flush with the right edge of the body, so that the text it
/// covers is exactly the text under it.
/// The place of the find bar in the corner of the editor body.
///
/// The bar is flush with the right edge of the body, so that the text it
/// covers is exactly the text under it.
pub(crate) fn find_bar_rect(body: Rect, replacing: bool) -> Rect {
    let width = FIND_BAR_WIDTH.min(body.size.width.max(1.0));
    let height = if replacing {
        FIND_BAR_HEIGHT_REPLACING
    } else {
        FIND_BAR_HEIGHT
    };
    Rect::new(
        body.origin.x + body.size.width - width,
        body.origin.y + 8.0,
        width,
        height,
    )
}

/// The width of the find bar.
pub(crate) const FIND_BAR_WIDTH: f32 = 520.0;
/// The height of the find bar when it only finds.
pub(crate) const FIND_BAR_HEIGHT: f32 = 86.0;
/// The height of the find bar when it replaces as well as finds.
pub(crate) const FIND_BAR_HEIGHT_REPLACING: f32 = 112.0;

/// The rule of the search that a button of the find bar turns on and off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FindRule {
    /// The case of the letters counts.
    Case,
    /// The text has to be a whole word.
    WholeWord,
    /// The text that is looked for is a regular expression.
    Regex,
}

/// The buttons of the find bar that turn the rules of the search on and off.
///
/// They stand in a row next to the box the text is written in, the way they
/// stand in the search panel of the side bar: the same rules, in the same
/// place, so that the two ways of finding text do not disagree.
pub(crate) fn find_rule_buttons(body: Rect, replacing: bool) -> [(Rect, FindRule); 3] {
    let bar = find_bar_rect(body, replacing);
    let left = bar.origin.x + 400.0;
    let top = bar.origin.y + 8.0;
    [
        (Rect::new(left, top, 26.0, 24.0), FindRule::Case),
        (Rect::new(left + 30.0, top, 26.0, 24.0), FindRule::WholeWord),
        (Rect::new(left + 60.0, top, 26.0, 24.0), FindRule::Regex),
    ]
}

/// Which rule of the search the click is on, if it is on one.
pub(crate) fn find_rule_at(body: Rect, replacing: bool, point: Point) -> Option<FindRule> {
    find_rule_buttons(body, replacing)
        .into_iter()
        .find(|(rect, _)| crate::button_ui::hit(*rect, point))
        .map(|(_, rule)| rule)
}

/// Draws the find bar in the corner of the editor body.
pub(crate) fn push_find_bar(
    scene: &mut FrameScene,
    size: Size,
    body: Rect,
    find: Option<&FindBar>,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
    translator: &i18n::Translator,
) {
    let Some(find) = find else {
        return;
    };
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let bar = find_bar_rect(body, find.replacing());
    let width = bar.size.width;
    let height = bar.size.height;

    scene.push_overlay_quad(bar, theme.window.list_background, viewport);
    scene.push_overlay_quad(
        Rect::new(bar.origin.x, bar.origin.y, bar.size.width, 1.0),
        theme.window.input_border,
        viewport,
    );

    let field_width = (bar.size.width - 232.0).max(1.0);
    let query_field = Rect::new(bar.origin.x + 12.0, bar.origin.y + 10.0, field_width, 24.0);
    push_find_field(
        scene,
        viewport,
        query_field,
        find.query(),
        find.caret(FindField::Query),
        find.selection(FindField::Query),
        find.field() == FindField::Query,
        translator.t("find.title"),
        measurer,
        theme,
    );
    if find.replacing() {
        let replacement_field =
            Rect::new(bar.origin.x + 12.0, bar.origin.y + 40.0, field_width, 24.0);
        push_find_field(
            scene,
            viewport,
            replacement_field,
            find.replacement(),
            find.caret(FindField::Replacement),
            find.selection(FindField::Replacement),
            find.field() == FindField::Replacement,
            translator.t("find.replace"),
            measurer,
            theme,
        );
    }

    // The buttons that turn the rules of the search on and off. The rule
    // that is on is drawn in the colour of the caret: the person has to see
    // which rules are in force.
    for (place, rule) in find_rule_buttons(body, find.replacing()) {
        let on = match rule {
            FindRule::Case => find.case_sensitive(),
            FindRule::WholeWord => find.whole_word(),
            FindRule::Regex => find.regex(),
        };
        let icon = match rule {
            FindRule::Case => crate::icons::Icon::CaseSensitive,
            FindRule::WholeWord => crate::icons::Icon::WholeWord,
            FindRule::Regex => crate::icons::Icon::Regex,
        };
        push_find_rule_button(scene, viewport, place, icon, on, theme);
    }

    // How many matches were found.
    let status = Rect::new(
        bar.origin.x + 12.0 + field_width + 8.0,
        bar.origin.y + 12.0,
        (width - field_width - 140.0).max(1.0),
        20.0,
    );
    scene.push_overlay_text(
        find.status(translator),
        status,
        TextStyle {
            clip: status,
            color: theme.window.text_quiet,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
    let hints = Rect::new(
        bar.origin.x + 12.0,
        bar.origin.y + height - 22.0,
        (width - 24.0).max(1.0),
        18.0,
    );
    scene.push_overlay_text(
        translator.t("find.editor_shortcuts"),
        hints,
        TextStyle {
            clip: viewport,
            color: theme.window.text_faint,
            font_size: 12.0,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// Draws one of the buttons of the find bar that turn a rule on and off.
///
/// The rule that is on is drawn in the colour of the caret, the rule that is
/// off in the quiet colour of the border: the person has to see which rules
/// are in force.
pub(crate) fn push_find_rule_button(
    scene: &mut FrameScene,
    viewport: Rect,
    place: Rect,
    icon: crate::icons::Icon,
    on: bool,
    theme: &theme::Palette,
) {
    let button = crate::button_ui::layout(
        place,
        [0.0; 2],
        Some([16.0, 16.0]),
        [0.0; 2],
        0.0,
        mobius_ui::button::ButtonAlignment::Center,
    );
    scene.push_overlay_quad(place, theme.window.list_background, viewport);
    let border = if on {
        theme.window.focus_border
    } else {
        theme.window.input_border
    };
    scene.push_overlay_quad(
        Rect::new(place.origin.x, place.origin.y, place.size.width, 2.0),
        border,
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(
            place.origin.x,
            place.origin.y + place.size.height - 2.0,
            place.size.width,
            2.0,
        ),
        border,
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(place.origin.x, place.origin.y, 2.0, place.size.height),
        border,
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(
            place.origin.x + place.size.width - 2.0,
            place.origin.y,
            2.0,
            place.size.height,
        ),
        border,
        viewport,
    );
    crate::icons::draw_overlay(
        scene,
        viewport,
        crate::button_ui::rect(button.icon_bounds().expect("the find rule has an icon")),
        icon,
        if on {
            theme.window.list_foreground
        } else {
            theme.window.text_faint
        },
    );
}

/// Draws one field of the find bar.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_find_field(
    scene: &mut FrameScene,
    viewport: Rect,
    field: Rect,
    text: &str,
    caret: usize,
    selection: std::ops::Range<usize>,
    active: bool,
    placeholder: &str,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    scene.push_overlay_quad(field, theme.window.input_background, viewport);
    scene.push_overlay_quad(
        Rect::new(field.origin.x, field.origin.y, field.size.width, 1.0),
        if active {
            theme.window.focus_border
        } else {
            theme.window.input_border
        },
        viewport,
    );
    let empty = text.is_empty();
    let shown = if empty { placeholder } else { text };
    let metrics = measurer.measure(text, 14.0);
    let layout = mobius_ui::text_input::TextInputLayout::new(
        [
            field.origin.x,
            field.origin.y,
            field.size.width,
            field.size.height,
        ],
        &metrics,
        caret,
        20.0,
        [6.0, 2.0],
        None,
        0.0,
    );
    let origin = layout.text_origin();
    let text_viewport = layout.text_viewport();
    if active && let Some(selection) = layout.selection_rect(&metrics, selection, 20.0) {
        scene.push_overlay_quad(
            Rect::new(selection[0], selection[1], selection[2], selection[3]),
            theme.window.editor_selection_background,
            field,
        );
    }
    scene.push_overlay_text(
        shown.to_owned(),
        Rect::new(
            origin[0],
            origin[1],
            metrics.width.max(text_viewport[2]),
            text_viewport[3],
        ),
        TextStyle {
            clip: Rect::new(
                text_viewport[0],
                text_viewport[1],
                text_viewport[2],
                text_viewport[3],
            ),
            color: if empty {
                theme.window.text_ghost
            } else {
                theme.window.input_foreground
            },
            font_size: 14.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    if active {
        let caret = layout.caret_rect(1.5, 16.0);
        scene.push_overlay_quad(
            Rect::new(caret[0], caret[1] + 2.0, caret[2], caret[3]),
            theme.window.focus_border,
            field,
        );
    }
}

/// The place of the box that asks for the new name.
///
/// The box sits in the top left corner of the body: it is in the way of
/// nothing, and it is where the eye goes first when it is told to rename
/// something.
/// The height of the box that asks for a name, a command or a message.
///
/// It holds the question, the field the answer is typed into and the keys
/// that answer it.
pub(crate) const RENAME_BOX_HEIGHT: f32 = 86.0;

pub(crate) fn rename_box_rect(body: Rect) -> Rect {
    let width = 380.0f32.min(body.size.width.max(1.0));
    Rect::new(
        body.origin.x + 8.0,
        body.origin.y + 8.0,
        width,
        RENAME_BOX_HEIGHT,
    )
}

/// How many places of a rename are written down in the preview.
pub(crate) const SHOWN_CHANGES: usize = 10;

/// Draws the difference of a rename that waits for the user to say yes.
///
/// The panel is in the middle of the body: the difference is the thing the
/// person has to look at before the name is changed.
///
/// The places that change in the file that is open are the ones that are
/// written down. The other files are counted in the heading: their text is
/// on the disk, and the editor does not read the disk to draw a preview.
pub(crate) fn push_rename_preview(
    scene: &mut FrameScene,
    viewport: Rect,
    body: Rect,
    preview: Option<&RenamePreview>,
    theme: &theme::Palette,
) {
    let Some(preview) = preview else {
        return;
    };
    let width = 560.0f32.min(body.size.width.max(1.0));
    let height = 260.0f32.min(body.size.height.max(1.0));
    let rect = Rect::new(
        body.origin.x + (body.size.width - width) / 2.0,
        body.origin.y + (body.size.height - height) / 2.0,
        width,
        height,
    );
    scene.push_overlay_quad(rect, theme.window.panel_background, viewport);
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );
    let heading = format!(
        "把 {} 改成 {} · {} 个文件，{} 处",
        preview.request.old_name,
        preview.request.new_name,
        preview.summary.files.len(),
        preview.summary.places
    );
    scene.push_overlay_text(
        heading,
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 10.0,
            (rect.size.width - 24.0).max(1.0),
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.text_primary,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
    if preview.changes.is_empty() {
        scene.push_overlay_text(
            "这个文件里没有地方要改",
            Rect::new(
                rect.origin.x + 12.0,
                rect.origin.y + 34.0,
                (rect.size.width - 24.0).max(1.0),
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.description_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    } else {
        let shown = preview.changes.len().min(SHOWN_CHANGES);
        for (index, change) in preview.changes.iter().take(shown).enumerate() {
            scene.push_overlay_text(
                change.line(),
                Rect::new(
                    rect.origin.x + 12.0,
                    rect.origin.y + 34.0 + index as f32 * 18.0,
                    (rect.size.width - 24.0).max(1.0),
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
        }
        if preview.changes.len() > SHOWN_CHANGES {
            scene.push_overlay_text(
                format!("…还有 {} 处", preview.changes.len() - SHOWN_CHANGES),
                Rect::new(
                    rect.origin.x + 12.0,
                    rect.origin.y + 34.0 + shown as f32 * 18.0,
                    (rect.size.width - 24.0).max(1.1),
                    20.0,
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
    }
    scene.push_overlay_text(
        "回车才改，Esc 取消",
        Rect::new(
            rect.origin.x + 12.0,
            rect.max_y() - 24.0,
            (rect.size.width - 24.0).max(1.0),
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.text_muted,
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );
}

pub(crate) fn extension_install_rect(body: Rect) -> Rect {
    let width = 460.0f32.min((body.size.width - 16.0).max(1.0));
    Rect::new(
        body.max_x() - width - 8.0,
        body.origin.y + 8.0,
        width,
        RENAME_BOX_HEIGHT,
    )
}

/// Draws the box that asks for the new name.
pub(crate) fn push_rename_box(
    scene: &mut FrameScene,
    size: Size,
    body: Rect,
    rename: Option<&RenameBox>,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    let Some(rename) = rename else {
        return;
    };
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    draw_rename_box(
        scene,
        viewport,
        rename_box_rect(body),
        rename,
        measurer,
        theme,
    );
}

/// Draws the box that asks for a name, a command, a message or a path.
///
/// The box floats over the document, so everything in it — the ground, the
/// borders and the words — is drawn in the layer that comes after the text of
/// the window. A box whose ground is drawn before the text has the text of the
/// document painted over it, which is what a box that is not there looks like.
pub(crate) fn draw_rename_box(
    scene: &mut FrameScene,
    viewport: Rect,
    box_: Rect,
    rename: &RenameBox,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    // The ground and the borders. The top line takes the colour that says the
    // box has the keyboard, the way the border of the input of the AI
    // conversation does.
    scene.push_overlay_quad(box_, theme.window.widget_background, viewport);
    scene.push_overlay_quad(
        Rect::new(box_.origin.x, box_.origin.y, box_.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(box_.origin.x, box_.max_y() - 1.0, box_.size.width, 1.0),
        theme.window.panel_border,
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(box_.origin.x, box_.origin.y, 1.0, box_.size.height),
        theme.window.panel_border,
        viewport,
    );
    scene.push_overlay_quad(
        Rect::new(box_.max_x() - 1.0, box_.origin.y, 1.0, box_.size.height),
        theme.window.panel_border,
        viewport,
    );

    // What the box is asking for, on a line of its own: the field is for the
    // answer, and an answer that stands beside the question is read twice.
    let label = rename.title();
    scene.push_overlay_text(
        label,
        Rect::new(
            box_.origin.x + 12.0,
            box_.origin.y + 9.0,
            (box_.size.width - 24.0).max(1.0),
            18.0,
        ),
        TextStyle {
            clip: box_,
            color: theme.window.text_quiet,
            font_size: 12.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );

    // The field the answer is typed into.
    let field = Rect::new(
        box_.origin.x + 12.0,
        box_.origin.y + 33.0,
        (box_.size.width - 24.0).max(1.0),
        26.0,
    );
    scene.push_overlay_quad(field, theme.window.input_background, box_);
    scene.push_overlay_quad(
        Rect::new(field.origin.x, field.origin.y, field.size.width, 1.0),
        theme.window.focus_border,
        box_,
    );
    scene.push_overlay_quad(
        Rect::new(field.origin.x, field.max_y() - 1.0, field.size.width, 1.0),
        theme.window.input_border,
        box_,
    );
    scene.push_overlay_quad(
        Rect::new(field.origin.x, field.origin.y, 1.0, field.size.height),
        theme.window.input_border,
        box_,
    );
    scene.push_overlay_quad(
        Rect::new(field.max_x() - 1.0, field.origin.y, 1.0, field.size.height),
        theme.window.input_border,
        box_,
    );

    let text = rename.text();
    let before = text.get(..rename.caret().min(text.len())).unwrap_or("");
    let width_before = measurer.measure(before, 14.0).width;
    scene.push_overlay_text(
        text.to_owned(),
        Rect::new(
            field.origin.x + 8.0,
            field.origin.y + 3.0,
            (field.size.width - 16.0).max(1.0),
            20.0,
        ),
        TextStyle {
            clip: field,
            color: theme.window.input_foreground,
            font_size: 14.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    // The caret stands where the user put it, not at the end of the name.
    scene.push_overlay_quad(
        Rect::new(
            field.origin.x + 8.0 + width_before + 1.0,
            field.origin.y + 5.0,
            1.5,
            16.0,
        ),
        theme.window.editor_cursor_foreground,
        field,
    );

    // The keys that answer the box: a box that asks something says how it is
    // answered, or the person tries the keys the box does not take.
    scene.push_overlay_text(
        "Enter 确认 · Esc 取消".to_owned(),
        Rect::new(
            box_.origin.x + 12.0,
            box_.origin.y + 64.0,
            (box_.size.width - 24.0).max(1.0),
            16.0,
        ),
        TextStyle {
            clip: box_,
            color: theme.window.text_dim,
            font_size: 10.5,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        },
    );
}

/// The height of one row of the list of the roots of the workspace.
pub(crate) const ROOT_ROW_HEIGHT: f32 = 22.0;

/// The height of one row of the list that floats over the body.
pub(crate) const LIST_ROW_HEIGHT: f32 = 30.0;

/// The place of the list that floats over the body.
///
/// The list sits in the top left corner of the body, the way the other boxes
/// do: it is in the way of nothing.
pub(crate) fn list_box_rect(body: Rect, rows: usize) -> Rect {
    let width = 460.0f32.min(body.size.width.max(1.0));
    let height = 40.0 + rows as f32 * LIST_ROW_HEIGHT;
    Rect::new(body.origin.x + 8.0, body.origin.y + 8.0, width, height)
}

/// Draws the list that floats over the body.
///
/// The list is for the person to pick one thing: the name of it is written on
/// top, and the name of it is written again under it, because two files may
/// have the same name and it is the path that tells them apart.
pub(crate) fn push_list_box(
    scene: &mut FrameScene,
    size: Size,
    body: Rect,
    list: Option<&ListBox>,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    let Some(list) = list else {
        return;
    };
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let rows = list.items().len();
    let rect = list_box_rect(body, rows);

    scene.push_overlay_quad(rect, theme.window.list_background, viewport);
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );

    // The question, in a quieter colour.
    let label = list.title();
    let label_width = measurer.measure(label, 13.0).width;
    scene.push_overlay_text(
        label.to_owned(),
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 11.0,
            label_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    for (index, item) in list.items().iter().enumerate() {
        let y = rect.origin.y + 38.0 + index as f32 * LIST_ROW_HEIGHT;
        // The one that is picked has a colour of its own: which one is
        // something a person has to see.
        if index == list.selected() {
            scene.push_overlay_quad(
                Rect::new(
                    rect.origin.x + 4.0,
                    y,
                    (rect.size.width - 8.0).max(1.0),
                    LIST_ROW_HEIGHT,
                ),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        scene.push_overlay_text(
            item.title.clone(),
            Rect::new(rect.origin.x + 12.0, y + 1.0, rect.size.width - 24.0, 18.0),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        scene.push_overlay_text(
            item.subtitle.clone(),
            Rect::new(rect.origin.x + 12.0, y + 17.0, rect.size.width - 24.0, 14.0),
            TextStyle {
                clip: viewport,
                color: theme.window.text_quiet,
                font_size: 10.5,
                line_height: 14.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}
/// The place of the box that asks which folder of the workspace is taken out.
///
/// The box sits in the top left corner of the body, the way the box that
/// asks for a name does: it is in the way of nothing.
pub(crate) fn root_box_rect(body: Rect, rows: usize) -> Rect {
    let width = 380.0f32.min(body.size.width.max(1.0));
    let height = 40.0 + rows as f32 * ROOT_ROW_HEIGHT;
    Rect::new(body.origin.x + 8.0, body.origin.y + 8.0, width, height)
}

/// The height of one row of the list of the extensions.
pub(crate) const EXTENSION_ROW_HEIGHT: f32 = 30.0;

/// The place of the box that asks which extension is taken away.
///
/// The box sits in the top left corner of the body, the way the other boxes
/// do: it is in the way of nothing.
pub(crate) fn extension_box_rect(body: Rect, rows: usize) -> Rect {
    let width = 460.0f32.min(body.size.width.max(1.0));
    let height = 40.0 + rows as f32 * EXTENSION_ROW_HEIGHT;
    Rect::new(body.origin.x + 8.0, body.origin.y + 8.0, width, height)
}

/// Draws the box that asks which extension is taken away.
///
/// The extensions that are installed are listed, and the one that is picked is
/// the one that goes. The version and the place of each one are written under
/// its name, and an extension of the project is marked: it is not taken away.
pub(crate) fn push_extension_box(
    scene: &mut FrameScene,
    size: Size,
    body: Rect,
    box_: Option<&ExtensionBox>,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    let Some(box_) = box_ else {
        return;
    };
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let items = box_.items();
    let rect = extension_box_rect(body, items.len());

    scene.push_overlay_quad(rect, theme.window.list_background, viewport);
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );

    // The question, in a quieter colour.
    let label = "卸掉哪个扩展？";
    let label_width = measurer.measure(label, 13.0).width;
    scene.push_overlay_text(
        label.to_owned(),
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 11.0,
            label_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    for (index, item) in items.iter().enumerate() {
        let y = rect.origin.y + 38.0 + index as f32 * EXTENSION_ROW_HEIGHT;
        // The one that is picked has a colour of its own: which extension goes
        // is something a person has to see.
        if index == box_.selected() {
            scene.push_overlay_quad(
                Rect::new(
                    rect.origin.x + 4.0,
                    y,
                    (rect.size.width - 8.0).max(1.0),
                    EXTENSION_ROW_HEIGHT,
                ),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        scene.push_overlay_text(
            item.name.clone(),
            Rect::new(rect.origin.x + 12.0, y + 1.0, rect.size.width - 24.0, 18.0),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The version, and whether this one may be taken away. An extension
        // of the project stays: that is said here, not only when it is
        // pressed.
        let detail = if item.removable {
            format!("{} · 卸得掉", item.version)
        } else {
            format!("{} · 工程里的，卸不掉", item.version)
        };
        scene.push_overlay_text(
            detail,
            Rect::new(rect.origin.x + 12.0, y + 17.0, rect.size.width - 24.0, 14.0),
            TextStyle {
                clip: viewport,
                color: if item.removable {
                    theme.window.text_faint
                } else {
                    theme.window.text_soft
                },
                font_size: 11.0,
                line_height: 14.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// The height of one row of the list of the extensions of the markets.
///
/// The row has three lines: the name, what the extension is for, and where it
/// comes from. A row of two lines cannot say all three.
pub(crate) const MARKET_ROW_HEIGHT: f32 = 46.0;

/// The place of the box that lists the extensions of the markets.
///
/// The box sits in the top left corner of the body, the way the other boxes
/// do: it is in the way of nothing.
pub(crate) fn market_box_rect(body: Rect, rows: usize) -> Rect {
    let width = 520.0f32.min(body.size.width.max(1.0));
    let height = 40.0 + rows as f32 * MARKET_ROW_HEIGHT;
    Rect::new(body.origin.x + 8.0, body.origin.y + 8.0, width, height)
}

/// Draws the box that lists the extensions of the markets.
///
/// The extensions of every market are listed, and the one that is picked is
/// the one that is installed. The version, the market it comes from and
/// whether it is already installed are written under its name: a person who
/// does not know an extension cannot tell whether it is worth installing.
pub(crate) fn push_market_box(
    scene: &mut FrameScene,
    size: Size,
    body: Rect,
    box_: Option<&MarketBox>,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    let Some(box_) = box_ else {
        return;
    };
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let items = box_.visible();
    let rect = market_box_rect(body, items.len());

    scene.push_overlay_quad(rect, theme.window.list_background, viewport);
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );

    // The question, in a quieter colour.
    let label = "市场里的扩展";
    let label_width = measurer.measure(label, 13.0).width;
    scene.push_overlay_text(
        label.to_owned(),
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 11.0,
            label_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    // The category the list is narrowed down to: a person has to see which
    // one it is, or a list of a few extensions looks like the whole market.
    let category = match box_.category() {
        Some(one) => format!("分类：{one}"),
        None => "分类：全部".to_owned(),
    };
    let category_width = measurer.measure(category.as_str(), 13.0).width;
    scene.push_overlay_text(
        category,
        Rect::new(
            rect.origin.x + 20.0 + label_width,
            rect.origin.y + 11.0,
            category_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.list_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    // What is being looked for, right after the category: it is what narrows
    // the list down, and it has to be seen while it is being written.
    let mut after = rect.origin.x + 28.0 + label_width + category_width;
    if !box_.filter().is_empty() {
        let filter_width = measurer.measure(box_.filter(), 13.0).width;
        scene.push_overlay_text(
            box_.filter().to_owned(),
            Rect::new(after, rect.origin.y + 11.0, filter_width + 4.0, 20.0),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: 13.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
        after += filter_width + 8.0;
    }
    // How many of them are left: a person who filtered for something and
    // sees nothing should know that there is nothing, not that the
    // market is empty.
    if !box_.filter().is_empty() || box_.category().is_some() {
        scene.push_overlay_text(
            format!("（{} / {}）", items.len(), box_.count()),
            Rect::new(
                after,
                rect.origin.y + 11.0,
                (rect.origin.x + rect.size.width - 8.0 - after).max(1.0),
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.text_faint,
                font_size: 11.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    for (index, item) in items.iter().enumerate() {
        let y = rect.origin.y + 38.0 + index as f32 * MARKET_ROW_HEIGHT;
        // The one that is picked has a colour of its own: which extension is
        // installed is something a person has to see.
        if index == box_.selected() {
            scene.push_overlay_quad(
                Rect::new(
                    rect.origin.x + 4.0,
                    y,
                    (rect.size.width - 8.0).max(1.0),
                    MARKET_ROW_HEIGHT,
                ),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        scene.push_overlay_text(
            item.name.clone(),
            Rect::new(rect.origin.x + 12.0, y + 1.0, rect.size.width - 24.0, 18.0),
            TextStyle {
                clip: viewport,
                color: theme.window.list_foreground,
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // What the extension is for: a person who does not know it cannot
        // tell whether it is worth installing.
        if !item.description.is_empty() {
            scene.push_overlay_text(
                item.description.clone(),
                Rect::new(rect.origin.x + 12.0, y + 18.0, rect.size.width - 24.0, 14.0),
                TextStyle {
                    clip: viewport,
                    color: theme.window.text_faint,
                    font_size: 11.0,
                    line_height: 14.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        // The version, the market it comes from, and whether it is already
        // there.
        let state = match item.state {
            MarketState::NotInstalled => "还没装",
            MarketState::Installing => "正在装…",
            MarketState::Installed => "装好了",
            MarketState::Upgradable => "可升级",
            MarketState::Upgrading => "正在升级…",
            MarketState::Downgradable => "可降级",
            MarketState::Downgrading => "正在降级…",
        };
        // The version that is installed and the version of the market are
        // written next to each other: a person has to see what the upgrade
        // or the downgrade brings before they do it.
        let version = match (&item.installed_version, item.state) {
            (
                Some(old),
                MarketState::Upgradable
                | MarketState::Upgrading
                | MarketState::Downgradable
                | MarketState::Downgrading,
            ) => {
                format!("{old} → {}", item.version)
            }
            _ => item.version.clone(),
        };
        let mut detail = format!("{version} · {} · {state}", short_market(&item.market));
        // The categories the market says it is in: a person who is looking
        // for one of them has to see where this one stands.
        if !item.categories.is_empty() {
            detail.push_str(" · ");
            detail.push_str(&item.categories.join("、"));
        }
        scene.push_overlay_text(
            detail,
            Rect::new(rect.origin.x + 12.0, y + 32.0, rect.size.width - 24.0, 14.0),
            TextStyle {
                clip: viewport,
                color: if item.state == MarketState::Installed {
                    theme.window.text_soft
                } else {
                    theme.window.text_faint
                },
                font_size: 11.0,
                line_height: 14.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

/// The market of an extension, in the few words that say which one it is.
///
/// A long address is cut down to the host or to the name of the file: the
/// person has to be able to tell two markets apart, not to read an address.
pub(crate) fn short_market(market: &str) -> String {
    let trimmed = market.trim();
    if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        return trimmed
            .split_once("://")
            .and_then(|(_, rest)| rest.split('/').next())
            .unwrap_or(trimmed)
            .to_owned();
    }
    trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed)
        .to_owned()
}

/// Draws the box that asks which folder of the workspace is taken out.
///
/// The roots of the workspace are listed, and the one that is picked is the
/// one that goes. The path of each one is written under its name: two
/// folders may have the same name, and it is the path that tells them
/// apart.
pub(crate) fn push_root_box(
    scene: &mut FrameScene,
    size: Size,
    body: Rect,
    box_: Option<&RootBox>,
    measurer: &mut dyn TextMeasurer,
    theme: &theme::Palette,
) {
    let Some(box_) = box_ else {
        return;
    };
    let viewport = Rect::new(0.0, 0.0, size.width, size.height);
    let roots = box_.roots();
    let rect = root_box_rect(body, roots.len());

    scene.push_overlay_quad(rect, theme.window.list_background, viewport);
    scene.push_overlay_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.focus_border,
        viewport,
    );

    // The question, in a quieter colour.
    let label = "拿掉哪个文件夹？";
    let label_width = measurer.measure(label, 13.0).width;
    scene.push_overlay_text(
        label.to_owned(),
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 11.0,
            label_width + 4.0,
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: theme.window.description_foreground,
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );

    for (index, root) in roots.iter().enumerate() {
        let y = rect.origin.y + 38.0 + index as f32 * ROOT_ROW_HEIGHT;
        // The one that is picked has a colour of its own: which folder goes
        // is something a person has to see.
        if index == box_.selected() {
            scene.push_overlay_quad(
                Rect::new(
                    rect.origin.x + 4.0,
                    y,
                    (rect.size.width - 8.0).max(1.0),
                    ROOT_ROW_HEIGHT,
                ),
                theme.window.list_active_selection_background,
                viewport,
            );
        }
        scene.push_overlay_text(
            root.name.clone(),
            Rect::new(rect.origin.x + 12.0, y + 1.0, rect.size.width - 24.0, 20.0),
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

/// Draws the output panel of the task.
///
/// The panel says what the task was asked to do and what it is doing now,
/// and under that the lines the task has said, the newest at the bottom.
/// When the task takes input, the line that is being typed is under them.
pub(crate) fn push_task_panel(
    scene: &mut FrameScene,
    rect: Rect,
    panel: &TaskPanel<'_>,
    measurer: &mut RendererMeasurer,
    theme: &theme::Palette,
) {
    let viewport = rect;
    scene.push_quad(rect, theme.window.panel_background, viewport);
    scene.push_quad(
        Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
        theme.window.panel_border,
        viewport,
    );

    let failed = TaskPanel::is_failure(panel.state);
    let title = format!("{} · {}", panel.title, TaskPanel::state_text(panel.state));
    let title_width = measurer.measure(&title, 13.0).width;
    scene.push_text(
        title,
        Rect::new(
            rect.origin.x + 12.0,
            rect.origin.y + 8.0,
            (rect.size.width - 24.0).max(1.0),
            20.0,
        ),
        TextStyle {
            clip: viewport,
            color: if failed {
                theme.window.git_deleted
            } else {
                theme.window.text_quiet
            },
            font_size: 13.0,
            line_height: 18.0,
            family: TextFamily::SansSerif,
        },
    );

    // What the shell said about the last command is said out loud, right
    // after the title: the code it finished with, and where the shell is.
    if !panel.shell_note.is_empty() {
        scene.push_text(
            panel.shell_note.to_owned(),
            Rect::new(
                rect.origin.x + 12.0 + title_width + 14.0,
                rect.origin.y + 9.0,
                (rect.size.width - title_width - 40.0).max(1.0),
                18.0,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.text_dim,
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    // The row of the terminals, when there is more than one: it says how
    // many shells there are, and which one is the one that is shown.
    let tabs_height = if panel.terminals.len() > 1 {
        bottom_panel::TERMINAL_ROW
    } else {
        0.0
    };
    for (index, tab) in panel.terminals.iter().enumerate() {
        let place = bottom_panel::the_terminal_tab(rect, index, panel.terminals.len());
        let picked = index == panel.active_terminal;
        if picked {
            scene.push_quad(
                Rect::new(place.origin.x, place.max_y() - 2.0, place.size.width, 2.0),
                theme.window.focus_border,
                viewport,
            );
        }
        let label = if tab.running {
            format!("{} {}", tab.number, tab.label)
        } else {
            format!("{} {}（结束了）", tab.number, tab.label)
        };
        scene.push_text(
            label,
            Rect::new(
                place.origin.x + 4.0,
                place.origin.y + 1.0,
                (place.size.width - 8.0).max(1.0),
                18.0,
            ),
            TextStyle {
                clip: viewport,
                color: if picked {
                    theme.window.text_strong
                } else {
                    theme.window.text_muted
                },
                font_size: 12.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    // The lines the task has said, the newest at the bottom.
    let height = 18.0;
    // The room the lines have is smaller when there is a line being typed
    // under them.
    let taken = if panel.input.is_some() { 28.0 } else { 0.0 };
    let room = ((rect.size.height - 44.0 - taken - tabs_height) / height)
        .floor()
        .max(1.0) as usize;
    let shown = panel.lines.len().min(room);
    let first = panel.lines.len() - shown;
    for (index, line) in panel.lines.iter().skip(first).enumerate() {
        let y = rect.origin.y + 32.0 + tabs_height + index as f32 * height;
        scene.push_text(
            line.clone(),
            Rect::new(
                rect.origin.x + 12.0,
                y,
                (rect.size.width - 24.0).max(1.0),
                height,
            ),
            TextStyle {
                clip: viewport,
                color: theme.window.text_quiet,
                font_size: 13.0,
                line_height: 18.0,
                family: if panel.terminal {
                    TextFamily::Monospace
                } else {
                    TextFamily::SansSerif
                },
            },
        );
    }

    // The line that is being typed into the task.
    if let Some((row, column)) = panel.terminal_cursor
        && panel.focused
        && let Some(row) = usize::from(row).checked_sub(first)
        && row < shown
    {
        let cell_width = measurer.monospace_cell_width(13.0);
        scene.push_quad(
            Rect::new(
                rect.origin.x + 12.0 + f32::from(column) * cell_width,
                rect.origin.y + 32.0 + tabs_height + row as f32 * height,
                2.0,
                height,
            ),
            theme.window.text_quiet,
            rect,
        );
    }
    if let Some(input) = panel.input {
        let y = rect.origin.y + rect.size.height - 26.0;
        let prompt = "> ";
        let text = input.text();
        scene.push_text(
            format!("{prompt}{text}"),
            Rect::new(
                rect.origin.x + 12.0,
                y,
                (rect.size.width - 24.0).max(1.0),
                20.0,
            ),
            TextStyle {
                clip: viewport,
                color: if panel.focused {
                    theme.window.list_foreground
                } else {
                    // The keyboard is not here: the line is dimmer.
                    theme.window.text_dim
                },
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The caret stands where the person put it, not at the end.
        if panel.focused {
            let prompt_width = measurer.measure(prompt, 13.0).width;
            let before = measurer.measure(&text[..input.caret()], 13.0).width;
            scene.push_quad(
                Rect::new(
                    rect.origin.x + 12.0 + prompt_width + before,
                    y + 1.0,
                    1.5,
                    16.0,
                ),
                theme.window.focus_border,
                rect,
            );
        }
    }
}

pub(crate) fn draw_replace_review(
    scene: &mut FrameScene,
    viewport: Rect,
    review: &ReplaceReview,
    theme: &theme::Palette,
) {
    scene.push_quad(viewport, theme.window.panel_background, viewport);
    let mut row = |y: f32, value: String, color: Color| {
        let rect = Rect::new(28.0, y, (viewport.size.width - 56.0).max(1.0), 25.0);
        scene.push_text(
            value,
            rect,
            TextStyle {
                clip: rect,
                color,
                font_size: 15.0,
                line_height: 22.0,
                family: TextFamily::SansSerif,
            },
        );
    };
    let foreground = theme.window.list_foreground;
    let accepted = review
        .files
        .iter()
        .map(|file| file.accepted.len())
        .sum::<usize>();
    row(
        36.0,
        format!("全局替换预览 · 已选择 {accepted} 处"),
        foreground,
    );
    let Some(file) = review.files.get(review.file) else {
        row(
            76.0,
            "Enter 应用已选替换 · Esc 取消全部".to_owned(),
            foreground,
        );
        return;
    };
    let (range, replacement) = &file.edits[review.edit];
    let prefix = &file.original[..range.start];
    let suffix = &file.original[range.end..];
    let line = prefix.bytes().filter(|byte| *byte == b'\n').count() + 1;
    let before = prefix.rsplit('\n').next().unwrap_or("");
    let after = suffix.split('\n').next().unwrap_or("");
    row(
        72.0,
        format!(
            "{} · 第 {line} 行 · {}/{}",
            file.path.display(),
            review.edit + 1,
            file.edits.len()
        ),
        foreground,
    );
    let flatten = |value: &str| value.replace('\r', "").replace('\n', "↵");
    row(
        112.0,
        format!(
            "− {}",
            flatten(&format!("{before}{}{after}", &file.original[range.clone()]))
        ),
        theme.window.diff_removed_foreground,
    );
    row(
        145.0,
        format!("+ {}", flatten(&format!("{before}{replacement}{after}"))),
        theme.window.diff_added_foreground,
    );
    row(
        195.0,
        "Enter 选中这一处 · → 跳过 · Esc 取消全部".to_owned(),
        foreground,
    );
}

/// The text the composer of the AI conversation shows, and where the caret
/// stands in it, counted in bytes.
///
/// The composition of the input method goes where the next character would
/// go, and the caret stands after it: the person is still writing that
/// character, and what follows it comes after it.
pub(crate) fn the_question_of_the_composer(input: &RenameBox, preedit: &str) -> (String, usize) {
    let text = input.text();
    let at = input.caret().min(text.len());
    let at = if text.is_char_boundary(at) { at } else { 0 };
    let mut question = String::with_capacity(text.len() + preedit.len());
    question.push_str(&text[..at]);
    question.push_str(preedit);
    let caret = question.len();
    question.push_str(&text[at..]);
    (question, caret)
}

pub(crate) fn agent_composer_bounds(panel: Rect) -> (Rect, Rect) {
    let input = Rect::new(
        panel.origin.x + 12.0,
        panel.max_y() - 92.0,
        (panel.size.width - 24.0).max(1.0),
        72.0,
    );
    let send = Rect::new(input.max_x() - 64.0, input.max_y() - 32.0, 52.0, 24.0);
    (input, send)
}

pub(crate) fn agent_permission_bounds(panel: Rect) -> Option<(Rect, Rect, Rect)> {
    let (composer, _) = agent_composer_bounds(panel);
    let card = Rect::new(
        composer.origin.x,
        composer.origin.y - 94.0,
        composer.size.width,
        86.0,
    );
    if card.origin.y < panel.origin.y + sidebar::TITLE_HEIGHT || card.size.width < 190.0 {
        return None;
    }
    let deny = Rect::new(card.max_x() - 88.0, card.max_y() - 30.0, 78.0, 22.0);
    let allow = Rect::new(deny.origin.x - 100.0, deny.origin.y, 94.0, 22.0);
    Some((card, allow, deny))
}

#[derive(Clone, Copy)]
pub(crate) enum AgentHeaderAction {
    Close,
    Settings,
    History,
    Stop,
}

pub(crate) fn agent_header_actions(
    panel: Rect,
    running: bool,
) -> impl Iterator<Item = (AgentHeaderAction, Rect)> {
    use AgentHeaderAction::*;
    [Close, Settings, History, Stop]
        .into_iter()
        .take(if running { 4 } else { 3 })
        .enumerate()
        .map(move |(index, action)| {
            let x = panel.max_x() - 6.0 - 24.0 * (index as f32 + 1.0);
            (
                action,
                Rect::new(
                    x,
                    panel.origin.y + (sidebar::TITLE_HEIGHT - 22.0) / 2.0,
                    24.0,
                    22.0,
                ),
            )
        })
}

/// Draws the agent panel on the right of the window.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_agent_panel(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    layout: &WindowLayout,
    agent: Option<&AgentSession>,
    agent_error: Option<&str>,
    agent_history_text: Option<&str>,
    conversation: Option<&mobius_agent_ui::conversation::Conversation>,
    links: &std::cell::RefCell<Vec<AgentLink>>,
    input: &RenameBox,
    input_focused: bool,
    caret_visible: bool,
    mode: &str,
    attachment_count: usize,
    // The text of the input method that is not committed yet. It is written at
    // the caret of the box, because that is where the box would put it: a
    // composition that is not shown is a box that looks like it did not hear
    // the keys.
    preedit: &str,
    scroll: &std::cell::Cell<Option<f32>>,
    scroll_limit: &std::cell::Cell<f32>,
    conflict: Option<&ConflictView>,
    theme: &theme::Palette,
    translator: &i18n::Translator,
) {
    let panel = layout.agent_panel;
    let header_height = sidebar::TITLE_HEIGHT;
    let composer_height = 104.0;
    let permission = agent.and_then(|session| session.panel().pending_permission());
    let permission_card = permission.zip(agent_permission_bounds(panel));
    let permission_height = if permission_card.is_some() { 94.0 } else { 0.0 };
    let content = Rect::new(
        panel.origin.x + 16.0,
        panel.origin.y + header_height + 16.0,
        (panel.size.width - 32.0).max(1.0),
        (panel.size.height - header_height - composer_height - permission_height - 24.0).max(1.0),
    );

    push_the_header_of_the_agent(
        scene,
        panel,
        header_height,
        agent,
        agent_error.is_some(),
        theme,
        translator,
    );
    push_the_conversation_of_the_agent(
        scene,
        content,
        agent,
        agent_error,
        agent_history_text,
        conversation,
        links,
        conflict,
        scroll,
        scroll_limit,
        theme,
        translator,
    );
    push_the_composer_of_the_agent(
        scene,
        renderer,
        panel,
        input,
        input_focused,
        caret_visible,
        mode,
        attachment_count,
        preedit,
        theme,
        translator,
    );
    if let Some((permission, (card, allow, deny))) = permission_card {
        scene.push_rounded_quad(card, theme.window.widget_background, panel, 5.0);
        let label = translator.t("panel.agent.permission_title");
        for (text, y, height, color) in [
            (label, 6.0, 16.0, theme.window.text_strong),
            (
                permission.title.as_str(),
                24.0,
                30.0,
                theme.window.text_soft,
            ),
        ] {
            scene.push_text(
                text,
                Rect::new(
                    card.origin.x + 10.0,
                    card.origin.y + y,
                    card.size.width - 20.0,
                    height,
                ),
                TextStyle {
                    clip: card,
                    color,
                    font_size: 12.0,
                    line_height: 15.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        for (key, bounds) in [
            ("panel.agent.allow_once", allow),
            ("panel.agent.deny", deny),
        ] {
            if bounds == allow && permission.option_for("allow_once").is_none() {
                continue;
            }
            let text = translator.t(key);
            let measured = measurer.measure(text, 11.0);
            let button = crate::button_ui::layout(
                bounds,
                [measured.width.ceil().min(bounds.size.width), 16.0],
                None,
                [0.0; 2],
                0.0,
                mobius_ui::button::ButtonAlignment::Center,
            );
            scene.push_rounded_quad(bounds, theme.window.button_background, card, 4.0);
            scene.push_text(
                text,
                crate::button_ui::rect(button.label_bounds()),
                TextStyle {
                    clip: bounds,
                    color: theme.window.button_foreground,
                    font_size: 11.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }
}

/// Draws the head of the panel of the agent.
fn push_the_header_of_the_agent(
    scene: &mut FrameScene,
    panel: Rect,
    header_height: f32,
    agent: Option<&AgentSession>,
    has_error: bool,
    theme: &theme::Palette,
    translator: &i18n::Translator,
) {
    scene.push_quad(panel, theme.window.side_bar_background, panel);
    scene.push_quad(
        Rect::new(panel.origin.x, panel.origin.y, 1.0, panel.size.height),
        theme.window.side_bar_border,
        panel,
    );

    let header = Rect::new(
        panel.origin.x,
        panel.origin.y,
        panel.size.width,
        header_height,
    );
    let running = agent.is_some_and(AgentSession::is_running);
    let actions_left = agent_header_actions(panel, running)
        .last()
        .map_or(panel.max_x(), |(_, rect)| rect.origin.x);
    let status_width = 84.0;
    let status_left = actions_left - status_width - 6.0;
    scene.push_text(
        translator.t("panel.agent.title").to_owned(),
        Rect::new(
            panel.origin.x + 16.0,
            header.origin.y + 6.0,
            (status_left - panel.origin.x - 20.0).max(1.0),
            18.0,
        ),
        TextStyle {
            clip: header,
            color: theme.window.text_strong,
            font_size: 12.0,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        },
    );
    let status = translator
        .t(agent::session_status_key(agent, has_error))
        .to_owned();
    let status_box = Rect::new(status_left, header.origin.y + 6.0, status_width, 18.0);
    for (action, bounds) in agent_header_actions(panel, running) {
        let icon = match action {
            AgentHeaderAction::Close => icons::Icon::Close,
            AgentHeaderAction::Settings => icons::Icon::Settings,
            AgentHeaderAction::History => icons::Icon::History,
            AgentHeaderAction::Stop => icons::Icon::DebugStop,
        };
        icons::draw(
            scene,
            header,
            icons::centered_rect(bounds, 16.0),
            icon,
            theme.window.input_foreground,
        );
    }
    scene.push_quad(
        Rect::new(status_box.origin.x, status_box.origin.y + 6.0, 5.0, 5.0),
        if agent.is_some() {
            theme.window.success_foreground
        } else {
            theme.window.text_dim
        },
        header,
    );
    scene.push_text(
        status,
        Rect::new(
            status_box.origin.x + 11.0,
            status_box.origin.y,
            status_box.size.width - 11.0,
            18.0,
        ),
        TextStyle {
            clip: header,
            color: if agent.is_some() {
                theme.window.text_soft
            } else {
                theme.window.text_muted
            },
            font_size: 10.5,
            line_height: 17.0,
            family: TextFamily::SansSerif,
        },
    );
    scene.push_quad(
        Rect::new(panel.origin.x, header.max_y() - 1.0, panel.size.width, 1.0),
        theme.window.side_bar_border,
        panel,
    );
}

/// Draws the conversation of the agent, or the page that asks for a
/// question.
#[allow(clippy::too_many_arguments)]
fn push_the_conversation_of_the_agent(
    scene: &mut FrameScene,
    content: Rect,
    agent: Option<&AgentSession>,
    agent_error: Option<&str>,
    agent_history_text: Option<&str>,
    conversation: Option<&mobius_agent_ui::conversation::Conversation>,
    links: &std::cell::RefCell<Vec<AgentLink>>,
    conflict: Option<&ConflictView>,
    scroll: &std::cell::Cell<Option<f32>>,
    scroll_limit: &std::cell::Cell<f32>,
    theme: &theme::Palette,
    translator: &i18n::Translator,
) {
    let (body, conversation_started) = match (agent_history_text, agent) {
        (Some(text), _) => (text.to_owned(), true),
        (None, Some(session)) => {
            let panel = session.panel();
            let mut body = String::new();
            if let Some(conversation) = conversation {
                body.push_str(&format!(
                    "{} · {}",
                    conversation.title,
                    conversation.mode.label()
                ));
                if !conversation.model.is_empty() {
                    body.push_str(&format!(" · {}", conversation.model));
                }
                body.push('\n');
            }

            push_the_context_of_the_agent(&mut body, panel, translator);
            push_the_proposals_of_the_agent(&mut body, panel, translator);
            push_the_history_of_the_agent(&mut body, panel, conflict, translator);
            push_the_trace_of_the_agent(&mut body, panel, translator);
            push_the_facts_of_the_agent(&mut body, session, panel, translator);
            if body.is_empty() {
                (String::new(), false)
            } else {
                (body, true)
            }
        }
        (None, None) => {
            if let Some(conversation) =
                conversation.filter(|conversation| !conversation.messages.is_empty())
            {
                let mut body = format!("# {}\n\n{}", conversation.title, conversation.mode.label());
                for message in conversation.active_messages() {
                    let speaker = match message.role {
                        mobius_agent_ui::conversation::MessageRole::User => {
                            translator.t("panel.agent.you")
                        }
                        mobius_agent_ui::conversation::MessageRole::Assistant => "AI",
                        mobius_agent_ui::conversation::MessageRole::System => "System",
                        mobius_agent_ui::conversation::MessageRole::Tool => "Tool",
                    };
                    body.push_str(&format!("\n\n## {speaker}\n{}", message.text));
                }
                (body, true)
            } else {
                match agent_error {
                    Some(error) => (error.to_owned(), true),
                    None => (String::new(), false),
                }
            }
        }
    };

    if conversation_started {
        let base_style = TextStyle {
            clip: content,
            color: if agent.is_none() && agent_error.is_some() && agent_history_text.is_none() {
                theme.window.error_foreground
            } else {
                theme.window.text_soft
            },
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        };
        let blocks = mobius_agent_ui::rich_text::parse(&body);
        links.borrow_mut().clear();
        let rendered: Vec<(RichAgentBlock, f32)> = blocks
            .iter()
            .map(|block| {
                let block = rich_agent_block(block, content, base_style, theme);
                let height =
                    estimated_wrapped_height(&block.0, content.size.width - 12.0, block.1) + 6.0;
                (block, height)
            })
            .collect();
        let height: f32 = rendered.iter().map(|(_, height)| height).sum();
        let limit = (height - content.size.height).max(0.0);
        scroll_limit.set(limit);
        let offset = scroll.get().unwrap_or(limit).min(limit);
        scroll.set((offset < limit).then_some(offset));
        let mut y = content.origin.y - offset;
        for ((text, style, code, target), measured_height) in rendered {
            let block_height = (measured_height - 6.0).max(style.line_height);
            let bounds = Rect::new(content.origin.x, y, content.size.width, block_height + 4.0);
            if bounds.intersection(content).is_some() {
                if code {
                    scene.push_rounded_quad(bounds, theme.window.widget_background, content, 4.0);
                }
                scene.push_text(
                    text,
                    Rect::new(
                        bounds.origin.x + if code { 6.0 } else { 0.0 },
                        bounds.origin.y + 2.0,
                        bounds.size.width - if code { 12.0 } else { 0.0 },
                        block_height,
                    ),
                    style,
                );
                if let Some((path, line)) = target {
                    links.borrow_mut().push(AgentLink { bounds, path, line });
                }
            }
            y += block_height + 6.0;
        }
    } else {
        scroll_limit.set(0.0);
        scroll.set(None);
        let width = content.size.width.min(260.0);
        let x = content.origin.x + (content.size.width - width) / 2.0;
        let y = content.origin.y + ((content.size.height - 76.0) / 2.0).max(0.0);
        scene.push_text(
            translator.t("panel.agent.empty_title").to_owned(),
            Rect::new(x, y, width, 28.0),
            TextStyle {
                clip: content,
                color: theme.window.text_strong,
                font_size: 18.0,
                line_height: 24.0,
                family: TextFamily::SansSerif,
            },
        );
        scene.push_text(
            translator.t("panel.agent.empty_description").to_owned(),
            Rect::new(x, y + 34.0, width, 42.0),
            TextStyle {
                clip: content,
                color: theme.window.text_quiet,
                font_size: 12.0,
                line_height: 20.0,
                family: TextFamily::SansSerif,
            },
        );
    }
}

type RichAgentBlock = (String, TextStyle, bool, Option<(String, Option<usize>)>);

fn estimated_wrapped_height(text: &str, width: f32, style: TextStyle) -> f32 {
    let line_ems = (width / style.font_size.max(1.0)).max(1.0);
    text.lines()
        .map(|line| {
            let ems = line
                .chars()
                .map(|character| if character.is_ascii() { 0.56 } else { 1.0 })
                .sum::<f32>();
            (ems / line_ems).ceil().max(1.0) * style.line_height
        })
        .sum::<f32>()
        .max(style.line_height)
}

#[cfg(test)]
mod agent_conversation_layout_tests {
    use super::*;

    #[test]
    fn estimated_height_accounts_for_wrapping_and_explicit_lines() {
        let style = TextStyle {
            clip: Rect::new(0.0, 0.0, 400.0, 400.0),
            color: Color::default(),
            font_size: 16.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        };
        assert_eq!(estimated_wrapped_height("short", 400.0, style), 20.0);
        assert_eq!(estimated_wrapped_height("one\ntwo", 400.0, style), 40.0);
        assert!(estimated_wrapped_height(&"长".repeat(100), 160.0, style) >= 200.0);
    }
}

fn rich_agent_block(
    block: &mobius_agent_ui::rich_text::Block,
    clip: Rect,
    base: TextStyle,
    theme: &theme::Palette,
) -> RichAgentBlock {
    use mobius_agent_ui::rich_text::Block;
    let target = |parts: &[mobius_agent_ui::rich_text::Inline]| {
        parts.iter().find_map(|part| match part {
            mobius_agent_ui::rich_text::Inline::File { path, line, .. } => {
                Some((path.clone(), *line))
            }
            _ => None,
        })
    };
    let inline = |parts: &[mobius_agent_ui::rich_text::Inline]| {
        parts
            .iter()
            .map(|part| match part {
                mobius_agent_ui::rich_text::Inline::Text(text)
                | mobius_agent_ui::rich_text::Inline::Strong(text)
                | mobius_agent_ui::rich_text::Inline::Emphasis(text)
                | mobius_agent_ui::rich_text::Inline::Code(text) => text.clone(),
                mobius_agent_ui::rich_text::Inline::Link { label, target } => {
                    format!("{label} ({target})")
                }
                mobius_agent_ui::rich_text::Inline::File { label, path, line } => format!(
                    "{label} ({}{})",
                    path,
                    line.map(|line| format!(":{line}")).unwrap_or_default()
                ),
            })
            .collect::<String>()
    };
    match block {
        Block::Heading(level, parts) => (
            inline(parts),
            TextStyle {
                font_size: 18.0 - (*level as f32 - 1.0) * 2.0,
                line_height: 24.0 - (*level as f32 - 1.0) * 2.0,
                color: theme.window.text_strong,
                ..base
            },
            false,
            target(parts),
        ),
        Block::Code(language, text) => (
            if language.is_empty() {
                text.clone()
            } else {
                format!("{language}\n{text}")
            },
            TextStyle {
                clip,
                family: TextFamily::Monospace,
                color: theme.window.input_foreground,
                ..base
            },
            true,
            None,
        ),
        Block::Quote(parts) => (
            format!("│ {}", inline(parts)),
            TextStyle {
                color: theme.window.text_quiet,
                ..base
            },
            false,
            target(parts),
        ),
        Block::ListItem(ordered, parts) => (
            format!("{} {}", if *ordered { "1." } else { "•" }, inline(parts)),
            base,
            false,
            target(parts),
        ),
        Block::Rule => (
            "────────────────".to_owned(),
            TextStyle {
                color: theme.window.side_bar_border,
                ..base
            },
            false,
            None,
        ),
        Block::Paragraph(parts) => (inline(parts), base, false, target(parts)),
    }
}

/// Writes the context of the agent and the previews of its changes into
/// the text of the conversation.
fn push_the_context_of_the_agent(
    body: &mut String,
    panel: &AgentPanel,
    translator: &i18n::Translator,
) {
    // The context the user may pick from. It comes first: what the
    // agent gets to see is the user's decision, and it is made
    // before the turn starts.
    if !panel.context.is_empty() {
        body.push_str(&translator.t_with(
            "panel.agent.context",
            &[("summary", &panel.context_summary())],
        ));
        for item in panel.context.iter() {
            let mut line = format!(
                "\n{} {}（{}）",
                if item.selected { "[x]" } else { "[ ]" },
                item.label(),
                item.piece.reason
            );
            if item.piece.span.lines() > 0 {
                line.push_str(&translator.t_with(
                    "panel.agent.line_range",
                    &[
                        ("start", &(item.piece.span.start + 1).to_string()),
                        ("end", &item.piece.span.end.to_string()),
                    ],
                ));
            }
            if item.piece.local_only {
                line.push_str(translator.t("panel.agent.local_only"));
            }
            if item.piece.truncated {
                line.push_str(translator.t("panel.agent.truncated"));
            }
            line.push_str(&translator.t_with(
                "panel.agent.token_estimate",
                &[("count", &item.piece.tokens().to_string())],
            ));
            body.push_str(&line);
        }
        body.push('\n');
    }

    for ((_, path), changes) in &panel.diff_previews {
        body.push_str(
            &translator.t_with("panel.agent.diff_preview", &[("path", &path.to_string())]),
        );
        for change in changes.iter().take(12) {
            body.push_str(&translator.t_with(
                "panel.agent.change_line",
                &[
                    ("mark", ""),
                    ("line", &change.line.to_string()),
                    ("summary", &change.summary()),
                ],
            ));
            for (mark, lines) in [('-', &change.removed), ('+', &change.added)] {
                for line in lines.iter().take(4) {
                    let text: String = line
                        .trim_end_matches(['\r', '\n'])
                        .chars()
                        .take(180)
                        .collect();
                    body.push_str(&format!("\n{mark} {text}"));
                }
            }
        }
        body.push('\n');
    }
}

/// Writes the changes that wait for the decision of the user into the text
/// of the conversation.
fn push_the_proposals_of_the_agent(
    body: &mut String,
    panel: &AgentPanel,
    translator: &i18n::Translator,
) {
    // A change the agent proposes, block by block.
    //
    // The keys that decide about it are said here: a change that is
    // approved but never written is not approved at all, and nobody
    // can approve what they cannot see the key of.
    if !panel.pending_diffs.is_empty() {
        body.push_str(translator.t("panel.agent.proposal_hint"));
    }
    for proposal in &panel.pending_diffs {
        body.push_str(&translator.t_with(
            "panel.agent.proposal",
            &[
                ("path", &proposal.path.to_string()),
                ("approved", &proposal.approved_count().to_string()),
                ("rejected", &proposal.rejected_count().to_string()),
            ],
        ));
        for (index, hunk) in proposal.hunks.iter().enumerate() {
            let mark = match hunk.decision {
                HunkDecision::Approved => "+",
                HunkDecision::Rejected => "-",
                HunkDecision::Pending => " ",
            };
            body.push_str(&translator.t_with(
                "panel.agent.change_line",
                &[
                    ("mark", mark),
                    ("line", &hunk.line.to_string()),
                    ("summary", &hunk.summary()),
                ],
            ));
            for (mark, lines) in [('-', &hunk.removed), ('+', &hunk.added)] {
                for line in lines.iter().take(4) {
                    let text: String = line
                        .trim_end_matches(['\r', '\n'])
                        .chars()
                        .take(180)
                        .collect();
                    body.push_str(&format!("\n{mark} {text}"));
                }
            }
            let _ = index;
        }
    }
}

/// Writes the turns of the conversation, the tools of the agent and the
/// conflicts into the text of the conversation.
fn push_the_history_of_the_agent(
    body: &mut String,
    panel: &AgentPanel,
    conflict: Option<&ConflictView>,
    translator: &i18n::Translator,
) {
    let you = translator.t("panel.agent.you");
    for turn in &panel.history {
        body.push_str(&format!(
            "\n{you}: {}\nAI: {}\n",
            turn.prompt, turn.response
        ));
    }
    if !panel.current_prompt.is_empty() {
        body.push_str(&format!("\n{you}: {}\nAI:", panel.current_prompt));
    }

    if !panel.transcript.is_empty() {
        body.push_str(&panel.transcript);
    }
    for tool in &panel.tools {
        body.push_str(&format!(
            "\n[{}] {}",
            match tool.status {
                ToolStatus::InProgress => "running",
                ToolStatus::Completed => "done",
                ToolStatus::Failed => "failed",
            },
            tool.title
        ));
    }
    if let Some(pending) = panel.pending_permission() {
        body.push_str(&translator.t_with("panel.agent.permission", &[("title", &pending.title)]));
    }
    if let Some(conflict) = conflict {
        body.push_str(&translator.t_with(
            "panel.agent.conflict",
            &[
                ("total", &conflict.total.to_string()),
                ("selected", &(conflict.selected + 1).to_string()),
            ],
        ));
        for item in &conflict.items {
            body.push_str(&translator.t_with("panel.agent.ours", &[("text", &item.ours)]));
            body.push_str(&format!("\n  Agent：{}", item.theirs));
        }
    }
}

/// Writes the trail of the turn and the audit of it into the text of the
/// conversation.
fn push_the_trace_of_the_agent(
    body: &mut String,
    panel: &AgentPanel,
    translator: &i18n::Translator,
) {
    if !panel.trace.is_empty() {
        body.push_str(translator.t("panel.agent.trace"));
        for entry in &panel.trace {
            // The time of the thing says when it happened in the turn:
            // a person reading the trail wants to know whether the
            // approval came before or after the change.
            let when = match entry.at {
                Some(at) => format!(" {}ms", at.as_millis()),
                None => String::new(),
            };
            body.push_str(&format!(
                "\n[{}]{when} {}",
                entry.kind.label(),
                entry.detail
            ));
        }
    }
    // The audit is the part of the trail that changed something: what
    // was approved, what was written into the buffer and what was
    // checked. It is the list a person reads back afterwards.
    let audit = panel.audit();
    if !audit.is_empty() {
        body.push_str(translator.t("panel.agent.audit"));
        for entry in audit {
            body.push_str(&format!("\n[{}] {}", entry.kind.label(), entry.detail));
        }
    }
}

/// Writes how long the turn has been running and how many tokens it used
/// into the text of the conversation.
fn push_the_facts_of_the_agent(
    body: &mut String,
    session: &AgentSession,
    panel: &AgentPanel,
    translator: &i18n::Translator,
) {
    // How long the turn has been running, and how many tokens it used.
    //
    // An endpoint that does not report the tokens is said to not
    // report them: the panel does not show a zero, because a zero
    // says the turn used nothing, which is not what happened.
    let mut facts = Vec::new();
    // The clock of the session is the clock of the turn: it is the
    // one that was started when the question was sent.
    if session.is_running() {
        let elapsed = session.elapsed();
        facts.push(translator.t_with(
            "panel.agent.elapsed",
            &[("seconds", &format!("{:.1}", elapsed.as_secs_f64()))],
        ));
    }
    facts.push(format!("tokens {}", panel.usage_summary()));
    body.push_str(&format!("\n{}", facts.join(" · ")));
}

/// Draws the box the question of the agent is written in.
#[allow(clippy::too_many_arguments)]
fn push_the_composer_of_the_agent(
    scene: &mut FrameScene,
    renderer: &mut Renderer,
    panel: Rect,
    input: &RenameBox,
    input_focused: bool,
    caret_visible: bool,
    mode: &str,
    attachment_count: usize,
    preedit: &str,
    theme: &theme::Palette,
    translator: &i18n::Translator,
) {
    let (input_box, send_box) = agent_composer_bounds(panel);
    scene.push_quad(input_box, theme.window.input_background, panel);
    scene.push_quad(
        Rect::new(
            input_box.origin.x,
            input_box.origin.y,
            1.0,
            input_box.size.height,
        ),
        theme.window.input_border,
        panel,
    );
    scene.push_quad(
        Rect::new(
            input_box.max_x() - 1.0,
            input_box.origin.y,
            1.0,
            input_box.size.height,
        ),
        theme.window.input_border,
        panel,
    );
    scene.push_quad(
        Rect::new(
            input_box.origin.x,
            input_box.max_y() - 1.0,
            input_box.size.width,
            1.0,
        ),
        theme.window.input_border,
        panel,
    );
    scene.push_quad(
        Rect::new(
            input_box.origin.x,
            input_box.origin.y,
            input_box.size.width,
            1.0,
        ),
        if input_focused {
            theme.window.focus_border
        } else {
            theme.window.input_border
        },
        panel,
    );
    let (question, caret) = the_question_of_the_composer(input, preedit);
    let empty = question.is_empty();
    let shown = if empty {
        translator.t("panel.agent.input_placeholder").to_owned()
    } else {
        question.clone()
    };
    scene.push_text(
        shown,
        Rect::new(
            input_box.origin.x + 12.0,
            input_box.origin.y + 9.0,
            input_box.size.width - 24.0,
            42.0,
        ),
        TextStyle {
            clip: input_box,
            color: if empty {
                theme.window.text_muted
            } else {
                theme.window.input_foreground
            },
            font_size: 13.0,
            line_height: 20.0,
            family: TextFamily::SansSerif,
        },
    );
    // The caret of the box stands where the next character would go: a box
    // that has the keyboard and shows nothing looks like a box that is not
    // there at all. It is drawn before the text that is asked for as well, so
    // that a click in an empty box answers at once.
    if input_focused && caret_visible {
        let mut measurer = RendererMeasurer::new(renderer, TextFamily::SansSerif);
        let before_text = &question[..caret];
        let current_line = before_text.rsplit('\n').next().unwrap_or(before_text);
        let before = measurer.measure(current_line, 13.0).width;
        let line = before_text
            .bytes()
            .filter(|byte| *byte == b'\n')
            .count()
            .min(1) as f32;
        scene.push_quad(
            Rect::new(
                input_box.origin.x + 12.0 + before,
                input_box.origin.y + 11.0 + line * 20.0,
                1.5,
                16.0,
            ),
            theme.window.editor_cursor_foreground,
            input_box,
        );
    }
    scene.push_quad(
        send_box,
        if input.text().trim().is_empty() {
            theme.window.list_hover_background
        } else {
            theme.window.button_background
        },
        input_box,
    );
    let mut hint = format!("{mode} · {}", translator.t("panel.agent.send_hint"));
    if attachment_count > 0 {
        hint.push_str(&format!(" · {attachment_count} attachments"));
    }
    scene.push_text(
        hint,
        Rect::new(
            input_box.origin.x + 12.0,
            input_box.max_y() - 28.0,
            input_box.size.width - 82.0,
            18.0,
        ),
        TextStyle {
            clip: input_box,
            color: theme.window.text_dim,
            font_size: 10.0,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        },
    );
    scene.push_text(
        translator.t("panel.agent.send").to_owned(),
        Rect::new(
            send_box.origin.x + 7.0,
            send_box.origin.y + 2.0,
            send_box.size.width - 10.0,
            17.0,
        ),
        TextStyle {
            clip: send_box,
            color: if input.text().trim().is_empty() {
                theme.window.text_dim
            } else {
                theme.window.button_foreground
            },
            font_size: 10.5,
            line_height: 16.0,
            family: TextFamily::SansSerif,
        },
    );
}
