// Where the keyboard is, and which box has it.
//
// The protocol of the boxes used to live in three places: the list of the
// boxes that are open, the two copies of "who has the keyboard", and the
// line that every box opener repeated to take the keyboard from the
// panels. It is here now, in one place, so that the answers cannot drift
// apart.

use super::*;

/// The box that has the keyboard.
///
/// Only one of them is on top at a time. Every box that takes a key is
/// named here, so that a new one is written down once.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Modal {
    /// No box is open: the keys go to the document.
    None,
    /// The box that asks for the new name of a file.
    Rename,
    /// The box that asks for the text of a commit.
    Commit,
    /// The preview of a renaming that waits for the person to say yes.
    RenamePreview,
    /// The box that asks for a command.
    Command,
    /// The panel that lists the commands.
    Palette,
    /// The panel of the developer.
    Developer,
    /// The panel that finds text in the files.
    Search,
    /// The review of the files that are to be replaced.
    ReplaceReview,
    /// The panel that lists the symbols of the project.
    SymbolPanel,
    /// The box that lists the files of the project.
    QuickOpen,
    /// The box that asks for the condition of a breakpoint.
    BreakpointBox,
    /// The box that asks for an expression to be worked out.
    DebugExpression,
    /// The box that asks which configuration to run.
    LaunchPicker,
    /// The box that asks the repository something.
    GitBox,
    /// The picker of the tasks.
    TaskPicker,
    /// The picker of the terminal profiles.
    ProfilePicker,
    /// The box that asks for the path of a folder of the workspace.
    AddFolder,
    /// The box that asks for the path to write to.
    SaveAs,
    /// The comparison of the file on disk with the buffer.
    Compare,
    /// The box in which a file of the tree is renamed.
    ExplorerEdit,
    /// The menu of a row of the tree.
    ExplorerMenu,
    /// The menu of a tab.
    TabMenu,
    /// The menu of the right button of the editor.
    EditorMenu,
    /// The list that floats over the body.
    ListBox,
    /// The menu of the bar at the top.
    AppMenu,
    /// The box that asks which folder of the workspace is taken out.
    RemoveRoot,
    /// The box that asks for the path of an extension.
    ExtensionBox,
    /// The box that asks which extension is taken away.
    ExtensionPick,
    /// The market of the extensions.
    Market,
}

/// Where the keyboard is right now.
///
/// One place says it. The command route, the automatic save and the keys
/// of the window all ask the same question, and they must not answer it
/// differently.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Keyboard {
    /// The text of the document has it.
    Text,
    /// The document has it, but something is on top of it: the bar of the
    /// find, or the question of the window.
    Document,
    /// The tree of the files has it.
    Explorer,
    /// A box that takes every key has it.
    Modal(Modal),
    /// The terminal has it.
    Terminal,
    /// The console of the debugger has it.
    Console,
    /// The bar of the activities has it.
    ActivityBar,
    /// The input of the agent has it.
    AgentInput,
    /// The page of the settings (or the welcome, or the shortcuts) has it.
    Page,
}

impl NativeApplication {
    /// Records the region that owns the keyboard before a control takes it.
    fn remember_keyboard_focus(&mut self) {
        use ui_runtime::focus_id;

        let id = match self.the_keyboard() {
            Keyboard::Text | Keyboard::Document => focus_id::DOCUMENT,
            Keyboard::Explorer => focus_id::EXPLORER,
            Keyboard::Terminal => focus_id::TERMINAL,
            Keyboard::Console => focus_id::CONSOLE,
            Keyboard::ActivityBar => focus_id::ACTIVITY_BAR,
            Keyboard::AgentInput => focus_id::AGENT_INPUT,
            Keyboard::Page => focus_id::PAGE,
            Keyboard::Modal(_) => return,
        };
        self.ui.focus_root(id);
    }

    pub(crate) fn focus_control(&mut self, id: mobius_ui::focus::FocusId) {
        self.remember_keyboard_focus();
        self.ui.push_focus_scope(id);
        self.agent_state.agent_input_focused = false;
        self.layout_state.activity_focus = false;
        self.tasks_state.terminal_has_focus = false;
        self.layout_state.console_has_focus = false;
        self.explorer_state.explorer_focus = false;
    }

    pub(crate) fn restore_focus_from_control(&mut self) {
        use ui_runtime::focus_id;

        let Some(id) = self.ui.pop_focus_scope() else {
            return;
        };
        self.agent_state.agent_input_focused = id == focus_id::AGENT_INPUT;
        self.layout_state.activity_focus = id == focus_id::ACTIVITY_BAR;
        self.tasks_state.terminal_has_focus = id == focus_id::TERMINAL;
        self.layout_state.console_has_focus = id == focus_id::CONSOLE;
        self.explorer_state.explorer_focus = id == focus_id::EXPLORER;
    }

