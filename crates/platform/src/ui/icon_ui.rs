pub(crate) mod icons {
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
    pub const ACTIVITY_SIZE: f32 = 24.0;

    /// One icon of the chrome.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Icon {
        /// The files of the project.
        Files,
        /// The text that is looked for.
        Search,
        SearchLarge,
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
        CaseSensitive,
        WholeWord,
        Regex,
        Check,
        CircleFilled,
        Layout,
        LayoutSidebarLeft,
        LayoutPanel,
        LayoutSidebarRight,
        ChromeMinimize,
        ChromeMaximize,
        ChromeClose,
        BreakpointConditional,
        Globe,
        Json,
        Markdown,
        Package,
        Rocket,
        History,
        DebugStop,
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
                Icon::SearchLarge => '\u{ec70}',
                Icon::SourceControl => '\u{ea68}',
                Icon::Debug => '\u{eb91}',
                Icon::Extensions => '\u{eae6}',
                Icon::Chat => '\u{ec4f}',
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
                Icon::CaseSensitive => '\u{eab1}',
                Icon::WholeWord => '\u{eb7e}',
                Icon::Regex => '\u{eb38}',
                Icon::Check => '\u{eab2}',
                Icon::CircleFilled => '\u{ea71}',
                Icon::Layout => '\u{ebeb}',
                Icon::LayoutSidebarLeft => '\u{ebf3}',
                Icon::LayoutPanel => '\u{ebf2}',
                Icon::LayoutSidebarRight => '\u{ebf4}',
                Icon::ChromeMinimize => '\u{eaba}',
                Icon::ChromeMaximize => '\u{eab9}',
                Icon::ChromeClose => '\u{eab8}',
                Icon::BreakpointConditional => '\u{eaa7}',
                Icon::Globe => '\u{eb01}',
                Icon::Json => '\u{ea91}',
                Icon::Markdown => '\u{eb1d}',
                Icon::Package => '\u{eb29}',
                Icon::Rocket => '\u{eb44}',
                Icon::History => '\u{ea82}',
                Icon::DebugStop => '\u{ead7}',
                Icon::Color => '\u{eb5c}',
            }
        }

        /// The name of the icon in the font, for the tests and for a log.
        pub fn name(self) -> &'static str {
            match self {
                Icon::Files => "files",
                Icon::Search => "search",
                Icon::SearchLarge => "search-large",
                Icon::SourceControl => "source-control",
                Icon::Debug => "debug-alt",
                Icon::Extensions => "extensions",
                Icon::Chat => "chat-sparkle",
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
                Icon::CaseSensitive => "case-sensitive",
                Icon::WholeWord => "whole-word",
                Icon::Regex => "regex",
                Icon::Check => "check",
                Icon::CircleFilled => "circle-filled",
                Icon::Layout => "layout",
                Icon::LayoutSidebarLeft => "layout-sidebar-left",
                Icon::LayoutPanel => "layout-panel",
                Icon::LayoutSidebarRight => "layout-sidebar-right",
                Icon::ChromeMinimize => "chrome-minimize",
                Icon::ChromeMaximize => "chrome-maximize",
                Icon::ChromeClose => "chrome-close",
                Icon::BreakpointConditional => "debug-breakpoint-conditional",
                Icon::Globe => "globe",
                Icon::Json => "symbol-structure",
                Icon::Markdown => "markdown",
                Icon::Package => "package",
                Icon::Rocket => "rocket",
                Icon::History => "history",
                Icon::DebugStop => "debug-stop",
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

    pub fn draw_overlay(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        icon: Icon,
        color: Color,
    ) {
        push_glyph(scene, viewport, rect, icon.codepoint(), color, true);
    }

    pub fn centered_rect(rect: Rect, size: f32) -> Rect {
        let size = size.min(rect.size.width).min(rect.size.height);
        Rect::new(
            rect.origin.x + (rect.size.width - size) / 2.0,
            rect.origin.y + (rect.size.height - size) / 2.0,
            size,
            size,
        )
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
    fn push_glyph(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        glyph: char,
        color: Color,
        overlay: bool,
    ) {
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

        const ALL: [Icon; 47] = [
            Icon::Files,
            Icon::Search,
            Icon::SearchLarge,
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
            Icon::CaseSensitive,
            Icon::WholeWord,
            Icon::Regex,
            Icon::Check,
            Icon::CircleFilled,
            Icon::Layout,
            Icon::LayoutSidebarLeft,
            Icon::LayoutPanel,
            Icon::LayoutSidebarRight,
            Icon::ChromeMinimize,
            Icon::ChromeMaximize,
            Icon::ChromeClose,
            Icon::BreakpointConditional,
            Icon::Globe,
            Icon::Json,
            Icon::Markdown,
            Icon::Package,
            Icon::Rocket,
            Icon::History,
            Icon::DebugStop,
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
}

pub mod file_icons {
    //! The little mark in front of the name of a file.
    //!
    //! A column of names says nothing about what the files are: a name does not
    //! say whether it is code, a setting, a piece of text or a picture. The mark
    //! says it, in the colour and the glyph of the kind of the file.
    //!
    //! The kind is worked out from the name of the file; the glyph is one of the
    //! Codicons the editor carries (`crate::icons`), so a file of code has the
    //! mark a person knows from their editor, not a shape made up here.

    use std::path::Path;

    use mobius_render::{Color, FrameScene, Rect};

    use crate::icons;
    use crate::theme::Palette;

    /// The size of the mark.
    pub const SIZE: f32 = 13.0;
    /// The space between the mark and the name of the file.
    pub const GAP: f32 = 5.0;

    /// The kind of thing a file is.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Kind {
        /// Something that is written by a person and read by a machine.
        Code,
        /// Something that says how a program is to be run.
        Setting,
        /// Something that is read by a person.
        Text,
        /// A picture.
        Picture,
        /// The file that names the folders of a project.
        Workspace,
        /// Something the editor does not know.
        Other,
    }

    impl Kind {
        /// The kind of a file, worked out from its name.
        ///
        /// The name of the file says what it is: a file that ends in `.rs` is
        /// code, one that ends in `.toml` is a setting. The letters do not have
        /// to be written in small ones: `.RS` is the same kind of file as `.rs`.
        pub fn of(path: &Path) -> Kind {
            let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
                return Kind::Other;
            };
            match extension.to_lowercase().as_str() {
                "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "c" | "h" | "cc" | "cpp" | "hpp"
                | "go" | "java" | "rb" | "php" | "cs" | "swift" | "kt" | "scala" | "sh" | "ps1"
                | "html" | "htm" | "css" | "scss" | "sass" | "astro" | "mjs" | "cjs" | "sql"
                | "lua" => Kind::Code,
                "toml" | "json" | "yaml" | "yml" | "ini" | "cfg" | "conf" | "xml" | "env"
                | "properties" | "lock" => Kind::Setting,
                "md" | "txt" | "log" | "rst" | "adoc" | "csv" => Kind::Text,
                "png" | "jpg" | "jpeg" | "gif" | "bmp" | "svg" | "ico" | "webp" => Kind::Picture,
                "code-workspace" => Kind::Workspace,
                _ => Kind::Other,
            }
        }

        /// The name of the kind, for the person.
        pub fn label(self) -> &'static str {
            match self {
                Kind::Code => "代码",
                Kind::Setting => "配置",
                Kind::Text => "文本",
                Kind::Picture => "图片",
                Kind::Workspace => "工作区",
                Kind::Other => "文件",
            }
        }
    }

    /// The colour of the mark of a kind.
    ///
    /// Every kind has a colour of its own, so that the kinds can be told apart
    /// without reading the names. The colours are the ones the theme gives.
    pub fn color_of(kind: Kind, theme: &Palette) -> Color {
        match kind {
            // The mark of a file of code.
            Kind::Code => theme.window.file_icon_code,
            // The mark of a setting.
            Kind::Setting => theme.window.file_icon_setting,
            // The mark of a piece of text.
            Kind::Text => theme.window.file_icon_text,
            // The mark of a picture.
            Kind::Picture => theme.window.file_icon_picture,
            // The mark of the file that names the folders of a project.
            Kind::Workspace => theme.window.file_icon_workspace,
            // The mark of a file the editor does not know.
            Kind::Other => theme.window.file_icon_other,
        }
    }

    /// Draws the mark of a kind.
    ///
    /// Every kind has a glyph of its own as well as a colour: a sheet with code
    /// marks in it for a file of code, a gear for a setting, a sheet of lines for
    /// a piece of text, a picture mark for a picture and a plain sheet for a file
    /// the editor does not know.
    pub fn draw(scene: &mut FrameScene, viewport: Rect, rect: Rect, kind: Kind, theme: &Palette) {
        let color = color_of(kind, theme);
        icons::draw(scene, viewport, rect, icon_of(kind), color);
    }

    pub fn draw_path(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        path: &Path,
        theme: &Palette,
    ) {
        let kind = Kind::of(path);
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        let icon = match name.to_ascii_lowercase().as_str() {
            "package.json"
            | "package-lock.json"
            | "pnpm-lock.yaml"
            | "pnpm-workspace.yaml"
            | "yarn.lock"
            | "cargo.lock" => icons::Icon::Package,
            _ => match extension.to_ascii_lowercase().as_str() {
                "astro" => icons::Icon::Rocket,
                "html" | "htm" => icons::Icon::Globe,
                "css" | "scss" | "sass" => icons::Icon::Color,
                "json" => icons::Icon::Json,
                "md" | "markdown" => icons::Icon::Markdown,
                _ => return draw(scene, viewport, rect, kind, theme),
            },
        };
        icons::draw(scene, viewport, rect, icon, color_of(kind, theme));
    }

    /// The glyph of a kind of file.
    pub fn icon_of(kind: Kind) -> icons::Icon {
        match kind {
            Kind::Code => icons::Icon::FileCode,
            Kind::Setting => icons::Icon::FileSetting,
            Kind::Text => icons::Icon::FileText,
            Kind::Picture => icons::Icon::FilePicture,
            Kind::Workspace => icons::Icon::FileWorkspace,
            Kind::Other => icons::Icon::File,
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The colors of the window, as the default theme gives them.
        fn theme() -> Palette {
            let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
            Palette {
                text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
                window,
            }
        }

        /// The kind of a file with the given name.
        fn kind_of(name: &str) -> Kind {
            Kind::of(Path::new(name))
        }

        #[test]
        fn the_name_of_the_file_says_what_kind_of_file_it_is() {
            assert_eq!(kind_of("main.rs"), Kind::Code);
            assert_eq!(kind_of("Cargo.toml"), Kind::Setting);
            assert_eq!(kind_of("notes.md"), Kind::Text);
            assert_eq!(kind_of("logo.png"), Kind::Picture);
            assert_eq!(kind_of("mystery.qqq"), Kind::Other);
        }

        #[test]
        fn the_letters_of_the_name_do_not_have_to_be_small() {
            assert_eq!(kind_of("MAIN.RS"), Kind::Code);
            assert_eq!(kind_of("Photo.PNG"), Kind::Picture);
        }

        #[test]
        fn a_file_without_a_name_is_a_file_the_editor_does_not_know() {
            assert_eq!(kind_of("LICENSE"), Kind::Other);
            assert_eq!(kind_of(""), Kind::Other);
        }

        #[test]
        fn a_workspace_file_has_a_mark_of_its_own() {
            assert_eq!(kind_of("project.code-workspace"), Kind::Workspace);
            assert_eq!(kind_of("PROJECT.CODE-WORKSPACE"), Kind::Workspace);
        }

        #[test]
        fn every_kind_has_a_colour_of_its_own() {
            let kinds = [
                Kind::Code,
                Kind::Setting,
                Kind::Text,
                Kind::Picture,
                Kind::Workspace,
                Kind::Other,
            ];
            for (index, kind) in kinds.iter().enumerate() {
                for other in kinds.iter().skip(index + 1) {
                    assert_ne!(
                        color_of(*kind, &theme()),
                        color_of(*other, &theme()),
                        "the colours differ"
                    );
                }
            }
        }

        #[test]
        fn every_kind_is_drawn() {
            let mut scene = FrameScene::default();
            let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
            let rect = Rect::new(10.0, 10.0, SIZE, SIZE);
            for kind in [
                Kind::Code,
                Kind::Setting,
                Kind::Text,
                Kind::Picture,
                Kind::Workspace,
                Kind::Other,
            ] {
                let before = scene.glyph_runs.len();
                draw(&mut scene, viewport, rect, kind, &theme());
                assert_eq!(scene.glyph_runs.len(), before + 1, "the mark is drawn");
                assert_eq!(
                    scene.glyph_runs[before].family,
                    mobius_render::TextFamily::Icon,
                    "the mark is a glyph of the icon font"
                );
            }
        }

        #[test]
        fn the_kinds_are_told_apart_by_their_glyph_too() {
            let viewport = Rect::new(0.0, 0.0, 800.0, 600.0);
            let rect = Rect::new(10.0, 10.0, SIZE, SIZE);
            let mut glyphs: Vec<String> = Vec::new();
            for kind in [
                Kind::Code,
                Kind::Setting,
                Kind::Text,
                Kind::Picture,
                Kind::Workspace,
                Kind::Other,
            ] {
                let mut scene = FrameScene::default();
                draw(&mut scene, viewport, rect, kind, &theme());
                let glyph: Vec<String> = scene
                    .glyph_runs
                    .iter()
                    .map(|run| run.text.clone())
                    .collect();
                glyphs.push(glyph.join(" "));
            }
            // No two kinds are drawn the same way, so that the marks are told
            // apart even without the colours.
            for (index, glyph) in glyphs.iter().enumerate() {
                for other in glyphs.iter().skip(index + 1) {
                    assert_ne!(glyph, other, "the glyphs differ");
                }
            }
        }
    }
}
