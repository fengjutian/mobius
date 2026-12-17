// Implementation files are grouped by responsibility on disk while the
// module tree stays flat, preserving existing `crate::...` paths and APIs.
mod accessibility;
#[path = "ui/button_ui.rs"]
mod button_ui;
#[path = "ui/element.rs"]
mod ui_element;
#[path = "ui/event.rs"]
mod ui_event;
#[path = "ui/painter.rs"]
mod ui_painter;
#[path = "ui/runtime.rs"]
mod ui_runtime;
#[path = "ui/tooltip.rs"]
mod ui_tooltip;
#[path = "ui/workbench_chrome.rs"]
mod workbench_chrome;
use workbench_chrome::activity_bar;
mod services;
use services::{
    agent, ai_services, clipboard, context, device, extension_services, git, gpu_gate, inline,
    language_services, large_file, launch, logging_services, opener, paths, remote_repository,
    screenshot, secrets, telemetry, terminal_services, video,
};
pub use services::{crash_report, debug, index_process, workspace_undo};
#[path = "config/auto_save.rs"]
mod auto_save;
#[path = "editor/breadcrumbs.rs"]
mod breadcrumbs;
#[path = "editor/code_action.rs"]
mod code_action;
use language_services::code_lens;
#[path = "ui/command_ui.rs"]
mod command_ui;
use command_ui::command;
use command_ui::command_palette;
#[path = "ui/bottom_panel_ui.rs"]
mod bottom_panel_ui;
use bottom_panel_ui::bottom_panel;
#[path = "workbench/commands.rs"]
mod commands;
#[path = "editor/completion.rs"]
mod completion;
use bottom_panel_ui::console;
use bottom_panel_ui::developer;
pub use logging_services::devlog;
#[path = "ui/comparison_ui.rs"]
mod comparison_ui;
use comparison_ui::diff_review;
#[path = "editor/editor_view.rs"]
pub mod editor_view;
#[path = "ui/extension_ui.rs"]
mod extension_ui;
use bottom_panel_ui::problem_filter;
use extension_ui::extension_box;
use extension_ui::market_box;
#[path = "ui/menu_ui.rs"]
mod menu_ui;
use ai_services::ai_ask;
use ai_services::ai_endpoints;
use extension_services::extension_contrib;
pub use extension_services::extension_host;
use extension_services::extension_icons;
use extension_services::extension_net;
use extension_services::extension_process;
use menu_ui::explorer_menu;
#[path = "ui/icon_ui.rs"]
mod icon_ui;
pub use icon_ui::file_icons;
#[path = "editor/clicks.rs"]
mod clicks;
#[path = "editor/find.rs"]
pub mod find;
#[path = "ui/picker_ui.rs"]
mod picker_ui;
use command_ui::goto_line;
use picker_ui::folder_picker;
#[path = "editor/folding.rs"]
mod folding;
#[path = "workbench/groups.rs"]
mod groups;
#[path = "editor/gutter.rs"]
mod gutter;
#[path = "config/hot_exit.rs"]
mod hot_exit;
use icon_ui::icons;
#[path = "i18n.rs"]
pub mod i18n;
#[path = "workbench/input.rs"]
mod input;
#[path = "config/jsonc.rs"]
mod jsonc;
#[path = "config/keybindings.rs"]
mod keybindings;
#[path = "workbench/layout.rs"]
mod layout;
#[path = "config/tasks_json.rs"]
mod tasks_json;
#[path = "config/terminal_profiles.rs"]
mod terminal_profiles;
#[path = "config/when.rs"]
pub mod when;
use language_services::lsp;
use language_services::semantic_tokens;
use language_services::signature_help;
pub use logging_services::logging;
#[path = "ui/document_preview.rs"]
mod document_preview;
#[path = "editor/minimap.rs"]
mod minimap;
#[path = "ui/video_player.rs"]
mod video_player;
use bottom_panel_ui::profile_picker;
use bottom_panel_ui::task_picker;
use command_ui::quick_open;
use menu_ui::menu_bar;
use menu_ui::popup_menu_layout;
use picker_ui::picker_layout;
#[path = "workbench/agent_conversations.rs"]
mod agent_conversations;
#[path = "workbench/agent_history.rs"]
mod agent_history;
#[path = "workbench/commit_messages.rs"]
mod commit_messages;
#[path = "editor/multicursor.rs"]
mod multicursor;
#[path = "editor/pane.rs"]
mod pane;
#[path = "workbench/panes.rs"]
mod panes;
#[path = "workbench/recent.rs"]
mod recent;
#[path = "editor/rename.rs"]
mod rename;
#[path = "ui/search.rs"]
mod search;
#[path = "workbench/session.rs"]
mod session;
#[path = "ui/settings_ui.rs"]
mod settings_ui;
use settings_ui::settings;
use settings_ui::shortcuts;
#[path = "editor/smart_edit.rs"]
mod smart_edit;
use terminal_services::shell;
use workbench_chrome::sidebar;
use workbench_chrome::status_bar;
#[path = "ui/symbol_panel.rs"]
mod symbol_panel;
#[path = "ui/toast.rs"]
mod toast;
use menu_ui::editor_menu;
use menu_ui::tab_menu;
use picker_ui::list_box;
use terminal_services::problem_matcher;
use terminal_services::shell_integration;
use terminal_services::task;
use terminal_services::terminal;
mod fault;
#[cfg(test)]
#[path = "support/testing.rs"]
mod testing;
mod theme;
#[path = "config/user_settings.rs"]
mod user_settings;
use comparison_ui::compare;
use picker_ui::workspace_box;
#[path = "ui/welcome.rs"]
mod welcome;
#[path = "config/workspace_file.rs"]
pub mod workspace_file;
#[path = "config/workspace_settings.rs"]
pub mod workspace_settings;
#[path = "config/zoom.rs"]
pub mod zoom;

mod frame;
use frame::*;
#[cfg(test)]
#[path = "app/tests/mod.rs"]
mod tests;

#[path = "app/accessibility.rs"]
mod app_accessibility;
#[path = "app/action.rs"]
mod app_action;
#[path = "app/agent/mod.rs"]
mod app_agent;
#[path = "app/chrome.rs"]
mod app_chrome;
#[path = "app/commands.rs"]
mod app_commands;
#[path = "app/core/mod.rs"]
mod app_core;
#[path = "app/debug/mod.rs"]
mod app_debug;
#[path = "app/dev.rs"]
mod app_dev;
#[path = "app/editing.rs"]
mod app_editing;
#[path = "app/explorer/mod.rs"]
mod app_explorer;
#[path = "app/extension_languages.rs"]
mod app_extension_languages;
#[path = "app/extensions/mod.rs"]
mod app_extensions;
#[path = "app/git/mod.rs"]
mod app_git;
#[path = "app/handler.rs"]
mod app_handler;
#[path = "app/hover.rs"]
mod app_hover;
#[path = "app/invalidation.rs"]
mod app_invalidation;
#[path = "app/language/mod.rs"]
mod app_language;
#[path = "app/layout/mod.rs"]
mod app_layout;
#[path = "app/modal.rs"]
mod app_modal;
#[path = "app/panels.rs"]
mod app_panels;
#[path = "app/search/mod.rs"]
mod app_search;
#[path = "app/session/mod.rs"]
mod app_session;
#[path = "app/settings/mod.rs"]
mod app_settings;
#[path = "app/tabs.rs"]
mod app_tabs;
#[path = "app/tasks/mod.rs"]
mod app_tasks;
#[path = "app/video.rs"]
mod app_video;
#[path = "app/window.rs"]
mod app_window;
#[path = "app/window_events.rs"]
mod app_window_events;

use std::{
    collections::{BTreeMap, VecDeque},
    ops::Range,
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, TryRecvError},
    },
    time::{Duration, Instant},
};

use activity_bar::{Activity, Badges, Section, SideBar};
use anyhow::{Context, Result};
use bottom_panel::Tab as BottomTab;
use clicks::Clicks;
use code_action::{ActionPopup, THE_KINDS, THE_QUICK_FIX_KINDS, THE_REFACTOR_KINDS};
use command::CommandBox;
use command_palette::{CommandPalette, PaletteCommand};
use commands::{CommandRegistry, Context as CommandContext, Keybinding, When};
use completion::CompletionPopup;
use console::{Console, ConsoleCommand};
use debug::{BreakpointMark, Breakpoints, DebugPanel, DebugState, DebugStep, Debugger};
use developer::{DeveloperCommand, DeveloperPanel, Line as DeveloperLine};
use devlog::DevLog;
use editor_menu::{Action as EditorMenuAction, EditorMenu};
use editor_view::{BodyOverlay, EditorView, FindOverlay, MarkSeverity, RendererMeasurer};
use explorer_menu::{Command as ExplorerMenuCommand, ExplorerMenu};
use extension_box::ExtensionBox;
use find::{FindBar, FindField};
use git::{GitAsking, GitBox, GitPanel, GitStatus, GitView};
use groups::Groups;
use input::TextInputState;
use layout::{ColumnLayout, WindowLayout};
use list_box::{ListBox, ListItem, Payload as ListPayload};
use market_box::{MarketBox, MarketItem, MarketState};
use menu_bar::MenuState;
use mobius_agent_acp::ToolStatus;
use mobius_agent_ui::conversation::{
    Attachment, ConversationMode, ConversationStore, Feedback, MessageRole,
};
use mobius_agent_ui::{ContextItem, HunkDecision};
use mobius_dap::protocol::CompletionItem;
use mobius_dap::{AdapterConfig, DapError};
use mobius_editor_core::Editor;
use mobius_editor_core::indent::{self, Indent};
use mobius_extensions as extensions;
use mobius_lsp::{
    Client as LspClient, LspEvent, ServerConfig,
    protocol::{CodeAction, TextEdit, WorkspaceEdit},
};
use mobius_render::{
    Color, FrameScene, GpuContext, ImageId, Point, Rect, Renderer, RendererError, Size, TextFamily,
    TextStyle,
};
use mobius_syntax::{Foldable, LanguageId, Syntax, registry};
use mobius_text::{Bias, BufferVersion, TextOffset};
use mobius_ui::TextMeasurer;
use mobius_workbench::{CloseDecision, Tab, TabBar, TabId, TabKind, close_decision};
use mobius_workspace::{
    ChangeDetector, Document, Encoding, Eol, ExternalChange, FileForest, SearchHit, SymbolEntry,
    Workspace, files, index::SymbolIndex, trash,
};
use pane::EditorPane;
use panes::Axis;
use quick_open::{Command as QuickOpenCommand, QuickOpen};
use rename::RenameBox;
use search::{SearchCommand, SearchPanel};
use task_picker::TaskPicker;

/// One path that was deleted, and what is known about where it went.
#[derive(Clone, Debug)]
struct DeletedEntry {
    /// Where the path was before it was deleted.
    path: PathBuf,
    /// Whether the machine kept it in the trash, where it can be put back.
    in_the_trash: bool,
}

