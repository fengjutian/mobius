//! The icons of the chrome of the editor.
//!
//! The shapes that used to be drawn here — discs, rings, triangles, outlines —
//! said "some kind of button" and nothing more. The editor now carries the
//! glyphs of **Codicons**, the icon font of Visual Studio Code, so that the
//! activity bar and the marks in front of file names read the way they do in
//! the editor people already know.
//!
//! The font is part of the editor (it is not installed on the machine):
//! `editor/assets/codicons/codicon.ttf`, with its licenses next to it. The
//! family of a run of icon text is [`TextFamily::Icon`], which the renderer
//! loads from memory.
//!
//! Every icon names the codepoint of its glyph. The font says its ascent is
//! the whole em, so a glyph drawn at `font-size = the size of the box` fills
//! the box; centering the glyph is centering the box in the room the caller
//! gives.

use mobius_render::{Color, FrameScene, Rect, TextFamily, TextStyle};

/// The size of the icon of an activity.
pub const ACTIVITY_SIZE: f32 = 20.0;

/// One icon of the chrome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Icon {
    /// The files of the project.
    Files,
    /// The text that is looked for.
    Search,
    /// The changes git knows about.
    SourceControl,
    /// The debugger.
    Debug,
    /// The extensions.
    Extensions,
    /// The AI conversation.
    Chat,
    /// Problems reported by language servers.
    Problems,
    /// A file of code.
    FileCode,
    /// A file that says how something is run or built.
    FileSetting,
    /// A file that is read by a person.
    FileText,
    /// A picture.
    FilePicture,
    /// A file that names the folders of a project.
    FileWorkspace,
    /// A file the editor does not know.
    File,
    /// A folder that is closed.
    Folder,
    /// A folder that is open.
    FolderOpened,
    /// The mark of a folder that is folded open.
    ChevronDown,
    /// The mark of a folder that is folded shut.
    ChevronRight,
    Close,
    /// Application settings.
    Settings,
    NewFile,
    NewFolder,
    Refresh,
    CollapseAll,
    Ellipsis,
    Replace,
    Globe,
    Json,
    Markdown,
    Package,
    Rocket,
    Color,
}

impl Icon {
    /// The codepoint of the glyph in the icon font.
    ///
    /// The numbers come from the `codicon.css` of the package, whose comments
    /// name every icon; they are written here so that the font can be updated
    /// without hunting for magic numbers in the drawing code.
    pub fn codepoint(self) -> char {
        match self {
            Icon::Files => '\u{eaf0}',
            Icon::Search => '\u{ea6d}',
            Icon::SourceControl => '\u{ea68}',
            Icon::Debug => '\u{eb91}',
            Icon::Extensions => '\u{eae6}',
            Icon::Chat => '\u{ea6b}',
            Icon::Problems => '\u{ea87}',
            Icon::FileCode => '\u{eae9}',
            Icon::FileSetting => '\u{eb51}',
            Icon::FileText => '\u{ec5e}',
            Icon::FilePicture => '\u{eaea}',
            Icon::FileWorkspace => '\u{eb57}',
            Icon::File => '\u{ea7b}',
            Icon::Folder => '\u{ea83}',
            Icon::FolderOpened => '\u{eaf7}',
            Icon::ChevronDown => '\u{eab4}',
            Icon::ChevronRight => '\u{eab6}',
            Icon::Close => '\u{ea76}',
            Icon::Settings => '\u{eaf8}',
            Icon::NewFile => '\u{ea7f}',
            Icon::NewFolder => '\u{ea80}',
            Icon::Refresh => '\u{eb37}',
            Icon::CollapseAll => '\u{eac5}',
            Icon::Ellipsis => '\u{ea7c}',
            Icon::Replace => '\u{eb3d}',
            Icon::Globe => '\u{eb01}',
            Icon::Json => '\u{ea91}',
            Icon::Markdown => '\u{eb1d}',
            Icon::Package => '\u{eb29}',
            Icon::Rocket => '\u{eb44}',
            Icon::Color => '\u{eb5c}',
        }
    }