    /// The box that has the keyboard.
    ///
    /// The order is the order in which the boxes are drawn: the one that is
    /// named first is the one that is on top.
    pub(crate) fn the_modal(&self) -> Modal {
        if self.panels_state.rename_box.is_some() {
            return Modal::Rename;
        }
        if self.git_state.commit_box.is_some() {
            return Modal::Commit;
        }
        if self.language_state.rename_preview.is_some() {
            return Modal::RenamePreview;
        }
        if self.panels_state.command_box.is_some() {
            return Modal::Command;
        }
        if self.search_state.palette.is_some() {
            return Modal::Palette;
        }
        if self.dev_state.developer.is_some() {
            return Modal::Developer;
        }
        if self.search_state.search.is_some() {
            return Modal::Search;
        }
        if self.search_state.replace_review.is_some() {
            return Modal::ReplaceReview;
        }
        if self.search_state.symbol_panel.is_some() {
            return Modal::SymbolPanel;
        }
        if self.search_state.quick_open.is_some() {
            return Modal::QuickOpen;
        }
        if self.debug_state.breakpoint_box.is_some() {
            return Modal::BreakpointBox;
        }
        if self.debug_state.debug_expression.is_some() {
            return Modal::DebugExpression;
        }
        if self.debug_state.launch_picker.is_some() {
            return Modal::LaunchPicker;
        }
        if self.git_state.git_box.is_some() {
            return Modal::GitBox;
        }
        if self.tasks_state.task_picker.is_some() {
            return Modal::TaskPicker;
        }
        if self.tasks_state.profile_picker.is_some() {
            return Modal::ProfilePicker;
        }
        if self.panels_state.add_folder_box.is_some() {
            return Modal::AddFolder;
        }
        if self.panels_state.save_as_box.is_some() {
            return Modal::SaveAs;
        }
        if self.panels_state.compare.is_some() {
            return Modal::Compare;
        }
        if self.explorer_state.explorer_edit.is_some() {
            return Modal::ExplorerEdit;
        }
        if self.explorer_state.explorer_menu.is_some() {
            return Modal::ExplorerMenu;
        }
        if self.tabs_state.tab_menu.is_some() {
            return Modal::TabMenu;
        }
        if self.panels_state.list_box.is_some() {
            return Modal::ListBox;
        }
        if self.panels_state.editor_menu.is_some() {
            return Modal::EditorMenu;
        }
        if self.tabs_state.app_menu.is_some() {
            return Modal::AppMenu;
        }
        if self.panels_state.remove_root_box.is_some() {
            return Modal::RemoveRoot;
        }
        if self.extensions_state.extension_box.is_some() {
            return Modal::ExtensionBox;
        }
        if self.extensions_state.extension_pick_box.is_some() {
            return Modal::ExtensionPick;
        }
        if self.extensions_state.market_box.is_some() {
            return Modal::Market;
        }
        Modal::None
    }

    /// Whether a panel that takes every key is open.
    ///
    /// A panel opens over the window and the keys go to the one that is on
    /// top: two panels open at once means the one below is stuck and the
    /// person does not know which one he is typing into.
    pub(crate) fn a_modal_is_open(&self) -> bool {
        self.the_modal() != Modal::None
    }

    /// Whether the text of the document may receive the key.
    ///
    /// A panel that is open takes the keyboard with it: what is typed while
    /// a panel is on the screen is not typed into the document behind it.
    ///
    /// The panels that take every key of their own are asked before this one,
    /// so the answer is only about the panels that do not: the comparison of
    /// the file with the disk takes the escape key and nothing else, and
    /// without this question the letters would go into the file behind it.
    pub(crate) fn the_text_may_receive_the_key(&self) -> bool {
        !self.a_modal_is_open()
    }

    /// Gives the keyboard to a box.
    ///
    /// The panels that hold a key give up theirs: a box nobody can see is
    /// a box nobody can use.
    pub(crate) fn take_over_the_keyboard(&mut self) {
        self.git_state.git = None;
        self.search_state.search = None;
    }

    /// Where the keyboard is right now.
    pub(crate) fn the_keyboard(&self) -> Keyboard {
        if self.agent_state.agent_input_focused {
            return Keyboard::AgentInput;
        }
        if self.layout_state.activity_focus {
            return Keyboard::ActivityBar;
        }
        if self.tasks_state.terminal_has_focus {
            return Keyboard::Terminal;
        }
        if self.console_receives_input() {
            return Keyboard::Console;
        }
        let modal = self.the_modal();
        if modal != Modal::None {
            return Keyboard::Modal(modal);
        }
        if self.find.is_some() || self.panels_state.prompt.is_some() {
            return Keyboard::Document;
        }
        // The tree took the keyboard on purpose: the person asked for it (a
        // click on a row, or the key that gives the keyboard to the side
        // bar). The page has it only because it is the one in front, so the
        // tree comes first.
        if self.explorer_state.explorer_focus {
            return Keyboard::Explorer;
        }
        if matches!(
            self.page_in_front(),
            Some(TabKind::Welcome)
                | Some(TabKind::Settings)
                | Some(TabKind::Shortcuts)
                | Some(TabKind::Video)
        ) {
            return Keyboard::Page;
        }
        Keyboard::Text
    }

    /// Whether the keyboard is in the editor right now.
    ///
    /// The automatic save that waits for the focus to leave needs to know
    /// that the keyboard walked away: the terminal, the input of the agent,
    /// the bar of the find, a panel that takes every key — everything that
    /// takes the keys away from the text.
    ///
    /// The tree of the files does not count: the person is still in the
    /// document, only walking the rows of the tree.
    pub(crate) fn the_editor_has_the_keyboard(&self) -> bool {
        matches!(self.the_keyboard(), Keyboard::Text | Keyboard::Explorer)
    }
}