#[derive(Clone, Debug)]
enum ExplorerEdit {
    NewFile(PathBuf),
    NewFolder(PathBuf),
    Rename(PathBuf),
    Delete(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum NavigationRequest {
    Definition,
    TypeDefinition,
    Implementation,
    References,
}

impl NavigationRequest {
    /// The question, in the words of the protocol.
    fn query(&self) -> mobius_lsp::PlaceQuery {
        match self {
            NavigationRequest::Definition => mobius_lsp::PlaceQuery::Definition,
            NavigationRequest::TypeDefinition => mobius_lsp::PlaceQuery::TypeDefinition,
            NavigationRequest::Implementation => mobius_lsp::PlaceQuery::Implementation,
            NavigationRequest::References => mobius_lsp::PlaceQuery::References,
        }
    }

    /// What the request is called, in the words of the person.
    fn name(&self) -> &'static str {
        match self {
            NavigationRequest::Definition => "转到定义",
            NavigationRequest::TypeDefinition => "转到类型定义",
            NavigationRequest::Implementation => "转到实现",
            NavigationRequest::References => "查找引用",
        }
    }

    /// What is said when the answer came back.
    fn arrived(&self) -> &'static str {
        match self {
            NavigationRequest::Definition => "已转到定义",
            NavigationRequest::TypeDefinition => "已转到类型定义",
            NavigationRequest::Implementation => "已转到实现",
            NavigationRequest::References => "已找到引用",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct NavigationPlace {
    path: PathBuf,
    line: usize,
}
use session::Session;
use settings::{Page as SettingsPage, Scope as SettingScope, Value as SettingValue};
use shortcuts::Page as ShortcutsPage;
use sidebar::{Action as SideBarAction, Row as SideBarRow};
use status_bar::StatusBar;
use symbol_panel::{PlaceStyle, Source, SymbolCommand, SymbolPanel};
use tab_menu::TabMenu;
use task::{Task, TaskOutput, TaskPanel, TaskState};
use user_settings::UserSettings;
use winit::{
    application::ApplicationHandler,
    dpi::LogicalSize,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key, ModifiersState, NamedKey, NativeKey},
    window::{
        CursorIcon, Fullscreen, ImePurpose, ResizeDirection, Window, WindowAttributes, WindowId,
    },
};
use workspace_box::{RootBox, RootItem};
use zoom::Zoom;

use agent::AgentSession;
pub use agent::EndpointSettings;

/// The sizes at which the highlighter gives up.
///
/// The policy is a product decision, so it is re-exported: the caller of the
/// editor decides how big a file may be before the editor stops colouring it.
pub use mobius_syntax::HighlightPolicy;

const WINDOW_TITLE: &str = "Möbius Editor";

/// The name of the setting that says which markets the extensions may be
/// installed from.
///
/// The value is a list of texts: each one of them is a file on the disk or
/// an address on the network that says which extensions there are.
const EXTENSION_MARKETPLACES: &str = "extensions.marketplaces";

/// The height of the output panel of a task.
const TASK_PANEL_HEIGHT: f32 = 200.0;

/// The changes of one file, as ranges of its text.
type FileChanges = Vec<(std::ops::Range<TextOffset>, String)>;

/// The question the window is asking the user.
///
/// The window asks a question when the answer is not the editor's to give:
/// whether a file with unsaved changes may be closed, and what to do about a
/// file that changed on disk while it was open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Prompt {
    /// A tab with unsaved changes is about to be closed.
    CloseDirty {
        /// The tab that is about to be closed.
        tab: mobius_workbench::TabId,
    },
    /// A file changed on disk while it was open.
    ChangedOnDisk {
        /// The tab whose file changed.
        tab: mobius_workbench::TabId,
        /// Whether the file is gone rather than changed.
        removed: bool,
    },
}

impl Prompt {
    /// The question, in words, and the keys that answer it.
    fn text(&self) -> String {
        match self {
            Prompt::CloseDirty { .. } => {
                "这个标签有未保存的修改。\nS 保存并关闭 · D 不保存直接关闭 · Esc 取消".to_owned()
            }
            Prompt::ChangedOnDisk { removed, .. } => {
                if *removed {
                    "这个文件在磁盘上被删除了。\nR 关闭这个标签 · I 先不管".to_owned()
                } else {
                    "这个文件在磁盘上被改过了。\nC 比较（看看两边的差别） · R 重新加载（丢弃我的修改） · S 保留我的修改（覆盖磁盘） · A 另存为（写到别的文件） · I 先不管"
                        .to_owned()
                }
            }
        }
    }
}

#[derive(Clone, Copy)]
enum PanelEdge {
    Split(usize, Axis),
    Sidebar,
    Agent,
    Bottom,
}

struct ReplaceFileReview {
    path: PathBuf,
    original: String,
    edits: Vec<(Range<usize>, String)>,
    accepted: Vec<usize>,
}

struct ReplaceReview {
    files: Vec<ReplaceFileReview>,
    file: usize,
    edit: usize,
    skipped: usize,
}

/// Writes the steps of the undo stack of the workspace back into the
/// documents.
///
/// A document that is open is changed in its buffer. A file that is not
/// open is written to the disk. The text of a file has to be the text the
/// step expects: a file that was changed in the meantime is left alone,
/// because a transaction that does not fit the text would change the wrong
/// place.
struct WorkspaceApplier<'a> {
    panes: &'a mut Vec<EditorPane>,
    workspace: &'a Workspace,
}

impl workspace_undo::UndoApplier for WorkspaceApplier<'_> {
    fn apply(&mut self, step: &workspace_undo::DocumentStep<'_>) -> Result<(), String> {
        let path = step.path;
        let content = step.entry.content.as_ref();
        let index = self.panes.iter().position(|pane| {
            pane.document
                .as_ref()
                .is_some_and(|document| document.path() == path)
        });
        if let Some(index) = index {
            let pane = &mut self.panes[index];
            if let Some(content) = content {
                let expected = if step.undoing {
                    &content.after
                } else {
                    &content.before
                };
                if pane.editor.text() != *expected {
                    return Err(format!("{} 的内容已经变了", path.display()));
                }
            }
            pane.editor
                .undo_external(step.transaction.clone(), step.carets)
                .map_err(|error| error.to_string())?;
            return Ok(());
        }
        // The file is not open: it is written to the disk.
        let Some(content) = content else {
            return Err(format!("{} 已经不在编辑器里了", path.display()));
        };
        let mut document = self
            .workspace
            .open(path)
            .map_err(|error| error.to_string())?;
        let current = document.saved_text();
        let expected = if step.undoing {
            &content.after
        } else {
            &content.before
        };
        if current != *expected {
            return Err(format!("{} 的内容已经变了", path.display()));
        }
        let text = if step.undoing {
            &content.before
        } else {
            &content.after
        };
        self.workspace
            .save(&mut document, text)
            .map_err(|error| error.to_string())?;
        Ok(())
    }
}

fn panel_edge_at(layout: &WindowLayout, point: Point) -> Option<PanelEdge> {
    if point.y >= layout.status_bar.origin.y {
        return None;
    }
    if layout.sidebar.size.width > 0.0 && (point.x - layout.sidebar.max_x()).abs() <= 3.0 {
        return Some(PanelEdge::Sidebar);
    }
    if layout.agent_panel.size.width > 0.0 && (point.x - layout.agent_panel.origin.x).abs() <= 3.0 {
        return Some(PanelEdge::Agent);
    }
    if layout.bottom_height > bottom_panel::HEADER
        && point.x >= layout.bottom_panel.origin.x
        && point.x <= layout.bottom_panel.max_x()
        && (point.y - layout.bottom_panel.origin.y).abs() <= 4.0
    {
        return Some(PanelEdge::Bottom);
    }
    layout
        .separators
        .iter()
        .copied()
        .enumerate()
        .find_map(|(index, line)| {
            let axis = layout.split_bounds[index].1;
            let [x, y, width, height] = mobius_ui::split_pane::divider_hit_bounds(
                [
                    line.origin.x,
                    line.origin.y,
                    line.size.width,
                    line.size.height,
                ],
                3.0,
            );
            Rect::new(x, y, width, height)
                .contains(point)
                .then_some(PanelEdge::Split(index, axis))
        })
}

/// The question that was asked of the agent, and when it went out.
///
/// It is what the telemetry writes down when the turn ends: how long the
/// work took, and how many tokens it was worth ([ADR-0013] §6).
struct AgentTurn {
    /// When the question went out.
    started_at: Instant,
    /// How many tokens the question and its material were worth.
    tokens: usize,
}

/// An agent session that is being started on a thread of its own.
///
/// Starting the endpoint is a wait: a program is spawned, a runtime comes up
/// and a session is opened. The window cannot wait for that, so the wait
/// happens on a thread and the answer is picked up between frames. The
/// question that was asked while the session was starting travels with it, so
/// that the first prompt is not lost.
struct StartingAgent {
    submitted_draft: Option<String>,
    /// The session, or the reason it could not be started.
    result: Receiver<std::result::Result<AgentSession, String>>,
    /// The question that was waiting for the session.
    ///
    /// The context that travels with it is read once the session is there:
    /// the list of files to send belongs to the panel, and the panel does not
    /// exist until then.
    question: Option<String>,
}

/// What is being done to an extension that is being installed.
///
/// The three go the same way — a download on a thread of its own — but they
/// are not the same thing: an upgrade takes the extension that is there and
/// puts a newer one in its place, and a downgrade puts an older one there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InstallKind {
    /// The extension is not there yet: it is put in.
    Install,
    /// The extension is there, and a newer one takes its place.
    Upgrade,
    /// The extension is there, and an older one takes its place.
    Downgrade,
}

/// An extension that is being installed from a market.
///
/// The install happens on a thread of its own: a market may be behind a
/// network, and the window does not wait for a download.
struct InstallingExtension {
    /// The id of the extension that is being installed.
    id: String,
    /// Which of the three it is: put in, brought up to date, or taken back.
    kind: InstallKind,
    /// The extension that was installed and the market it came from, or the
    /// reason it could not be installed.
    result: Receiver<std::result::Result<(String, String), String>>,
}

/// The extensions of the markets that were read.
///
/// Every extension comes with the market it was found in, and the lines that
/// say what could not be read are kept next to them.
type MarketEntries = (Vec<(String, extensions::RegistryEntry)>, Vec<String>);

/// The markets that are being read.
///
/// The reading happens on a thread of its own: a market may be behind a
/// network, and the window does not wait for an index.
struct LoadingMarket {
    /// The extensions of the markets and the market each one comes from, or
    /// the reason the markets could not be read.
    result: Receiver<std::result::Result<MarketEntries, String>>,
}

/// The state of one window: the documents it has open, and the shape of
/// the window itself.
///
/// Every window has one of these. The window that is in front keeps its
/// state in the application itself; the others keep theirs in the table of
/// the windows. A window comes to the front by taking the state of the one
/// that was in front, and the one that was in front puts its own state
/// aside.
///
/// The fields are the same ones the application has: the state is what the
/// application holds while that window is in front.
struct WindowState {
    /// Shared focus, overlays, and notification state for this window.
    ui: ui_runtime::WindowUiState,
    /// The documents that are open.
    panes: Vec<EditorPane>,
    /// The columns of the window.
    groups: Groups,
    /// The tabs of the window.
    tabs: TabBar,
    /// How the columns are divided.
    split_ratios: Vec<Option<f32>>,
    /// How wide the side bar is.
    sidebar_width: f32,
    /// How wide the panel of the agent is.
    agent_width: Option<f32>,
    /// Whether the window is in the zen mode.
    zen_mode: bool,
    /// Whether the text sits in the middle of the window.
    centered_layout: bool,
    /// How tall the panel at the bottom is.
    bottom_height: Option<f32>,
    /// Which panel is at the bottom.
    bottom_tab: Option<BottomTab>,
    /// Whether the panel at the bottom is hidden.
    bottom_hidden: bool,
    /// The find bar, when it is open.
    find: Option<FindBar>,
}

impl Default for WindowState {
    /// The state of a window that has just been made: nothing is open in
    /// it yet.
    fn default() -> Self {
        Self {
            ui: ui_runtime::WindowUiState::default(),
            panes: Vec::new(),
            groups: Groups::default(),
            tabs: TabBar::default(),
            split_ratios: Vec::new(),
            sidebar_width: layout::SIDEBAR_WIDTH,
            agent_width: None,
            zen_mode: false,
            centered_layout: false,
            bottom_height: None,
            bottom_tab: None,
            bottom_hidden: false,
            find: None,
        }
    }
}

/// One window of the application.
struct WindowEntry {
    #[cfg(windows)]
    accessibility: Option<accesskit_winit::Adapter>,
    /// The id of the window: the events of the system say which window they
    /// belong to.
    id: WindowId,
    /// The window itself.
    ///
    /// A window that is being put aside keeps its handle: the window stays
    /// on the screen, it is only the state of the application that moves.
    handle: Option<Arc<Window>>,
    /// The renderer of the window: every window has a surface of its own.
    renderer: Option<Renderer>,
    title_bar_logo: Option<mobius_render::ImageId>,
    /// Why this window needs another frame. Repeated requests coalesce.
    invalidation: app_invalidation::PendingInvalidation,
    /// The state of the window, while it is not in front.
    state: WindowState,
}