    /// The name of the icon in the font, for the tests and for a log.
    pub fn name(self) -> &'static str {
        match self {
            Icon::Files => "files",
            Icon::Search => "search",
            Icon::SourceControl => "source-control",
            Icon::Debug => "debug-alt",
            Icon::Extensions => "extensions",
            Icon::Chat => "comment",
            Icon::Problems => "error",
            Icon::FileCode => "file-code",
            Icon::FileSetting => "settings-gear",
            Icon::FileText => "file-text",
            Icon::FilePicture => "file-media",
            Icon::FileWorkspace => "split-vertical",
            Icon::File => "symbol-file",
            Icon::Folder => "folder",
            Icon::FolderOpened => "folder-opened",
            Icon::ChevronDown => "chevron-down",
            Icon::ChevronRight => "chevron-right",
            Icon::Close => "close",
            Icon::Settings => "gear",
            Icon::NewFile => "new-file",
            Icon::NewFolder => "new-folder",
            Icon::Refresh => "refresh",
            Icon::CollapseAll => "collapse-all",
            Icon::Ellipsis => "ellipsis",
            Icon::Replace => "replace",
            Icon::Globe => "globe",
            Icon::Json => "symbol-structure",
            Icon::Markdown => "markdown",
            Icon::Package => "package",
            Icon::Rocket => "rocket",
            Icon::Color => "symbol-color",
        }
    }
}

/// The glyph of that name in the icon font.
///
/// The name is the one the font calls the picture by: `beaker`, `rocket`,
/// `gear`. A name that the font does not have is `None` — the caller decides
/// what to draw instead, and saying so is better than drawing a glyph that
/// is not the one that was asked for.
///
/// This is what lets an **extension bring an icon of its own**: it writes the
/// name of a glyph in its manifest, and the editor draws that glyph.
pub fn codepoint_of_name(name: &str) -> Option<char> {
    mobius_render::icon_codepoint(name)
}

/// Draws an icon in the room the caller gives it.
///
/// The glyph is centered in `rect` and is drawn at the size of the smaller
/// side, so that an icon in a wide row and in a square box look the same.
pub fn draw(scene: &mut FrameScene, viewport: Rect, rect: Rect, icon: Icon, color: Color) {
    push_glyph(scene, viewport, rect, icon.codepoint(), color, false);
}

pub fn draw_overlay(scene: &mut FrameScene, viewport: Rect, rect: Rect, icon: Icon, color: Color) {
    push_glyph(scene, viewport, rect, icon.codepoint(), color, true);
}

/// Draws the glyph of that name in the room the caller gives it.
///
/// It says whether it was drawn: a name that the icon font does not have is
/// not drawn at all, and the caller puts something else there instead. An
/// extension that asks for an icon that is not there must not take the place
/// of the icon of the editor.
pub fn draw_by_name(
    scene: &mut FrameScene,
    viewport: Rect,
    rect: Rect,
    name: &str,
    color: Color,
) -> bool {
    match codepoint_of_name(name) {
        Some(glyph) => {
            push_glyph(scene, viewport, rect, glyph, color, false);
            true
        }
        None => false,
    }
}