/// 与 Agent 会话有关的状态：连接、输入框、滚动、历史与送给它的上下文。
pub struct AgentState {
    /// The agent session, started when the user asks for it.
    agent: Option<AgentSession>,
    /// The agent session that is being started, if one is.
    starting_agent: Option<StartingAgent>,
    /// Why the agent session could not be started, if that happened.
    agent_error: Option<String>,
    /// The question being written in the AI conversation panel.
    agent_input: RenameBox,
    /// Whether the AI conversation input owns the keyboard.
    agent_input_focused: bool,
    /// Whether the blinking caret was present in the last submitted frame.
    agent_caret_drawn: bool,
    agent_scroll: std::cell::Cell<Option<f32>>,
    agent_scroll_limit: std::cell::Cell<f32>,
    /// What the agent did, remembered from one run to the next.
    ///
    /// It is `None` until the entry point says otherwise: a test that opens
    /// an empty window must not read the history of the person who runs the
    /// tests.
    agent_history: Option<agent_history::History>,
    /// Where the history of the agent is remembered.
    agent_history_path: Option<PathBuf>,
    /// Restorable conversations, including branches, mode and model choice.
    conversations: ConversationStore,
    conversation_path: Option<PathBuf>,
    /// Questions sent in this process, used by Up/Down in the composer.
    prompt_history: Vec<String>,
    prompt_history_cursor: Option<usize>,
    /// Files and images attached to the next message.
    pending_attachments: Vec<Attachment>,
    agent_links: std::cell::RefCell<Vec<AgentLink>>,
    /// The history of the agent, as it is shown in the panel.
    ///
    /// It is `None` until the person asks to see it: a list that is always
    /// on screen is a list nobody reads.
    agent_history_text: Option<String>,
    /// Whether the panel of the agent is open.
    ///
    /// It starts **closed**: the panel is a third of the window, and a panel
    /// that says "not configured" on every run is a third of the window the
    /// text does not get. `Ctrl+Shift+Y` opens it, and a turn of the agent
    /// opens it on its own.
    agent_panel_open: bool,
    /// The question that was asked of the agent, when one is on its way.
    ///
    /// It is what the telemetry writes down when the turn ends: how long the
    /// work took and how many tokens it was worth ([ADR-0013] §6).
    agent_turn: Option<AgentTurn>,
    /// The material of the question that is being asked.
    ///
    /// The material is a piece of the context of the request: it is shown in
    /// the panel of the agent, and it travels with the question.
    pending_material: Vec<mobius_context::Piece>,
    /// Whether the context of the last snapshot is marked "only this
    /// machine".
    ///
    /// The mark is written by whoever built the snapshot
    /// ([ADR-0014] §5); the routing table reads it and decides whether the
    /// context may go where the agent endpoint is ([ADR-0013] §2).
    context_is_local_only: bool,
    /// The pieces of text that have already been read for the context.
    ///
    /// The context is cut again every time the file moves, and the text of a
    /// piece that did not change is not read again ([ADR-0014] §4). The cache
    /// is what knows which piece did not change.
    context_cache: context::Cache,
    /// What the machine is like right now.
    ///
    /// It is one of the four inputs of the routing table
    /// ([ADR-0013] §2): how much memory is free, whether the machine runs on
    /// the battery, and whether there is a device to run a model on.
    device_state: mobius_inference::Device,
    /// When the machine was last asked how it is.
    device_state_asked_at: Option<Instant>,
    /// How to start the agent endpoint, when it is configured explicitly.
    endpoint: Option<EndpointSettings>,
}

#[derive(Clone, Debug)]
struct AgentLink {
    bounds: Rect,
    path: String,
    line: Option<usize>,
}

/// 资源管理器：目录树、选中与拖动、剪贴板与就地改名。
pub struct ExplorerState {
    /// The files of the workspace, as a tree.
    ///
    /// A project of one folder has one tree; a workspace that names several
    /// folders has one tree for each of them.
    tree: Option<FileForest>,
    folder_opened_explicitly: bool,
    /// The dialog that asks for a folder, when it is open.
    ///
    /// The dialog runs on a thread of its own: the window keeps drawing
    /// while the person looks for a folder.
    folder_picker: Option<folder_picker::Pending>,
    /// The paths picked in the Explorer.
    ///
    /// More than one at a time, the way VS Code picks them: a click picks one,
    /// Ctrl+click adds one or takes it away, and Shift+click picks everything
    /// between the anchor and the row that was clicked.
    /// Whether the keyboard is on the tree of the Explorer.
    ///
    /// The tree takes the keys when a row is clicked: the arrow keys walk the
    /// rows, Enter opens them, F2 renames and Delete deletes — the keys VS
    /// Code gives the tree while its view has the focus.
    explorer_focus: bool,
    /// What was deleted lately, so that it can be put back.
    ///
    /// A deletion is not undone by the editor itself: the file is in the trash
    /// of the machine, and the entry says where it came from.
    explorer_deleted: Vec<DeletedEntry>,
    explorer_clipboard: Option<(PathBuf, bool)>,
    explorer_drag: Option<(PathBuf, Point)>,
    /// Shared, renderer-independent drag lifecycle used by the Explorer.
    explorer_drag_state: mobius_ui::drag_drop::DragDropState<PathBuf, PathBuf, PathBuf>,
    /// The row a file that is being dragged would land in.
    ///
    /// It is the row under the pointer while the file is being dragged, and it
    /// is drawn in the color of a place where a file may be put, the way VS
    /// Code draws it.
    explorer_drop_target: Option<PathBuf>,
    /// Shared identity/navigation model mirrored from the workspace forest.
    explorer_tree_state: mobius_ui::tree_state::TreeState<PathBuf>,
    /// The last directory pressed in the Explorer. A double click is one
    /// gesture: its second press must not immediately undo the first one.
    last_explorer_directory_click: Option<(PathBuf, Instant)>,
    explorer_refresh_at: Option<Instant>,
    /// The directories the tree has read, and the names they had.
    ///
    /// A file that another program makes or throws away is news for the tree:
    /// the names are compared now and then whether the panel is on screen or
    /// not, so that the tree does not stay wrong behind a closed panel.
    directory_watch: mobius_workspace::dirwatch::DirectoryWatcher,
    /// When the directories were looked at the last time.
    directory_watch_at: Option<Instant>,
    explorer_scroll: usize,
    /// The pending create, rename, or delete operation in the Explorer.
    explorer_edit: Option<(ExplorerEdit, RenameBox)>,
    /// The context menu opened over a file or folder in the Explorer.
    explorer_menu: Option<ExplorerMenu>,
    /// The directories that are open in the tree.
    ///
    /// They are read from the tree when it changes, and written into the
    /// session: a person who closes the window and comes back finds the
    /// folders open the way they were left.
    expanded_paths: Vec<PathBuf>,
    /// The letters that git writes next to the files that changed.
    ///
    /// They are worked out when git is asked about the repository, and kept:
    /// the tree is drawn on every frame, and git is not asked every frame.
    badges: BTreeMap<PathBuf, String>,
    /// The answer of git, when git is still working on it.
    ///
    /// Git is asked on a thread of its own: the window does not wait for the
    /// answer of a program of the machine.
    badges_result: Option<Receiver<std::result::Result<BTreeMap<PathBuf, String>, String>>>,
    /// When git was asked the last time.
    badges_asked_at: Option<Instant>,
    /// The box that filters the files of the tree, when it is open.
    ///
    /// It is open when the person asks for it. What is written in it says
    /// which files are shown: the tree that is drawn is the one the filter
    /// made, and the tree of the panel is left alone.
    explorer_filter: Option<RenameBox>,
    /// The tree that the filter made.
    filtered_tree: Option<FileForest>,
    /// The needle the filtered tree was made for.
    ///
    /// The tree is read from the disk again when the needle changes, and not
    /// for every frame: the tree is drawn on every frame, the disk is not read
    /// on every frame.
    filtered_needle: String,
}

/// 源代码管理：面板、分支、状态与提交框。
pub struct GitState {
    /// The panel of the changes of the repository, when it is open.
    git: Option<GitPanel>,
    panel_load: Option<app_git::GitPanelLoad>,
    /// The box that asks git something, when it is asking.
    git_box: Option<GitBox>,
    git_clone_result: Option<Receiver<std::result::Result<PathBuf, String>>>,
    remote: remote_repository::RemoteRepository,
    /// The branch the repository of the open file is on.
    ///
    /// Git is not asked every frame: the branch is read when the file
    /// changes and when the panel of the changes is opened.
    current_branch: Option<String>,
    /// What git knows about the files of the project.
    ///
    /// It is asked for once and then kept, so that the badge on the activity
    /// bar can say how many files changed without asking git every frame.
    source_control: Option<GitStatus>,
    /// The box that asks for the message of a commit, when it is open.
    commit_box: Option<RenameBox>,
    /// Whether the message in the box is the message of a new commit or the
    /// new message of the last one.
    ///
    /// Changing the message of the last commit is a different thing from
    /// making a commit, and the box has to know which one it is for.
    commit_box_is_an_amend: bool,
    /// Which message of the history the box is showing.
    ///
    /// The up and down keys walk through the messages that were written
    /// before, the way a shell walks through the commands that were run.
    /// `None` means the box is not showing a message of the history: it is
    /// showing what the person is writing.
    commit_box_history: Option<usize>,
    /// What the person was writing when they walked into the history.
    ///
    /// It comes back when they walk out of it again: a message of the
    /// history is not what they wrote.
    commit_box_saved: Option<String>,
    /// Whether the answer of the agent is wanted in the box.
    ///
    /// The agent is asked to write the message of a commit, and the answer
    /// lands in the box that asks for it. The answer of anything else stays
    /// in the panel of the agent.
    waiting_for_the_message: bool,
}

/// 调试：适配器、断点、变量与调用栈、控制台与启动配置。
pub struct DebugSessionState {
    /// The debug adapter, when one is named.
    debug_adapter: Option<AdapterConfig>,
    /// The debug session, when there is one.
    debug: Option<Debugger>,
    /// The breakpoints of the editor.
    ///
    /// They belong to the files and not to the session: they are there
    /// whether a session is running or not.
    breakpoints: Breakpoints,
    /// The box that asks for the condition of a breakpoint, when it is open.
    breakpoint_box: Option<CommandBox>,
    /// What the box that asks about a breakpoint is asking.
    ///
    /// The box asks one thing at a time: the condition that has to be true,
    /// or the number of the hit that stops the program.
    breakpoint_question: BreakpointQuestion,
    /// The line the box that asks for a condition is about.
    breakpoint_box_line: Option<u32>,
    /// The box that asks for an expression to be worked out, when it is open.
    debug_expression: Option<CommandBox>,
    /// The box that asks for the name of a function to stop in, when it is
    /// open.
    function_box: Option<CommandBox>,
    /// The box that asks for an expression to watch, when it is open.
    watch_box: Option<CommandBox>,
    /// The console of the debugger, when it is open.
    ///
    /// The console is the expression box kept open: the transcript of the
    /// adapter, and a line to type into, the way a REPL works.
    console: Option<Console>,
    /// The text of the question about the names that is on its way.
    ///
    /// One question at a time: a second one would come back after the first,
    /// and the first answer is about a text that is not there any more.
    completions_asked: Option<String>,
    /// The list that asks which configuration of `launch.json` to run.
    launch_picker: Option<launch::Picker>,
    /// The frame of the stack that was clicked on last, and when.
    ///
    /// Two clicks in a row on the same frame are a double click: they mean
    /// "take me to that place in the code".
    last_frame_click: Option<(usize, Instant)>,
}

/// 搜索、符号、快速打开与命令面板：面板状态与索引。
pub struct SearchState {
    /// The panel that finds text in the files of the project, when it is open.
    search: Option<SearchPanel>,
    search_caret_drawn: bool,
    /// The text that was in the box the last time.
    ///
    /// It is kept so that the person who searches twice does not have to
    /// type the same word twice.
    search_needle: String,
    /// The places the last search found.
    ///
    /// They are kept after the panel of the search is closed: the section of
    /// the side bar shows them, and the badge on the activity bar counts
    /// them.
    search_hits: Vec<SearchHit>,
    collapsed_search_files: std::collections::HashSet<PathBuf>,
    /// The index of the files of the project.
    ///
    /// It is shared with the panel of the search: an index that is made for
    /// one search is thrown away with the panel, and the next search would
    /// read every file of the project all over again.
    search_index: search::SharedIndex,
    /// The index of the project in vectors.
    ///
    /// It is shared with the panel of the search, and it is made on a thread
    /// of its own: making it means a vector for every block of every file of
    /// the project, and that takes long enough that the window must not wait
    /// for it.
    semantic_index: search::SharedSemanticIndex,
    /// The panel that lists the symbols of the project, when it is open.
    symbol_panel: Option<SymbolPanel>,
    /// The index of the symbols of the project.
    ///
    /// It is kept between the looks for symbols: the files that did not
    /// change are not read again, and the index is written down so that the
    /// next start of the editor does not begin from nothing.
    symbol_index: Option<SymbolIndex>,
    /// The Ctrl+P file picker.
    quick_open: Option<QuickOpen>,
    /// The panel that lists the commands, when it is open.
    palette: Option<CommandPalette>,
    replace_review: Option<ReplaceReview>,
    /// The commands that were run before.
    ///
    /// They are kept in the order they were run, the newest last.
    command_history: Vec<String>,
}

/// 语言服务：服务器、补全、诊断、导航与重命名。
pub struct LanguageState {
    /// The language server of the open document, if there is one.
    server: Option<LspClient>,
    /// The version the server is told next.
    server_generation: i64,
    inlay_hints: lsp::InlayHints,
    /// The kinds the server gave to the pieces of the open document.
    semantic_tokens: semantic_tokens::SemanticTokens,
    /// The lenses the server gave for the open document.
    code_lenses: code_lens::CodeLenses,
    /// The tip of the call the caret is in.
    signature_help: signature_help::SignatureHelp,
    /// Diagnostics kept by document URI for the Problems view.
    diagnostics: std::collections::HashMap<String, Vec<mobius_lsp::protocol::Diagnostic>>,
    /// The kind of location answer currently expected from the server.
    navigation_request: Option<NavigationRequest>,
    /// Places left behind by definition, reference, problem, and symbol jumps.
    navigation_back: Vec<NavigationPlace>,
    /// Places that can be revisited after going back.
    navigation_forward: Vec<NavigationPlace>,
    /// Whether the next ordinary language-server response is a hover answer.
    hover_pending: bool,
    /// The hover text shown beside the caret.
    hover: Option<String>,
    /// 指针停在文字上的地方：停下的时刻、那个地方和那个地方在正文里的位置。
    ///
    /// 悬浮提示是自己出来的：指针在文字上停住不动，编辑器就去问服务器指针
    /// 下面是什么。VS Code 也是这样做的。
    hover_resting_at: Option<(Instant, usize, Point)>,
    /// 已经问过悬浮提示的那个地方：同一个地方不再问第二次。
    hover_asked_at: Option<usize>,
    /// 悬浮提示画在哪里：指针问的和光标问的不是同一个地方。
    hover_point: Option<Point>,
    /// The question about the word at the caret that is on its way.
    ///
    /// The document and the word are kept, so that the answer can be matched
    /// to the question it belongs to.
    highlight_request: Option<(String, Range<usize>)>,
    /// The question about the word at the caret that was asked last.
    ///
    /// The same question is not asked twice: the answer would be the same
    /// answer.
    highlight_asked: Option<(String, Range<usize>)>,
    /// The document whose symbols are being asked for.
    ///
    /// The symbols are asked for twice: by the outline, which shows them in a
    /// panel, and by the row above the text, which shows only the ones the
    /// caret is in. The answer says which one asked for it.
    outline_request: Option<OutlineRequest>,
    /// The document whose links, folds and colours are being asked for.
    ///
    /// One request at a time: the three answers come on the same road, and
    /// the tab they belong to says which pane they go into.
    features_request: Vec<(mobius_lsp::DocumentQuery, String, TabId)>,
    /// When the features of the document were asked for the last time.
    features_asked_at: Option<Instant>,
    /// The parts the caret is in, and the text they were asked about.
    selection_request: Option<(String, u64)>,
    /// The name that was asked about in the workspace, and that is on its way.
    workspace_symbol_request: Option<String>,
    /// The name that was asked about in the workspace last.
    workspace_symbol_asked: Option<String>,
    /// The completions the server offered, when the list is open.
    completion: Option<CompletionPopup>,
    /// The places of the snippet that is being filled in, when there is one.
    ///
    /// The tab key walks through them: the caret goes to the next place, and
    /// what is typed stands in it instead.
    snippet: Option<completion::SnippetSession>,
    /// The items of the completion list the server was already asked about.
    ///
    /// The server sends the items with a short text about them, and the whole
    /// text is asked for when the person looks at the item. An item is only
    /// asked about once.
    completion_asked: Vec<String>,
    completion_request: Option<(i64, CompletionOrigin)>,
    completion_origin: Option<CompletionOrigin>,
    /// The things the server offers to do about the place of the caret, when
    /// the list is open.
    actions: Option<ActionPopup>,
    /// The file the code operations were asked about, and the version of its
    /// text when they were asked.
    ///
    /// The list may be picked long after the question was asked, and the tab
    /// on screen may be another one by then: the operations belong to the
    /// file that was asked about.
    action_target: Option<(String, u64)>,
    /// The formatting request that is on its way, and the version of the
    /// text it is about.
    ///
    /// A request that is on its way is not sent again, and an answer that
    /// comes back for a text that has changed since then is not put into the
    /// buffer.
    formatting: Option<u64>,
    /// The on-type formatting request that is on its way, and the version of
    /// the text it is about.
    ///
    /// It is the same rule as the formatting request above: an answer that
    /// comes back for a text that has changed since then is not put into the
    /// buffer.
    on_type_formatting: Option<u64>,
    /// Whether the server said that it does not format on type.
    ///
    /// A server that cannot do this is asked once, and after that it is not
    /// asked again: a server that cannot do a thing should not be troubled
    /// with it at every key stroke.
    on_type_off: bool,
    /// The prepare-rename request that is on its way, and the version of the
    /// text it is about.
    preparing_rename: Option<PrepareRename>,
    /// The rename that waits for the user to say yes.
    rename_preview: Option<RenamePreview>,
    /// The rename request that is on its way.
    ///
    /// The request is about one place in one document, and it is only good
    /// for the text that was there when it was made.
    renaming: Option<RenameRequest>,
    document_preview: Option<document_preview::Preview>,
    /// The last preview is kept while its source is on screen. Switching
    /// back to the same unchanged document can then be instantaneous.
    cached_document_preview: Option<document_preview::Preview>,
}

/// A terminal of the panel.
///
/// There can be more than one: a person who wants a shell to keep
/// running while another one is used has two terminals. Each one keeps
/// its own screen, its own cursor and its own shell.
pub struct TerminalSession {
    /// The terminal itself.
    pub terminal: terminal::Terminal,
    /// What the editor knows about the shell of it.
    ///
    /// The shell says when a command is done and how it went: the editor
    /// keeps that apart, the way VS Code does.
    pub shell: shell_integration::ShellState,
    /// The name of the profile the terminal was started with.
    pub profile: String,
    /// What the terminal has said.
    pub output: TaskOutput,
    /// Where the cursor is.
    pub cursor: Option<(u16, u16)>,
    /// The number of the terminal, so that the person can tell them apart.
    pub number: usize,
}

/// 任务与终端：正在跑的任务、输出、面板与终端光标。
pub struct TasksState {
    /// The task that is running, when there is one.
    task: Option<Task>,
    /// What the task has said.
    task_output: TaskOutput,
    /// What the task was asked to do.
    task_title: String,
    /// Whether the output panel of the task is open.
    task_panel: bool,
    /// The tasks of the project, as the file of the tasks says.
    ///
    /// The file is read when the window opens and when the person asks for
    /// the tasks again: a task that was written into the file is one that can
    /// be run.
    task_definitions: tasks_json::Tasks,
    /// The picker of the tasks, when it is open.
    task_picker: Option<task_picker::TaskPicker>,
    /// The picker of the terminal profiles, when it is open.
    profile_picker: Option<profile_picker::ProfilePicker>,
    /// The matchers that read the problems out of what the task says.
    matchers: Vec<problem_matcher::Matcher>,
    /// The problems that the task found.
    problems: Vec<problem_matcher::Problem>,
    /// The tasks that are waiting for their turn.
    ///
    /// The tasks that a task depends on are in the queue before it: they run
    /// first, one after another.
    queue: VecDeque<tasks_json::TaskDefinition>,
    /// The terminals of the panel.
    ///
    /// There is more than one: a person who wants a shell to keep running
    /// while another one is used has two terminals.
    terminals: Vec<TerminalSession>,
    /// The terminals of the panel, as the row of them is drawn.
    terminal_tabs: Vec<task::TerminalTab>,
    /// What the shell said about the last command.
    terminal_note: String,
    /// Which of the terminals is the one that is shown.
    active_terminal: usize,
    /// The command that was last run in the terminal.
    terminal_last_command: String,
    /// The command that is being typed in the terminal.
    terminal_command: String,
    /// Whether the keyboard is in the terminal.
    ///
    /// The terminal keeps running when the keyboard leaves it: `Esc` gives
    /// the keyboard back to the document, and the shell goes on.
    terminal_has_focus: bool,
}

/// 扩展：已安装的清单、宿主进程、贡献点、图标与市场面板。
pub struct ExtensionsState {
    /// The extensions that were found, and which of them are on.
    ///
    /// The list is read once when the window starts and again when the person
    /// switches one off: the folders of the extensions do not change under
    /// the editor's feet.
    extensions: Vec<extensions::Installed>,
    /// The folder the extensions of the user live in, when it is named.
    ///
    /// It is the folder of the user unless a caller names another one: the
    /// checks of this crate write in a folder of their own, and they must not
    /// touch the extensions of the person who runs them.
    extension_folder: Option<PathBuf>,
    /// Which extensions are switched off, and whether that is remembered.
    ///
    /// The file may be missing, which means every extension is on; a file
    /// that cannot be written is said out loud when a switch is flipped.
    extension_store: extensions::Store,
    /// Where the switches are kept.
    extension_store_path: Option<PathBuf>,
    /// What could not be read while looking for the extensions.
    extension_errors: Vec<String>,
    /// The host of the extensions, when one was started.
    ///
    /// The host is a program of its own: the editor starts it, asks it to
    /// load the extensions, and asks it to run their commands. It lives in
    /// the component `extension_host`, which knows nothing about the window.
    ///
    /// **There is one host per extension.** An extension that crashes takes
    /// nothing else with it, and the editor knows which extension every
    /// question comes from — which is what makes the permission of the
    /// extension mean something.
    extension_hosts: std::collections::BTreeMap<String, extension_host::Host>,
    /// What the extensions add to the editor: the themes, the languages, the
    /// snippets and the grammars.
    extension_contrib: extension_contrib::Contributions,
    /// The extensions whose languages are in the registry of the languages.
    ///
    /// The registry is global: the languages of an extension are in it, and
    /// they are taken out of it when the extension is gone. This is the list
    /// of the extensions to take them out of.
    registered_languages: Vec<String>,
    /// The grammars of the languages of the extensions, and how they are
    /// loaded.
    ///
    /// A grammar is a Wasm module, and reading it is slow: it is loaded on
    /// a thread of its own, and the file opens without waiting for it.
    grammar_loader: app_extension_languages::GrammarLoader,
    /// The themes the editor knows: the ones that are built in, and the ones
    /// the extensions add.
    ///
    /// The registry is worked out again when the extensions are read again:
    /// an extension that is taken away takes its theme with it.
    theme_registry: theme::Registry,
    /// The processes the extensions started.
    ///
    /// The editor holds them, because a process is something a person has to
    /// be able to see and to stop.
    extension_processes: Vec<extension_process::Spawned>,
    /// The answers of the network, for the extensions that asked for one.
    ///
    /// The request goes on a thread of its own: the window must not wait for
    /// the network.
    extension_net: extension_net::Answers,
    /// The program of the host, when one was named.
    ///
    /// It comes from the command line or from the environment. Without one
    /// there is no host, and a command of an extension says so when it is
    /// pressed.
    extension_host_program: Option<extension_host::HostProgram>,
    /// Why the host could not be started, when it could not.
    extension_host_problem: Option<String>,
    /// The commands the extensions add to the command table.
    ///
    /// The list is what the panel shows and what the command route reads:
    /// a command that belongs to an extension is run by the host.
    extension_commands: Vec<extension_host::ExtensionCommand>,
    /// The views the extensions add to the side bar.
    ///
    /// A view is a section of the side bar that belongs to an extension: the
    /// extension puts its own rows in it. The list is what the activity bar
    /// draws and what the side bar shows.
    extension_views: Vec<extension_host::ExtensionView>,
    /// The pictures the extensions brought, by the id of the view.
    ///
    /// They are read once and kept: a picture is read from the disk and
    /// rasterized, and that is work that does not have to happen again for
    /// every frame.
    extension_pictures: std::collections::BTreeMap<String, extension_icons::Picture>,
    /// The pictures that are on the GPU, by the id of the view.
    ///
    /// The colour is the one the picture was uploaded with: a mask takes the
    /// colour of the bar it is drawn on, and the bar changes with the theme.
    extension_picture_ids:
        std::collections::BTreeMap<String, (mobius_render::ImageId, (u8, u8, u8))>,
    /// The rows of every view, by the id of the view.
    ///
    /// The rows are what the extension last put in the view: they stay until
    /// the extension puts others there, or until the host is started again.
    extension_view_items: std::collections::HashMap<String, Vec<extension_host::ViewItem>>,
    /// The buttons the extensions put in the title bars of their views.
    ///
    /// A button is a way into a command of the extension: it is drawn on the
    /// right of the title of the view, and pressing it runs the command.
    extension_menu_buttons: Vec<extension_host::MenuButton>,
    /// The box that asks for the folder of the extension to install.
    ///
    /// The path is a text, so the box is the one that asks for a name.
    extension_box: Option<RenameBox>,
    /// The box that asks which extension is taken away.
    ///
    /// It is a list of the extensions that are installed, and the picked one
    /// is the one that goes.
    extension_pick_box: Option<ExtensionBox>,
    /// The box that lists the extensions of the markets.
    ///
    /// It is open while the person is looking at what a market has, and the
    /// picked one is the one that is installed.
    market_box: Option<MarketBox>,
    /// The markets that are being read, when there are some.
    loading_market: Option<LoadingMarket>,
    /// An extension that is being installed from a market, when there is one.
    installing_extension: Option<InstallingExtension>,
}