/// Draws one glyph of the icon font.
fn push_glyph(scene: &mut FrameScene, viewport: Rect, rect: Rect, glyph: char, color: Color, overlay: bool) {
    let size = rect.size.width.min(rect.size.height).max(1.0);
    let bounds = Rect::new(
        rect.origin.x + (rect.size.width - size) / 2.0,
        rect.origin.y + (rect.size.height - size) / 2.0,
        size,
        size,
    );
    let style = TextStyle {
        clip: viewport,
        color,
        font_size: size,
        line_height: size,
        family: TextFamily::Icon,
    };
    if overlay {
        scene.push_overlay_text(glyph.to_string(), bounds, style);
    } else {
        scene.push_text(glyph.to_string(), bounds, style);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Icon; 31] = [
        Icon::Files,
        Icon::Search,
        Icon::SourceControl,
        Icon::Debug,
        Icon::Extensions,
        Icon::Chat,
        Icon::Problems,
        Icon::FileCode,
        Icon::FileSetting,
        Icon::FileText,
        Icon::FilePicture,
        Icon::FileWorkspace,
        Icon::File,
        Icon::Folder,
        Icon::FolderOpened,
        Icon::ChevronDown,
        Icon::ChevronRight,
        Icon::Close,
        Icon::Settings,
        Icon::NewFile,
        Icon::NewFolder,
        Icon::Refresh,
        Icon::CollapseAll,
        Icon::Ellipsis,
        Icon::Replace,
        Icon::Globe,
        Icon::Json,
        Icon::Markdown,
        Icon::Package,
        Icon::Rocket,
        Icon::Color,
    ];

    #[test]
    fn every_icon_has_a_glyph_of_its_own() {
        let mut seen: Vec<char> = Vec::new();
        for icon in ALL {
            let glyph = icon.codepoint();
            assert!(
                !seen.contains(&glyph),
                "{} has the glyph of another icon",
                icon.name()
            );
            seen.push(glyph);
        }
    }

    #[test]
    fn the_glyphs_are_the_ones_the_font_of_codicons_names() {
        // The numbers of the package's `codicon.css`. A font that is updated
        // and moves a glyph has to be walked through here, not guessed at.
        assert_eq!(Icon::Files.codepoint(), '\u{eaf0}');
        assert_eq!(Icon::Search.codepoint(), '\u{ea6d}');
        assert_eq!(Icon::SourceControl.codepoint(), '\u{ea68}');
        assert_eq!(Icon::Debug.codepoint(), '\u{eb91}');
        assert_eq!(Icon::Extensions.codepoint(), '\u{eae6}');
        assert_eq!(Icon::FileCode.codepoint(), '\u{eae9}');
    }

    #[test]
    fn every_icon_is_the_glyph_the_font_calls_it_by() {
        // The names written down here are the names of the font, and the
        // numbers are the ones of the font too: an icon that is not the one
        // the font has would draw the wrong picture, or nothing at all.
        for icon in ALL {
            assert_eq!(
                codepoint_of_name(icon.name()),
                Some(icon.codepoint()),
                "{} is not the glyph the font has",
                icon.name()
            );
        }
    }

    #[test]
    fn an_icon_of_an_extension_is_drawn_by_its_name() {
        let mut scene = FrameScene::default();
        let drawn = draw_by_name(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            Rect::new(10.0, 20.0, 20.0, 20.0),
            "beaker",
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert!(drawn, "the font has a glyph of that name");
        assert_eq!(scene.glyph_runs.len(), 1, "one glyph");
        let run = &scene.glyph_runs[0];
        assert_eq!(run.family, TextFamily::Icon);
        assert_eq!(run.text, codepoint_of_name("beaker").unwrap().to_string());
        assert_eq!(run.font_size, 20.0);
    }

    #[test]
    fn an_icon_that_the_font_does_not_have_is_not_drawn() {
        let mut scene = FrameScene::default();
        let drawn = draw_by_name(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            Rect::new(10.0, 20.0, 20.0, 20.0),
            "not-an-icon-at-all",
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert!(!drawn, "there is no such glyph");
        assert!(scene.glyph_runs.is_empty(), "nothing was drawn");
    }

    #[test]
    fn an_icon_is_drawn_as_one_run_of_the_icon_family() {
        let mut scene = FrameScene::default();
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            Rect::new(10.0, 20.0, 20.0, 20.0),
            Icon::Search,
            Color::rgb(1.0, 1.0, 1.0),
        );
        assert_eq!(scene.glyph_runs.len(), 1, "one glyph");
        let run = &scene.glyph_runs[0];
        assert_eq!(run.family, TextFamily::Icon);
        assert_eq!(run.text, Icon::Search.codepoint().to_string());
        assert_eq!(run.font_size, 20.0);
        assert_eq!(run.bounds.origin.x, 10.0);
        assert_eq!(run.bounds.origin.y, 20.0);
    }

    #[test]
    fn an_icon_is_centered_in_a_room_that_is_not_square() {
        let mut scene = FrameScene::default();
        draw(
            &mut scene,
            Rect::new(0.0, 0.0, 100.0, 100.0),
            Rect::new(0.0, 0.0, 40.0, 20.0),
            Icon::Files,
            Color::rgb(1.0, 1.0, 1.0),
        );
        let run = &scene.glyph_runs[0];
        assert_eq!(run.font_size, 20.0, "the smaller side is the size");
        assert_eq!(run.bounds.origin.x, 10.0, "the middle of the row");
    }
}