/// 设置：页面、用户设置、编码与保存策略、自动保存、热退出、缩放与遥测。
pub struct SettingsState {
    /// The page of the settings, when it is open.
    settings_page: Option<SettingsPage>,
    /// The page of the keys of the commands, when it is open.
    shortcuts_page: Option<ShortcutsPage>,
    /// The settings of the user, as the file of the user writes them.
    user_settings: UserSettings,
    /// The keys of the person and of the project.
    ///
    /// They are kept so that they can be put on the commands of the
    /// extensions when the extensions come: a key that is written down by
    /// hand is the key that counts, also on a command of an extension.
    user_keybindings: Vec<keybindings::Binding>,
    /// The secrets of the person: the values that must not leave the machine.
    ///
    /// The values are sealed with the account of the person, and they are
    /// never sent to a model: what is sent is the name of the secret.
    secrets: secrets::SecretStore,
    /// The sizes at which the highlighter gives up.
    ///
    /// The sizes belong to the window and not to a file: every file is
    /// highlighted the same way.
    policy: HighlightPolicy,
    /// Whether the spaces at the end of a line are taken away when a file
    /// is saved.
    trim_trailing_whitespace: bool,
    /// How the files are indented, when the person has said so.
    ///
    /// `None` means that the person has not said: the indentation is then
    /// read from the file itself.
    indent: Option<Indent>,
    /// Whether the indentation is read from the file itself.
    detect_indentation: bool,
    /// Which line ending a file is written with.
    ///
    /// `Eol::Auto` keeps the ending the file had when it was opened; the
    /// other two name the ending the person asked for.
    eol: Eol,
    /// Which encoding the files of the project are written in.
    ///
    /// `None` means that the person has not said: the editor then looks at
    /// each file and works out what it is written in, which is what almost
    /// every file needs.
    encoding: Option<Encoding>,
    /// Whether a line break is put at the end of the file when it is saved.
    insert_final_newline: bool,
    /// Whether the empty lines at the end of the file are taken away when it
    /// is saved.
    trim_final_newlines: bool,
    /// Whether the file is formatted by the language server when it is saved.
    format_on_save: bool,
    /// Whether the line is formatted by the language server while it is
    /// typed.
    ///
    /// It is on by default. The server says which characters it wants to hear
    /// about, and the editor asks about those and about nothing else.
    format_on_type: bool,
    /// The version of the text that the server has formatted.
    ///
    /// A file that has just been formatted is not formatted again: the server
    /// would say the same thing twice, and the second answer would be a
    /// change of the text that nobody asked for.
    formatted_at: Option<u64>,
    /// The file that is to be written again when its formatting comes.
    ///
    /// A save that could not wait for the server writes the file as it is and
    /// puts the tab here: when the answer arrives, that tab is formatted and
    /// written again. The tab is named, not the one in front: the person may
    /// have moved on to another file while the server was working.
    save_after_format: Option<TabId>,
    /// When the editor saves a file by itself.
    auto_save_mode: auto_save::Mode,
    /// How long the editor waits before it saves a file by itself.
    auto_save_delay: Duration,
    /// When each file was last changed, for the editor that waits a while
    /// before it saves.
    auto_save_timer: auto_save::Timer,
    /// Whether the keyboard was in the editor the last time the editor
    /// looked.
    ///
    /// The automatic save that waits for the focus to leave needs to know
    /// that the focus **left**: a keyboard that was never in the editor
    /// cannot leave it.
    auto_save_editor_focused: bool,
    /// Where the work that is not saved is kept.
    ///
    /// A machine that has no place for it keeps nothing: the work is then
    /// only in the editor, and a crash throws it away.
    hot_exit_folder: Option<PathBuf>,
    /// When the work that is not saved was written the last time.
    hot_exit_written_at: Option<Instant>,
    /// When the work that is not saved is kept.
    /// The hot exit mode.
    hot_exit_mode: hot_exit::Mode,
    /// How the editor treats the files that are too big to be treated like
    /// the others.
    ///
    /// The policy says how big a file may be, and what is turned off for a
    /// file that is too big: the language server, the heavy features, and
    /// the editing itself.
    large_file_policy: large_file::LargeFilePolicy,
    /// The sentences of the interface, in the language of the person.
    ///
    /// The language comes from the setting `uiLanguage`, and it is English
    /// until the person says otherwise. The translator is made once, at
    /// startup: the interface is in one language for the whole session.
    translator: i18n::Translator,
    /// The settings that are in force, and who says so.
    ///
    /// It is what the panel of the settings and the state line need to say:
    /// a size that the workspace has fixed cannot be changed here, and the
    /// person has to be told that.
    settings_in_force: workspace_settings::Resolved,
    /// Where the size is remembered.
    ///
    /// It is the file of the user, next to the file of the keys. A test may
    /// point it somewhere else: a test that changes the size must not write
    /// into the settings of the person who runs the tests.
    settings_path: Option<PathBuf>,
    /// Where the keys of the person are remembered.
    ///
    /// It is `None` until the entry point of the editor says otherwise: a
    /// test that changes a key must not write into the keys of the person
    /// who runs the tests, and an editor that was not told where the keys
    /// are keeps them in its memory only.
    keybindings_path: Option<PathBuf>,
    /// How big the text of the document is drawn.
    ///
    /// The size belongs to the window, not to a file: every file is drawn at
    /// the same size, and the size the person chose is remembered.
    ///
    /// This is the size that is **in force**: it may be the size of the
    /// workspace rather than the size of the user.
    zoom: Zoom,
    /// How big the text of the document is drawn, as the file of the user says.
    ///
    /// The size of the user and the size in force are two things: a workspace
    /// may have a size of its own, and the size of the user is still the size
    /// of the user.
    user_zoom: Zoom,
    /// The concrete monospace family used for editor and terminal text.
    /// An empty name uses the platform default.
    font_family: String,
    /// What the editor tells about how it is used.
    ///
    /// The level comes from the setting `telemetry.telemetryLevel`, and it is
    /// off until the person asks for it. Nothing leaves the machine by
    /// itself: the events are written to a file of the user.
    telemetry: telemetry::Telemetry,
    /// When the events were written to the file the last time.
    ///
    /// The events are not written on every frame: the window asks for them
    /// once in a while, so that a person who is busy typing does not make
    /// the editor write to the disk over and over.
    telemetry_written_at: Option<Instant>,
}

/// 会话：最近打开、窗口布局的保存与恢复。
pub struct SessionState {
    recent_projects: Vec<PathBuf>,
    /// The commands and the files that were used lately.
    ///
    /// The panel of the commands and the quick open put them first: the
    /// person reaches for the same command and the same file every day, and
    /// the editor should not make them look for them again.
    recent: recent::Recent,
    /// The messages of the commits that were made, by the repository.
    ///
    /// A person who commits many times a day writes similar messages, and
    /// the box that asks for one should not make them write them again. The
    /// messages are kept per repository: a message is about the code of
    /// that repository.
    commit_messages: commit_messages::CommitMessages,
    /// The roots of the project the window is working on.
    ///
    /// A project is told from another by its roots: the backups of the work
    /// that is not saved live in a folder of their own for each project, so
    /// that a window that opens one project does not put back the work of
    /// another.
    project_roots: Vec<PathBuf>,
    /// Whether the editor is putting a window back right now.
    ///
    /// The files of a window that is put back are not files that were opened
    /// now: they must not push the files that were opened lately to the front.
    restoring_window: bool,
    /// What the editor was doing the last time it was asked.
    ///
    /// The report of a crash says it, so the state is kept here as well: the
    /// line is only handed over when it changed, so the editor does not
    /// write the same line again and again.
    last_remembered_state: String,
    /// The workspace that is open, when there is one.
    ///
    /// A workspace is a file that names the folders of a project. While one is
    /// open, the file tree is its tree and not the folder of the file that
    /// happens to be open.
    open_workspace: Option<workspace_file::Workspace>,
    /// The title the window was last given.
    ///
    /// The title is set on the window only when it changes: a window system
    /// that is told the same title sixty times a second is a window system
    /// that is being wasted.
    last_title: Option<String>,
    /// Where the shape of the window is remembered.
    ///
    /// It is `None` until the entry point of the editor says otherwise: a
    /// test that opens an empty window must not read or write the session of
    /// the person who runs the tests.
    session_path: Option<PathBuf>,
    /// Whether the shape of the window could not be written the last time.
    ///
    /// The mistake is said once. The shape of the window changes often,
    /// and every save that failed would take the place of the message
    /// that the person is waiting for.
    session_saving_failed: bool,
    /// The layout that was written out last, when somebody asked for it.
    ///
    /// It is a cell, so that the layout can be written out without the whole
    /// application being made mutable for it.
    layout_written: std::cell::RefCell<Option<String>>,
    /// When the window was made.
    ///
    /// A window that has just been made is drawn again and again for a
    /// moment: the system throws away the first frames of a window that has
    /// just been shown, and a window that shows nothing until the mouse
    /// moves is a window that looks broken.
    window_made_at: Option<Instant>,
}

/// 窗口布局：侧栏与面板的宽度、分栏比例、Zen 模式与焦点所在的面板。
pub struct LayoutState {
    sidebar_width: f32,
    agent_width: Option<f32>,
    bottom_height: Option<f32>,
    bottom_tab: Option<BottomTab>,
    bottom_hidden: bool,
    split_ratios: Vec<Option<f32>>,
    zen_mode: bool,
    centered_layout: bool,
    fullscreen: bool,
    resizing_panel: Option<PanelEdge>,
    minimap_drag: Option<MinimapDrag>,
    /// The section the side bar shows, and whether it is shown at all.
    ///
    /// The section is a state: switching away and back again leaves the
    /// content of the section as it was.
    sidebar: SideBar,
    problem_scroll: usize,
    /// The filter of the problems panel.
    ///
    /// It is a filter of its own: a person who wants the problems about one
    /// file should not have to read through all of them.
    problem_filter: problem_filter::ProblemFilter,
    console_has_focus: bool,
    /// Whether the keyboard is on the activity bar.
    ///
    /// The keyboard is on one thing at a time: the terminal has it, the find
    /// bar has it, and when the person says so, the activity bar has it.
    activity_focus: bool,
}

#[derive(Clone, Copy, Debug)]
struct MinimapDrag {
    column: usize,
    tab: usize,
    start_y: f32,
    /// The first visible line, including the fraction hidden above the body.
    start_line: f32,
    /// The line the pointer currently asks the animated viewport to approach.
    target_line: f32,
    /// Whether the primary button is still holding the minimap.
    following: bool,
}

/// 浮在正文上的面板：提示、比较、另存为、改名与冲突。
pub struct PanelsState {
    /// The question the window is asking the user, if it is asking one.
    prompt: Option<Prompt>,
    /// The menu of the right button of the editor, when it is open.
    ///
    /// It floats over the text, the way the menu of the right button floats
    /// over the text in VS Code. Only one menu is open at a time.
    editor_menu: Option<EditorMenu>,
    /// The list that floats over the body, when it is open.
    ///
    /// The list is for the person to pick one thing: the files that were
    /// opened lately, or the encoding a file is to be read with.
    list_box: Option<ListBox>,
    /// The comparison of the file on disk with the buffer, when it is shown.
    ///
    /// The file was changed on disk while it was open: the two versions are
    /// put next to each other, so that the person can see what happened.
    compare: Option<Compare>,
    /// The box that asks for the path of the file to write.
    ///
    /// The path is a text, so the box is the one that asks for a name.
    save_as_box: Option<RenameBox>,
    /// The box that asks for the path of the folder to add to the workspace.
    ///
    /// The path is a text, so the box is the one that asks for a name.
    add_folder_box: Option<RenameBox>,
    /// The box that asks which folder of the workspace is taken out.
    ///
    /// A workspace may name several folders, so "take one out" cannot be
    /// answered by a name that is already known: the box lists the roots.
    remove_root_box: Option<RootBox>,
    /// The box that asks for the new name, when it is open.
    rename_box: Option<RenameBox>,
    /// The box that asks for a command, when it is open.
    command_box: Option<CommandBox>,
    /// The change the agent proposed for the file that is open, and the
    /// version of the buffer it was computed against.
    ///
    /// The version is what decides whether the change still fits: a change
    /// that was computed against an older version of the text has to be
    /// merged rather than applied.
    pending_diff: Option<PendingDiff>,
    /// The block of the proposed change the keys act on.
    selected_hunk: usize,
    /// The piece of context the keys act on.
    selected_context: usize,
    /// The conflicts between the buffer and the proposed change.
    ///
    /// They are settled one at a time; the merged text is written once they
    /// all are.
    conflicts: Option<PendingConflict>,
}

/// 开发模式：日志、开发面板与导出窗口图片。
pub struct DevState {
    /// Whether the editor was started in development mode.
    ///
    /// In development mode the editor writes what it says about itself into
    /// a file, so that a run nobody watched can still be read afterwards.
    dev: bool,
    /// The log of this run, when the editor is in development mode.
    ///
    /// It is shared with the subscriber that writes the lines of the
    /// libraries, so both end up in the same file.
    dev_log: Option<Arc<DevLog>>,
    /// The panel that shows what the editor is doing inside, when it is open.
    developer: Option<DeveloperPanel>,
    /// The status that was written to the log, so that it is written once.
    logged_status: Option<String>,
    /// The picture of the window that is asked for.
    ///
    /// The picture is taken from the frame that is on the screen: the editor
    /// draws the frame into a texture of its own, reads the pixels back and
    /// writes them as a PNG.
    export_picture: Option<std::path::PathBuf>,
}

/// 标签页：标签栏、固定与预览、关闭与拖动，以及标签与窗口的菜单。
pub struct TabsState {
    /// The tabs that are open.
    tabs: TabBar,
    /// Shared preview/pinning/MRU model; `TabBar` remains the document owner.
    tab_state: mobius_ui::tab_state::TabState<TabId>,
    closed_tabs: Vec<PathBuf>,
    images: std::collections::HashMap<TabId, OpenImage>,
    videos: std::collections::HashMap<TabId, OpenVideo>,
    /// The context menu opened over an editor tab.
    tab_menu: Option<TabMenu>,
    /// The menu of the bar that is open.
    app_menu: Option<MenuState>,
    tab_drag: Option<(TabId, Point)>,
    closing_all_tabs: bool,
    /// Whether the window is waiting for an answer before it goes.
    ///
    /// The window asks about the files that have changes in them before it
    /// closes, and the answer is given with the keyboard.
    closing_the_window: bool,
    /// Whether the window has to go once the answer is given.
    ///
    /// The window itself is closed by the event loop, and the event loop is
    /// only at hand there: the answer says "yes, the window may go", and the
    /// window goes in the next turn of the loop.
    close_the_window_is_wanted: bool,
}

struct OpenImage {
    path: PathBuf,
    width: u32,
    height: u32,
    texture: Option<ImageId>,
}

/// A video that is open in a tab: its player, and the picture on the screen.
struct OpenVideo {
    path: PathBuf,
    player: video::Player,
    /// The width and height of the last picture on the screen.
    width: u32,
    height: u32,
    texture: Option<ImageId>,
}

type LoadedText =
    Result<(mobius_workspace::Document, Option<Editor>), mobius_workspace::WorkspaceError>;

/// A file the explorer is opening in the background.
///
/// The click is answered at once and the reading happens on a thread of its
/// own: the five parts are which window asked, the tab the text goes in, the
/// path that was clicked, whether it is only a preview, and the text on its
/// way. The text arrives through the receiver, so the window can keep drawing
/// while the disk is read.
type ExplorerOpen = (
    winit::window::WindowId,
    TabId,
    PathBuf,
    bool,
    Receiver<(LoadedText, Option<String>)>,
);

/// Messages that wake the UI thread without waiting for its polling timer.
#[derive(Clone, Copy, Debug)]
enum AppEvent {
    /// A background producer has put a result in its existing channel.
    BackgroundReady,
}

pub struct NativeApplication {
    /// Shared focus, overlays, and notification state of the front window.
    ui: ui_runtime::WindowUiState,
    /// 标签页：标签栏、固定与预览、关闭与拖动，以及标签与窗口的菜单。
    tabs_state: TabsState,
    /// 开发模式：日志、开发面板与导出窗口图片。
    dev_state: DevState,
    /// 浮在正文上的面板：提示、比较、另存为、改名与冲突。
    panels_state: PanelsState,
    /// 窗口布局：侧栏与面板的宽度、分栏比例、Zen 模式与焦点所在的面板。
    layout_state: LayoutState,
    /// 会话：最近打开、窗口布局的保存与恢复。
    session_state: SessionState,
    /// 设置：页面、用户设置、编码与保存策略、自动保存、热退出、缩放与遥测。
    settings_state: SettingsState,
    /// 扩展：已安装的清单、宿主进程、贡献点、图标与市场面板。
    extensions_state: ExtensionsState,
    /// 任务与终端：正在跑的任务、输出、面板与终端光标。
    tasks_state: TasksState,
    /// 语言服务：服务器、补全、诊断、导航与重命名。
    language_state: LanguageState,
    /// 搜索、符号、快速打开与命令面板：面板状态与索引。
    search_state: SearchState,
    /// 调试：适配器、断点、变量与调用栈、控制台与启动配置。
    debug_state: DebugSessionState,
    /// 源代码管理：面板、分支、状态与提交框。
    git_state: GitState,
    /// 资源管理器：目录树、选中与拖动、剪贴板与就地改名。
    explorer_state: ExplorerState,
    /// 与 Agent 会话有关的状态：连接、输入框、滚动、历史与送给它的上下文。
    agent_state: AgentState,
    /// The windows that are open.
    ///
    /// The person may open a second window: every window has its own
    /// documents and its own shape, and they share the workspace, the
    /// language server, and everything else that belongs to the machine.
    ///
    /// The language server follows the window that is in front: it works on
    /// one document at a time, and the document is the one the person is
    /// looking at.
    windows: Vec<WindowEntry>,
    /// The window that is in front, as a place in the table of the windows.
    front_window: Option<usize>,
    // Shared across windows, which can write to the same destination.
    last_saved_session: Option<(PathBuf, session::Session)>,
    last_saved_workbench_layout: Option<(PathBuf, serde_json::Value)>,
    last_saved_recent: Option<(PathBuf, recent::Recent)>,
    explorer_loader: Option<app_session::ExplorerLoader>,
    explorer_open: Option<ExplorerOpen>,
    /// The event-loop door used by background producers to wake the UI.
    event_proxy: Option<EventLoopProxy<AppEvent>>,
    /// Whether a window was asked for that is not made yet.
    ///
    /// A window can only be made while the event loop is at hand, so the
    /// command asks for one and the event loop makes it.
    new_window_is_wanted: bool,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    /// The fault that is put into the editor on purpose: the device is lost.
    ///
    /// It is armed by the environment and by nothing else, so an editor that
    /// runs normally does not even know that the fault exists.
    fault: fault::DeviceLoss,
    input: TextInputState,
    modifiers: ModifiersState,
    /// The workspace services. The UI never touches the file system itself.
    workspace: Workspace,
    /// The last save or load error, shown in the status line.
    status: Option<String>,
    /// The messages that float over the window.
    ///
    /// Everything the editor has to say goes through here: a message that is
    /// only in the status bar is a message that is gone as soon as the next
    /// one comes.
    toasts: toast::Toasts,
    /// The theme the window is drawn with.
    ///
    /// The colors of the window come from it: a theme says what every
    /// part of the window looks like, so that the look of the editor
    /// can be changed without touching the code.
    theme: theme::Theme,
    /// Where the mouse is, in logical pixels.
    cursor: Option<Point>,
    /// The clicks that were made in a row, and where.
    ///
    /// A click that comes right after the one before it, in the same place,
    /// is a double click — and a third one in a row is a triple click. The
    /// double click picks the word under the pointer, the triple click picks
    /// the line, the way they do in VS Code.
    clicks: Clicks,
    window_focused: bool,
    last_gpu_poll: Option<std::time::Instant>,
    caret_blink_epoch: std::time::Instant,
    editor_carets_hidden: bool,
    pinned_paths: std::collections::HashSet<PathBuf>,
    /// The find bar, when it is open.
    find: Option<FindBar>,
    /// The pane of every tab, in the order of the tabs.
    panes: Vec<EditorPane>,
    /// The columns of the window, and the tabs in them.
    ///
    /// A window with one column shows one group of tabs. A window that is
    /// split shows two, and each of them has its own tabs and its own tab in
    /// front. The columns are the window: which column has the keyboard is
    /// asked of them, not remembered apart.
    groups: Groups,
    /// The files that are watched for changes outside the editor.
    detector: ChangeDetector,
    /// The undo stack of the workspace.
    ///
    /// One step in it is a change that touched several files at once: the
    /// person presses Ctrl+Z once, and every file of that change goes back.
    /// The undo stack of a document takes back one step of one document, so
    /// the two stacks have to be told apart: the newest change is the one
    /// that goes back.
    workspace_undo: workspace_undo::WorkspaceUndo,
    /// The commands of the editor.
    ///
    /// They are registered once: everything that asks "which command does
    /// this key run?" or "what can be done here?" asks them.
    commands: CommandRegistry,
    /// The suggestion the model offers at the caret.
    ///
    /// It is `None` when no model is named: the editor does not write code
    /// on its own, and it does not pretend to.
    inline: inline::Inline,
    /// The door between the work of the AI and the device.
    ///
    /// The completion of a line and the index of a project are work of the
    /// interactive and the background layers: they ask the scheduler of the
    /// device whether they may go, and the scheduler says no when the frame
    /// has no room for them.
    gpu_gate: gpu_gate::GpuGate,
    /// The GPU the windows draw on, made with the first window.
    ///
    /// One process has one device ([ADR-0012] §1): the second window shares
    /// the device, the queue and the memory of the first one, and only the
    /// surface is its own. It is `None` before the first window is made, and
    /// it is dropped when the device is lost so that the next window makes a
    /// new one.
    gpu: Option<Arc<GpuContext>>,
}

/// A change that conflicts with what the buffer holds.
#[derive(PartialEq, Eq)]
struct CompletionOrigin {
    tab: usize,
    uri: String,
    version: u64,
    caret: usize,
}

struct PendingConflict {
    /// The path the change is about.
    path: String,
    /// The merge, with its conflicts.
    merge: mobius_diff::Merge,
    /// The conflict the keys act on.
    selected: usize,
    /// What the user chose for each conflict.
    choices: Vec<mobius_diff::Choice>,
}

/// The comparison of the file on disk with the text in the editor.
///
/// The file was changed on disk while it was open. Both versions are put
/// next to each other, so that the person can see what happened before
/// deciding what to do.
struct Compare {
    /// The path of the file.
    path: String,
    /// The rows of the comparison.
    rows: Vec<compare::Difference>,
}

/// What the editor has to say to a host that asked something.
enum TheAnswer {
    /// The answer is ready now.
    Ready(Result<serde_json::Value, String>),
    /// The answer is on its way.
    ///
    /// The request went to the network on a thread of its own: the window
    /// must not wait for the network, and the answer comes back later.
    Later,
}

/// What the box that asks about a breakpoint is asking.
///
/// A breakpoint has two things to say about it, and they are not the same
/// thing: a **condition** says *what* has to be true for the program to stop
/// there, and a **hit condition** says *which time* it stops there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BreakpointQuestion {
    /// The condition that has to be true for the program to stop there.
    Condition,
    /// How many times the line has to be reached before the program stops there.
    HitCondition,
    /// The message that is written down when the program comes to that line.
    ///
    /// A breakpoint with a message is a **log point**: the program does not
    /// stop there, the adapter writes the message down and goes on.
    LogMessage,
}

impl BreakpointQuestion {
    /// The title of the box that asks this.
    fn title(self) -> &'static str {
        match self {
            BreakpointQuestion::Condition => "断点条件",
            BreakpointQuestion::HitCondition => "第几次命中才停",
            BreakpointQuestion::LogMessage => "记什么",
        }
    }

    /// What the box says about what to write in it.
    fn says(self) -> &'static str {
        match self {
            BreakpointQuestion::Condition => "写条件，回车记住；空的表示每次都停；Esc 取消",
            BreakpointQuestion::HitCondition => {
                "写第几次命中才停（比如 3），回车记住；空的表示每次都停；Esc 取消"
            }
            BreakpointQuestion::LogMessage => {
                "写要记的话（比如 \"到了 {value}\"），回车记住；空的表示不记，还是每次都停；Esc 取消"
            }
        }
    }
}

/// A rename request that is on its way.
#[derive(Clone, Debug)]
struct RenameRequest {
    /// The file the request is about.
    ///
    /// The renaming is about this file and not about the tab that happens
    /// to be on screen when the answer comes back.
    uri: String,
    /// The version of the text the request was made for.
    version: u64,
    /// The name the user asked for.
    new_name: String,
    /// The name the thing has now.
    old_name: String,
}

/// A prepare-rename request that is on its way.
struct PrepareRename {
    /// The file the request is about.
    uri: String,
    /// The version of the text the request was made for.
    version: u64,
}

/// A rename that waits for the user to say yes.
///
/// Nothing is changed until the user says so: a rename that touches thirty
/// places in six files is not something that happens because a key was
/// pressed.
struct RenamePreview {
    /// The changes the server wants to make.
    edit: WorkspaceEdit,
    /// The request the changes came from.
    request: RenameRequest,
    /// What the user is told about it.
    summary: rename::RenameSummary,
    /// The places that change in the file that is open.
    ///
    /// The other files are counted in the summary: their text is on the disk,
    /// and the editor does not read the disk to draw a preview.
    changes: Vec<rename::Change>,
}

/// What came of a change that was put into the files.
struct EditOutcome {
    /// Whether anything changed.
    changed: bool,
    /// How many files were changed.
    files: usize,
    /// How many of them were not open in the editor and were written to disk.
    written: usize,
    /// Why nothing was changed, when nothing was.
    reason: Option<String>,
}

impl EditOutcome {
    /// Nothing was changed, and this is why.
    fn failed(reason: String) -> Self {
        EditOutcome {
            changed: false,
            files: 0,
            written: 0,
            reason: Some(reason),
        }
    }
}

/// A change the agent proposed for the file that is open.
struct PendingDiff {
    /// The unified diff the agent sent.
    patch: Option<String>,
    /// The version of the buffer when the change arrived.
    base_version: u64,
    /// The text of the buffer when the change arrived.
    base_text: String,
    /// The path the change is about.
    path: String,
}

/// Where the log of a development run is written.
///
/// The log belongs to the folder the editor was started in: that is the
/// folder of the project when the editor is started from it, and the log of
/// a run is then next to the code that run was about.
pub fn dev_log_path() -> PathBuf {
    let folder = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    folder.join(".dev-logs").join("editor.log")
}

/// Where the keys of the person are remembered.
///
/// The keys are written in the file of the user, next to the file of the
/// settings. A machine that says none of the places where the files of a
/// user live has no file of the user, which is not an error.
pub fn user_keybindings_path() -> Option<PathBuf> {
    keybindings::user_path()
}

impl NativeApplication {}

/// The matchers that read the problems out of what a task says.
///
/// A matcher that is written wrong does not stop the task: the task runs,
/// and the mistake is said out loud.
fn the_matchers_of(
    definition: &tasks_json::TaskDefinition,
    root: &Path,
) -> (Vec<problem_matcher::Matcher>, Vec<String>) {
    let mut matchers = Vec::new();
    let mut errors = Vec::new();
    for spec in &definition.problem_matchers {
        match problem_matcher::Matcher::of_a_spec(spec, root) {
            Ok(matcher) => matchers.push(matcher),
            Err(error) => errors.push(format!("任务「{}」：{error}", definition.label)),
        }
    }
    (matchers, errors)
}

/// Whether the program of a path is there.
///
/// A path with a folder in it is looked for where it says. A path with
/// only a name in it is looked for in the folders of the path of the
/// system, the way a shell looks for it.
fn the_program_is_there(path: &str) -> bool {
    let place = Path::new(path);
    if place.components().count() > 1 {
        return place.is_file();
    }
    let Some(folders) = std::env::var_os("PATH") else {
        return false;
    };
    std::env::split_paths(&folders).any(|folder| folder.join(path).is_file())
}

/// The name of a language, the way a person reads it in the status bar.
///
/// A file the editor has no grammar for is not a failure: it is text, and the
/// bar says so.
///
/// The name comes out of the registry, so a language an extension brought is
/// named the way the extension named it.
fn language_label(language: Option<&LanguageId>) -> String {
    match language {
        Some(language) => registry::info_of(language)
            .map(|info| info.label.to_string())
            .unwrap_or_else(|| language.name().to_owned()),
        None => "纯文本".to_owned(),
    }
}

/// Reads the text out of every LSP hover shape used in practice.
fn hover_text(value: &serde_json::Value) -> Option<String> {
    match value {
        serde_json::Value::String(text) => Some(text.clone()),
        serde_json::Value::Array(parts) => {
            let text = parts
                .iter()
                .filter_map(hover_text)
                .collect::<Vec<_>>()
                .join("\n");
            (!text.is_empty()).then_some(text)
        }
        serde_json::Value::Object(object) => object
            .get("value")
            .or_else(|| object.get("contents"))
            .and_then(hover_text),
        _ => None,
    }
}

/// The letter a key stands for, when it stands for one.
///
/// A machine with a Chinese input method does not name the keys that are
/// pressed with Ctrl and Alt: the layout has no letters for that
/// combination, and the keys arrive unidentified. The virtual key code is the
/// same on every layout, so the letter is taken from there. The shortcuts
/// then work the same way wherever the editor runs.
fn key_letter<T: AsRef<str>>(key: &Key<T>) -> Option<char> {
    match key {
        Key::Character(character) => character.as_ref().chars().next(),
        Key::Unidentified(NativeKey::Windows(code)) => windows_key_character(*code),
        _ => None,
    }
}

/// The character a key of the Windows keyboard stands for.
///
/// The letters and the digits are their own code. The keys of the layout (the
/// backslash, the comma, the semicolon) have codes of their own, and those
/// codes are not characters: the backslash is 0xDC, and the character of
/// 0xDC is not a backslash at all. Without this table a shortcut with a
/// punctuation key in it can never be pressed.
fn windows_key_character(code: u16) -> Option<char> {
    let letter = char::from_u32(u32::from(code))?;
    if letter.is_ascii_alphanumeric() {
        return Some(letter);
    }
    match code {
        0xBA => Some(';'),
        0xBB => Some('='),
        0xBC => Some(','),
        0xBD => Some('-'),
        0xBE => Some('.'),
        0xBF => Some('/'),
        0xC0 => Some('`'),
        0xDB => Some('['),
        0xDC => Some('\\'),
        0xDD => Some(']'),
        0xDE => Some('\''),
        _ => None,
    }
}

/// The name of a key that has one, written the way the commands write it.
///
/// `F9` is `f9`, `Enter` is `enter`: the name is the same in the command
/// table and in the key that was pressed, so the two can be compared.
fn key_name<T: AsRef<str>>(key: &Key<T>) -> Option<String> {
    let Key::Named(named) = key else {
        return None;
    };
    let name = match named {
        NamedKey::Enter => "enter",
        NamedKey::Escape => "escape",
        NamedKey::Tab => "tab",
        NamedKey::Space => "space",
        NamedKey::Backspace => "backspace",
        NamedKey::Delete => "delete",
        NamedKey::Home => "home",
        NamedKey::End => "end",
        NamedKey::PageUp => "pageup",
        NamedKey::PageDown => "pagedown",
        NamedKey::ArrowUp => "arrowup",
        NamedKey::ArrowDown => "arrowdown",
        NamedKey::ArrowLeft => "arrowleft",
        NamedKey::ArrowRight => "arrowright",
        NamedKey::F1 => "f1",
        NamedKey::F2 => "f2",
        NamedKey::F3 => "f3",
        NamedKey::F4 => "f4",
        NamedKey::F5 => "f5",
        NamedKey::F6 => "f6",
        NamedKey::F7 => "f7",
        NamedKey::F8 => "f8",
        NamedKey::F9 => "f9",
        NamedKey::F10 => "f10",
        NamedKey::F11 => "f11",
        NamedKey::F12 => "f12",
        _ => return None,
    };
    Some(name.to_owned())
}

/// Whether the key changes the text of the document.
///
/// The keys that only move the caret do not change anything, so they still
/// work in a file that is read-only: a person has to be able to look around
/// in a file they cannot change.
fn the_key_changes_the_text<T: AsRef<str>>(key: &Key<T>) -> bool {
    match key {
        Key::Named(NamedKey::Backspace)
        | Key::Named(NamedKey::Delete)
        | Key::Named(NamedKey::Enter) => true,
        // A letter is typed into the document. The undo and the redo are
        // letters with a modifier, and they change the text as well.
        Key::Character(_) => true,
        _ => false,
    }
}

/// The path of a file, the way a condition reads it.
///
/// The separators are slashes, the way VS Code writes them, so that a
/// condition that looks for a folder works on every machine.
fn the_path_as_text(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The key that was pressed, written the way the commands write it.
///
/// `Ctrl+Shift+P` is `ctrl+shift+p`. A modifier on its own is not a key: it
/// says nothing back, and the panel that waits for a key keeps waiting.
fn keybinding_text<T: AsRef<str>>(modifiers: ModifiersState, key: &Key<T>) -> Option<String> {
    let base = match key_letter(key) {
        Some(letter) => letter.to_lowercase().to_string(),
        None => key_name(key)?,
    };
    let mut text = String::new();
    if modifiers.control_key() {
        text.push_str("ctrl+");
    }
    if modifiers.alt_key() {
        text.push_str("alt+");
    }
    if modifiers.shift_key() {
        text.push_str("shift+");
    }
    text.push_str(&base);
    Some(text)
}

/// What the symbols of a document were asked for.
///
/// The symbols answer two questions: the outline shows them all in a panel,
/// and the row above the text shows only the ones the caret is in. The answer
/// goes to one or both, and the caller says which.
#[derive(Clone, Debug, PartialEq, Eq)]
struct OutlineRequest {
    /// The document the symbols are about.
    uri: String,
    /// The tab of the document, if it is open.
    tab: Option<TabId>,
    /// Whether the panel of the outline is opened with the answer.
    panel: bool,
}

/// The symbols of a document, as the entries of the symbol panel.
///
/// The symbols come as a tree: a class has the methods it has. The panel
/// shows a list, so the tree is walked and the depth of every symbol is
/// kept with it.
fn outline_entries(
    path: &Path,
    symbols: &[mobius_lsp::protocol::DocumentSymbol],
) -> Vec<SymbolEntry> {
    let mut entries = Vec::new();
    for symbol in symbols {
        push_outline_entry(&mut entries, path, symbol, 0);
    }
    entries
}

/// Puts a symbol, and the symbols inside it, into the list.
fn push_outline_entry(
    entries: &mut Vec<SymbolEntry>,
    path: &Path,
    symbol: &mobius_lsp::protocol::DocumentSymbol,
    depth: usize,
) {
    entries.push(SymbolEntry {
        path: path.to_path_buf(),
        name: symbol.name.clone(),
        kind: lsp::symbol_kind_of(symbol.kind),
        line: symbol.selection_range.start.line as usize + 1,
        column: symbol.selection_range.start.character as usize + 1,
        depth,
    });
    for child in &symbol.children {
        push_outline_entry(entries, path, child, depth + 1);
    }
}

/// Whether a key is the space bar.
///
/// The window system may say that the space is a named key or that it is a
/// character, and both are the space.
fn is_space<T: AsRef<str>>(key: &Key<T>) -> bool {
    match key {
        Key::Named(NamedKey::Space) => true,
        Key::Character(character) => character.as_ref() == " ",
        _ => false,
    }
}

/// Whether the key is the comma, whatever the keyboard layout says.
///
/// The comma opens the settings panel, and a machine with a Chinese input
/// method does not name the keys that are pressed with Ctrl: the virtual key
/// code is the same on every layout, so it is the second opinion.
fn is_comma<T: AsRef<str>>(key: &Key<T>) -> bool {
    match key {
        Key::Character(character) => character.as_ref() == ",",
        // VK_OEM_COMMA, the key the comma is on.
        Key::Unidentified(NativeKey::Windows(code)) => *code == 0xBC,
        _ => false,
    }
}

/// Shows a path in the file manager of the machine.
///
/// The path is picked there, the way VS Code shows a file in Explorer: the
/// folder is opened and the file is selected in it.
fn reveal_in_the_file_manager(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The file manager of Windows does not wait: it hands the work to the
        // window that is already running and leaves at once, so nothing is
        // waited for here either.
        let mut command = std::process::Command::new("explorer.exe");
        if path.is_dir() {
            command.arg(path);
        } else {
            command.arg(format!("/select,{}", path.display()));
        }
        command.creation_flags(0x0800_0000);
        command
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let folder = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        std::process::Command::new("xdg-open")
            .arg(folder)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// Opens a file with the program the machine uses for it.
///
/// The editor does not open it: the program of the machine does, the way the
/// file manager opens a picture when it is double-clicked. The file may not
/// be text at all, and the machine knows better than the editor does.
fn open_with_the_default_program(path: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // `start` is a command of the command line and not a program of its
        // own, so it is run by the shell: the empty quotes after it are the
        // title of the window that opens, and not the name of the program.
        let mut command = std::process::Command::new("cmd");
        command.args(["/c", "start", ""]).arg(path);
        command.creation_flags(0x0800_0000);
        command
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(path)
            .spawn()
            .map(|_| ())
            .map_err(|error| error.to_string())
    }
}

/// Whether the key is the enter key, whatever the keyboard layout says.
///
/// A machine with a Chinese input method does not name the keys that are
/// pressed with a modifier: the virtual key code is the same on every
/// layout, so it is the second opinion.
fn is_enter<T: AsRef<str>>(key: &Key<T>) -> bool {
    match key {
        Key::Named(NamedKey::Enter) => true,
        // VK_RETURN, the key the enter is on.
        Key::Unidentified(NativeKey::Windows(code)) => *code == 0x0D,
        _ => false,
    }
}

/// Whether the byte is one of the brackets that are matched with each other.
fn is_bracket(byte: u8) -> bool {
    matches!(byte, b'(' | b')' | b'[' | b']' | b'{' | b'}')
}

/// The caret, when it is next to a bracket.
///
/// The highlighter is only asked about the bracket next to the caret. A caret
/// in the middle of a word has nothing to do with brackets, and a question
/// about it would copy the whole document for nothing.
fn wanted_caret(buffer: &mobius_text::Buffer, caret: usize) -> Option<usize> {
    let before = if caret > 0 {
        buffer.slice_from(caret - 1).first().copied()
    } else {
        None
    };
    let after = buffer.slice_from(caret).first().copied();
    if before.is_some_and(is_bracket) || after.is_some_and(is_bracket) {
        Some(caret)
    } else {
        None
    }
}

fn validate_explorer_name(name: &str) -> Result<(), String> {
    let mut components = Path::new(name).components();
    if matches!(components.next(), Some(std::path::Component::Normal(part)) if part == name)
        && components.next().is_none()
        && !name.contains(['/', '\\', ':'])
    {
        Ok(())
    } else {
        Err("请输入单个文件名或文件夹名".to_owned())
    }
}

#[cfg(windows)]
fn read_windows_clipboard() -> Result<String, String> {
    use std::os::windows::process::CommandExt;
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command",
            "$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false); Get-Clipboard -Raw"])
        .creation_flags(0x0800_0000)
        .output()
        .map_err(|error| format!("Could not read the clipboard: {error}"))?;
    if output.status.success() {
        String::from_utf8(output.stdout)
            .map_err(|_| "Clipboard text is not valid UTF-8.".to_owned())
    } else {
        Err("Could not read the clipboard.".to_owned())
    }
}

#[cfg(windows)]
fn write_windows_clipboard(value: &str) -> Result<(), String> {
    use std::{
        io::Write,
        os::windows::process::CommandExt,
        process::{Command, Stdio},
    };
    let mut child = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command",
            "$ErrorActionPreference = 'Stop'; [Console]::InputEncoding = [Text.UTF8Encoding]::new($false); Set-Clipboard -Value ([Console]::In.ReadToEnd())"])
        .creation_flags(0x0800_0000).stdin(Stdio::piped()).spawn()
        .map_err(|error| error.to_string())?;
    child
        .stdin
        .take()
        .ok_or("剪贴板进程没有输入管道")?
        .write_all(value.as_bytes())
        .map_err(|error| error.to_string())?;
    let status = child.wait().map_err(|error| error.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err(status.to_string())
    }
}

/// The index of the symbols that was written down, if it is there.
///
/// The file is in the folder of the cache of the project it belongs to: every
/// project has a cache of its own, so the index of one project is not thrown
/// away by opening another one.
///
/// A file that is not there is not a mistake: it is the first run, and the
/// index is made when the panel of the symbols is opened. A file that is there
/// and cannot be read **is** said out loud: the index is a cache, and a cache
/// that cannot be read is made again, but the person is told why it was not
/// there.
fn the_symbol_index_of(
    settings_path: Option<&Path>,
    roots: &[PathBuf],
) -> Result<Option<SymbolIndex>, String> {
    let Some(settings) = settings_path else {
        return Ok(None);
    };
    let Some(folder) = mobius_workspace::cache::the_folder_of(settings, roots) else {
        return Ok(None);
    };
    let path = folder.join(mobius_workspace::index::THE_FILE);
    if !path.exists() {
        return Ok(None);
    }
    match SymbolIndex::load_from(&path) {
        Ok(index) => Ok(Some(index)),
        Err(error) => Err(format!("符号索引 {} 读不出来：{error}", path.display())),
    }
}

/// The index of the meaning that was written down, if it is there.
///
/// The file is in the folder of the cache of the project it belongs to: every
/// project has a cache of its own, so the index of one project is not thrown
/// away by opening another one.
///
/// A file that is not there is not a mistake: it is the first run, and the
/// index is made when the panel of the search is opened. A file that is there
/// and cannot be read **is** said out loud: the index is a cache, and a cache
/// that cannot be read is made again, but the person is told why it was not
/// there.
fn the_semantic_index_of(
    settings_path: Option<&Path>,
    roots: &[PathBuf],
) -> Result<Option<mobius_workspace::semantic::SemanticIndex>, String> {
    let Some(settings) = settings_path else {
        return Ok(None);
    };
    let Some(folder) = mobius_workspace::cache::the_folder_of(settings, roots) else {
        return Ok(None);
    };
    let path = folder.join(mobius_workspace::semantic::THE_FILE);
    if !path.exists() {
        return Ok(None);
    }
    match mobius_workspace::semantic::SemanticIndex::load_from(&path) {
        Ok(index) => Ok(Some(index)),
        Err(error) => Err(format!("语义索引 {} 读不出来：{error}", path.display())),
    }
}

/// Whether a setting says where a model is.
///
/// The models are asked again when one of these changes: the endpoints come
/// out of the file of the settings, and the file is written after the setting
/// is put in force.
fn is_an_endpoint_of_a_model(id: &str) -> bool {
    matches!(
        id,
        ai_endpoints::COMPLETION_URL
            | ai_endpoints::COMPLETION_MODEL
            | ai_endpoints::EMBEDDING_URL
            | ai_endpoints::EMBEDDING_MODEL
    )
}

/// The folders of the project the file belongs to.
///
/// It is what the editor will look at when the panel of the search is opened:
/// the folder that holds the manifest of the project, or the folders a
/// workspace file names. The cache of the project is looked for under this
/// name, so it has to be the same answer the editor gives later.
fn the_roots_of_the_project(path: Option<&Path>) -> Vec<PathBuf> {
    let Some(path) = path else {
        return Vec::new();
    };
    // A workspace file names its own folders: the folder it stands in is not
    // the project.
    if workspace_file::is_workspace_file(path) {
        return workspace_file::Workspace::open(path)
            .map(|workspace| workspace.roots.into_iter().map(|root| root.path).collect())
            .unwrap_or_default();
    }
    vec![lsp::workspace_root(path)]
}

/// Fills the window with the color of the editor, before it has a picture.
///
/// A window that is on the screen before it has been painted shows the white
/// of a place that was never filled in. Windows fills such a place with the
/// brush of the class of the window, so the brush of the class of the editor
/// is given the color of the editor: the window comes on the screen in the
/// color it is going to stay in, and the picture that follows is not a change
/// of color but only the arrival of the parts that were missing.
#[cfg(windows)]
fn fill_the_window_with_the_color_of_the_editor(
    window: &winit::window::Window,
    color: mobius_render::Color,
) {
    use windows::Win32::Foundation::{COLORREF, HWND};
    use windows::Win32::Graphics::Gdi::CreateSolidBrush;
    use windows::Win32::UI::WindowsAndMessaging::{GCLP_HBRBACKGROUND, SetClassLongPtrW};
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let red = (color.r.clamp(0.0, 1.0) * 255.0).round() as u32;
    let green = (color.g.clamp(0.0, 1.0) * 255.0).round() as u32;
    let blue = (color.b.clamp(0.0, 1.0) * 255.0).round() as u32;
    let brush = unsafe { CreateSolidBrush(COLORREF(red | (green << 8) | (blue << 16))) };
    if brush.is_invalid() {
        return;
    }
    let hwnd = HWND(handle.hwnd.get() as *mut std::ffi::c_void);
    unsafe {
        // The brush belongs to the class of the window, and the class uses
        // it as long as the window lives, so the brush is not destroyed.
        let _ = SetClassLongPtrW(hwnd, GCLP_HBRBACKGROUND, brush.0 as isize);
    }
}

/// Does nothing: the window of a system that has no brush is painted in the
/// color of the system.
#[cfg(not(windows))]
fn fill_the_window_with_the_color_of_the_editor(
    _window: &winit::window::Window,
    _color: mobius_render::Color,
) {
}
