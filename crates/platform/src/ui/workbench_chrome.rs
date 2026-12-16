pub(crate) mod activity_bar {
    //! The bar with the activities, on the left of the window.
    //!
    //! The bar is the way into the side bar: every activity is one section of
    //! it. Clicking an activity shows its section, clicking it again hides the
    //! side bar — the way VS Code does it.
    //!
    //! The component knows nothing about the editor: it says which activities
    //! there are, where they are drawn, and which one was clicked.

    use mobius_render::{Color, FrameScene, ImageId, Point, Rect};

    use crate::icons;
    use crate::theme::Palette;

    /// The height of one activity on the bar.
    pub const ITEM_HEIGHT: f32 = 48.0;
    /// The size of the icon of an activity.
    const ICON_SIZE: f32 = icons::ACTIVITY_SIZE;
    /// Codicons have a little more empty room on the right of their em box.
    /// Move activity glyphs one pixel right so their visible strokes, rather
    /// than only the font box, are centred in the bar.
    const ICON_OPTICAL_OFFSET_X: f32 = 1.0;
    /// The size of the badge that tells how much there is.
    const BADGE_HEIGHT: f32 = 14.0;

    /// One of the things the side bar can show.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Activity {
        /// The files of the project.
        Files,
        /// The text that was found in the files.
        Search,
        /// The files that git knows have changed.
        SourceControl,
        /// The breakpoints and the session of the debugger.
        Debug,
        /// The extensions of the editor.
        Extensions,
        /// Problems reported by language servers.
        Problems,
        /// The AI conversation on the right of the editor.
        Agent,
    }

    impl Activity {
        /// All of them, in the order they are drawn.
        pub const ALL: [Activity; 7] = [
            Activity::Files,
            Activity::Search,
            Activity::SourceControl,
            Activity::Debug,
            Activity::Extensions,
            Activity::Problems,
            Activity::Agent,
        ];

        /// The name of it, for the person.
        pub fn label(self) -> &'static str {
            match self {
                Activity::Files => "资源管理器",
                Activity::Search => "搜索",
                Activity::SourceControl => "源代码管理",
                Activity::Debug => "调试",
                Activity::Extensions => "扩展",
                Activity::Problems => "问题",
                Activity::Agent => "AI 助手",
            }
        }

        /// The id of it, the way it is written down.
        pub fn id(self) -> &'static str {
            match self {
                Activity::Files => "files",
                Activity::Search => "search",
                Activity::SourceControl => "sourceControl",
                Activity::Debug => "debug",
                Activity::Extensions => "extensions",
                Activity::Problems => "problems",
                Activity::Agent => "agent",
            }
        }

        /// The sections of the side bar that belong to the editor.
        pub fn sections() -> Vec<Section> {
            Activity::ALL
                .iter()
                .map(|one| Section::Builtin(*one))
                .collect()
        }
    }

    /// One thing the side bar can show.
    ///
    /// The editor has sections of its own, and an extension may add one of its
    /// own: a **view**. The two are told apart by the thing itself, so that a
    /// section can be named, drawn and picked without knowing where it came from.
    #[derive(Clone, Debug)]
    pub enum Section {
        /// One of the editor's own.
        Builtin(Activity),
        /// A view that an extension added.
        ///
        /// The id says **which** view it is; the name is what the person reads.
        /// Two sections with one id are one section, whatever their names say.
        View {
            /// The id of the view.
            id: String,
            /// The name the person reads above it.
            name: String,
            /// The icon of the extension that added it, when it has one.
            ///
            /// It is the name of a glyph of the editor's icon font: the extension
            /// brings the icon of its own, and this is where it is written down.
            icon: Option<String>,
            /// The picture of the extension that added it, when it has one.
            ///
            /// It is a picture file (`.png`, `.svg`) that the extension brought
            /// with it. It is drawn in the place of the glyph.
            picture: Option<ImageId>,
        },
    }

    impl Section {
        /// The identity of the section: the id of the view, or the activity.
        pub fn id(&self) -> String {
            match self {
                Section::Builtin(activity) => activity.id().to_owned(),
                Section::View { id, .. } => id.clone(),
            }
        }

        /// The name the person reads.
        pub fn label(&self) -> &str {
            match self {
                Section::Builtin(activity) => activity.label(),
                Section::View { name, .. } => name,
            }
        }
    }

    /// Two sections are one section when they say the same id.
    ///
    /// The name of a view is what the person reads, not what the view **is**: two
    /// sections with one id are one section, and the names may differ.
    impl PartialEq for Section {
        fn eq(&self, other: &Self) -> bool {
            self.id() == other.id()
        }
    }

    impl Eq for Section {}

    impl std::hash::Hash for Section {
        fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
            self.id().hash(state);
        }
    }

    /// The numbers that are drawn on the activities.
    ///
    /// The numbers are drawn on the icons, so that the person sees that there is
    /// something to look at without going to look at it.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Badges {
        /// How many hits the last search found.
        pub search: usize,
        /// How many files git knows have changed.
        pub source_control: usize,
        /// How many breakpoints there are.
        pub debug: usize,
        /// How many diagnostics language servers reported.
        pub problems: usize,
    }

    impl Badges {
        /// The number that is drawn on the activity, if there is one.
        pub fn of(&self, section: &Section) -> Option<usize> {
            let count = match section {
                Section::Builtin(Activity::Search) => self.search,
                Section::Builtin(Activity::SourceControl) => self.source_control,
                Section::Builtin(Activity::Debug) => self.debug,
                Section::Builtin(Activity::Problems) => self.problems,
                Section::Builtin(Activity::Files)
                | Section::Builtin(Activity::Extensions)
                | Section::Builtin(Activity::Agent) => 0,
                // A view of an extension has no number of its own yet.
                Section::View { .. } => 0,
            };
            (count > 0).then_some(count)
        }
    }

    /// The section the side bar shows, and whether it is shown at all.
    ///
    /// The section is a state: switching to another one and back again leaves
    /// the content of the section as it was.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct SideBar {
        /// The section that is on screen.
        pub section: Section,
        /// Whether the side bar is shown.
        pub open: bool,
    }

    impl Default for SideBar {
        fn default() -> Self {
            SideBar {
                section: Section::Builtin(Activity::Files),
                open: true,
            }
        }
    }

    impl SideBar {
        /// The activity that was picked.
        ///
        /// Picking the activity that is on screen hides the side bar; picking
        /// another one shows that one. This is the way VS Code does it.
        pub fn pick(&mut self, section: Section) {
            if self.open && self.section == section {
                self.open = false;
                return;
            }
            self.section = section;
            self.open = true;
        }

        /// Shows the section, whether it is shown already or not.
        pub fn show(&mut self, section: Section) {
            self.section = section;
            self.open = true;
        }

        /// Hides the side bar.
        pub fn hide(&mut self) {
            self.open = false;
        }

        /// Whether the side bar is shown.
        pub fn is_open(&self) -> bool {
            self.open
        }

        /// The section that is on screen, if the side bar is shown.
        pub fn selected(&self) -> Option<&Section> {
            self.open.then_some(&self.section)
        }

        /// The section after this one, going round to the first one.
        ///
        /// The list is the one that is on screen: the editor's own sections and
        /// the views the extensions added. A section that is not in the list any
        /// more (an extension was taken away) falls back to the first one.
        pub fn next(&self, sections: &[Section]) -> Section {
            if sections.is_empty() {
                return self.section.clone();
            }
            match sections.iter().position(|one| one == &self.section) {
                Some(index) => sections[(index + 1) % sections.len()].clone(),
                None => sections[0].clone(),
            }
        }

        /// The section before this one, going round to the last one.
        pub fn previous(&self, sections: &[Section]) -> Section {
            if sections.is_empty() {
                return self.section.clone();
            }
            match sections.iter().position(|one| one == &self.section) {
                Some(index) => sections[(index + sections.len() - 1) % sections.len()].clone(),
                None => sections[sections.len() - 1].clone(),
            }
        }
    }

    /// One activity on the bar.
    #[derive(Clone, Debug, PartialEq)]
    pub struct ActivityItem {
        /// Which section it is.
        pub section: Section,
        /// The number that is drawn on the icon, if there is one.
        pub badge: Option<usize>,
        /// Whether this is the activity that is on screen.
        pub selected: bool,
        /// Where the icon is drawn.
        pub rect: Rect,
    }

    /// The bar with the activities.
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct ActivityBar {
        /// The activities, in the order they are drawn.
        pub items: Vec<ActivityItem>,
    }

    impl ActivityBar {
        /// Works out where every activity is drawn.
        ///
        /// `selected` is the section that is on screen. When the side bar is
        /// hidden there is none, and no activity is picked.
        ///
        /// The **views** are the sections the extensions added: they come after
        /// the editor's own, in the order the extensions were found.
        pub fn layout(
            bar: Rect,
            selected: Option<&Section>,
            badges: &Badges,
            views: &[Section],
        ) -> ActivityBar {
            let mut all = Activity::sections();
            all.extend(views.iter().cloned());
            let items = all
                .iter()
                .enumerate()
                .map(|(index, section)| ActivityItem {
                    section: section.clone(),
                    badge: badges.of(section),
                    selected: selected == Some(section),
                    rect: Rect::new(
                        bar.origin.x,
                        bar.origin.y + index as f32 * ITEM_HEIGHT,
                        bar.size.width,
                        ITEM_HEIGHT,
                    ),
                })
                .collect();
            ActivityBar { items }
        }

        /// The section that was clicked, if one was.
        pub fn hit(&self, point: Point) -> Option<Section> {
            self.items
                .iter()
                .find(|item| item.rect.contains(point))
                .map(|item| item.section.clone())
        }
    }

    /// Draws the bar and its icons.
    ///
    /// The icons are made of shapes, not of pictures: the editor has no images of
    /// its own, and a shape that fits the theme is worth more than a picture
    /// that does not.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        bar: Rect,
        items: &[ActivityItem],
        theme: &Palette,
    ) {
        // The bar of the activities.
        scene.push_quad(bar, theme.window.activity_bar_background, viewport);
        // The border on the right of the bar.
        scene.push_quad(
            Rect::new(bar.max_x() - 1.0, bar.origin.y, 1.0, bar.size.height),
            theme.window.activity_bar_border,
            viewport,
        );

        for item in items {
            if item.selected {
                // The activity that is on screen has a bar on its left: the
                // person has to see which one it is without reading.
                scene.push_quad(
                    Rect::new(bar.origin.x, item.rect.origin.y, 2.0, item.rect.size.height),
                    theme.window.activity_bar_active_border,
                    viewport,
                );
            }
            // The icon of the activity that is on screen is brighter than the
            // icons of the ones that are not.
            let color = if item.selected {
                theme.window.activity_bar_active_foreground
            } else {
                theme.window.activity_bar_foreground
            };
            let icon = activity_icon_rect(item.rect);
            draw_icon(scene, viewport, &item.section, icon, color);
            if let Some(count) = item.badge {
                draw_badge(scene, viewport, item.rect, count, theme);
            }
        }
    }

    /// The settings button at the bottom of the activity bar.
    pub fn settings_rect(bar: Rect) -> Rect {
        Rect::new(
            bar.origin.x,
            bar.max_y() - ITEM_HEIGHT,
            bar.size.width,
            ITEM_HEIGHT,
        )
    }

    pub fn hit_settings(bar: Rect, point: Point) -> bool {
        crate::button_ui::hit(settings_rect(bar), point)
    }

    pub fn draw_settings(scene: &mut FrameScene, viewport: Rect, bar: Rect, theme: &Palette) {
        let item = settings_rect(bar);
        let button = crate::button_ui::layout(
            item,
            [0.0; 2],
            Some([ICON_SIZE, ICON_SIZE]),
            [0.0; 2],
            0.0,
            mobius_ui::button::ButtonAlignment::Center,
        );
        let mut icon = crate::button_ui::rect(
            button
                .icon_bounds()
                .expect("the settings button has an icon"),
        );
        icon.origin.x += ICON_OPTICAL_OFFSET_X;
        // The settings button is drawn like an icon that is not picked.
        icons::draw(
            scene,
            viewport,
            icon,
            icons::Icon::Settings,
            theme.window.activity_bar_foreground,
        );
    }

    fn activity_icon_rect(item: Rect) -> Rect {
        Rect::new(
            item.origin.x + (item.size.width - ICON_SIZE) / 2.0 + ICON_OPTICAL_OFFSET_X,
            item.origin.y + (item.size.height - ICON_SIZE) / 2.0,
            ICON_SIZE,
            ICON_SIZE,
        )
    }

    /// Draws the icon of one activity.
    fn draw_icon(
        scene: &mut FrameScene,
        viewport: Rect,
        section: &Section,
        icon: Rect,
        color: Color,
    ) {
        match section {
            Section::Builtin(_) => icons::draw(scene, viewport, icon, icon_of(section), color),
            // The extension brought a **picture**: it is drawn in the place of
            // the glyph, and the colour of the bar is already in it.
            Section::View {
                picture: Some(picture),
                ..
            } => {
                scene.push_image(icon, viewport, *picture);
            }
            // The icon of an extension is the one it brings: the name of a glyph
            // of the icon font. A name that the font does not have is drawn as
            // the icon of the extensions — the view is still there, and it says
            // that it belongs to an extension.
            Section::View {
                icon: Some(name), ..
            } => {
                if !icons::draw_by_name(scene, viewport, icon, name, color) {
                    icons::draw(scene, viewport, icon, icons::Icon::Extensions, color);
                }
            }
            Section::View { icon: None, .. } => {
                icons::draw(scene, viewport, icon, icons::Icon::Extensions, color);
            }
        }
    }

    /// The glyph of an activity in the icon font.
    ///
    /// The names are the ones Codicons gives them: the file tree is `files`, the
    /// debugger is `debug-alt` (the bug with a play mark on it).
    fn icon_of(section: &Section) -> icons::Icon {
        match section {
            Section::Builtin(Activity::Files) => icons::Icon::Files,
            Section::Builtin(Activity::Search) => icons::Icon::SearchLarge,
            Section::Builtin(Activity::SourceControl) => icons::Icon::SourceControl,
            Section::Builtin(Activity::Debug) => icons::Icon::Debug,
            Section::Builtin(Activity::Extensions) => icons::Icon::Extensions,
            Section::Builtin(Activity::Problems) => icons::Icon::Problems,
            Section::Builtin(Activity::Agent) => icons::Icon::Chat,
            Section::View { .. } => icons::Icon::Extensions,
        }
    }

    /// Draws the number that tells how much there is.
    fn draw_badge(
        scene: &mut FrameScene,
        viewport: Rect,
        item: Rect,
        count: usize,
        theme: &Palette,
    ) {
        let text = count.to_string();
        let label_width = (text.len() as f32 * 7.0).min(item.size.width - 12.0);
        let width = label_width + 8.0;
        let layout = mobius_ui::badge::BadgeLayout::new(
            [
                item.max_x() - width - 2.0,
                item.max_y() - BADGE_HEIGHT - 4.0,
            ],
            [label_width, 12.0],
            [4.0, 2.0],
            BADGE_HEIGHT,
            None,
            0.0,
        );
        let [x, y, width, height] = layout.bounds();
        let badge = Rect::new(x, y, width, height);
        let [label_x, label_y, label_width, label_height] = layout.label_bounds();
        let semantic = theme.semantic_tokens();
        let color = |value: mobius_ui::theme::Rgba| Color {
            r: value.red,
            g: value.green,
            b: value.blue,
            a: value.alpha,
        };
        // The color of the badge.
        scene.push_quad(badge, color(semantic.accent), viewport);
        scene.push_text(
            text,
            Rect::new(label_x, label_y, label_width, label_height),
            mobius_render::TextStyle {
                clip: viewport,
                // The color of the text of the badge.
                color: color(semantic.on_accent),
                font_size: 10.0,
                line_height: 12.0,
                family: mobius_render::TextFamily::SansSerif,
            },
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// The bar of a window that is 800 pixels wide.
        fn bar() -> Rect {
            Rect::new(0.0, 0.0, 48.0, 800.0)
        }

        /// A view an extension added.
        fn a_view(id: &str, name: &str) -> Section {
            Section::View {
                id: id.to_owned(),
                name: name.to_owned(),
                icon: None,
                picture: None,
            }
        }

        /// The bar with nothing but the editor's own sections.
        fn the_bar() -> ActivityBar {
            ActivityBar::layout(bar(), None, &Badges::default(), &[])
        }

        #[test]
        fn the_bar_has_seven_activities_in_the_order_they_are_drawn() {
            let items = the_bar();
            let sections: Vec<Section> = items
                .items
                .iter()
                .map(|item| item.section.clone())
                .collect();
            assert_eq!(
                sections,
                vec![
                    Section::Builtin(Activity::Files),
                    Section::Builtin(Activity::Search),
                    Section::Builtin(Activity::SourceControl),
                    Section::Builtin(Activity::Debug),
                    Section::Builtin(Activity::Extensions),
                    Section::Builtin(Activity::Problems),
                    Section::Builtin(Activity::Agent),
                ]
            );
        }

        #[test]
        fn the_activities_are_stacked_one_under_the_other() {
            let items = the_bar();
            assert_eq!(items.items[0].rect.origin.y, 0.0);
            assert_eq!(items.items[1].rect.origin.y, ITEM_HEIGHT);
            assert_eq!(items.items[4].rect.origin.y, 4.0 * ITEM_HEIGHT);
            for item in &items.items {
                assert_eq!(item.rect.origin.x, 0.0);
                assert_eq!(item.rect.size.width, 48.0);
            }
        }

        #[test]
        fn the_activity_that_was_clicked_is_the_one_under_the_point() {
            let items = the_bar();
            assert_eq!(
                items.hit(Point { x: 24.0, y: 10.0 }),
                Some(Section::Builtin(Activity::Files))
            );
            assert_eq!(
                items.hit(Point { x: 24.0, y: 60.0 }),
                Some(Section::Builtin(Activity::Search))
            );
            assert_eq!(items.hit(Point { x: 24.0, y: 500.0 }), None);
            assert_eq!(items.hit(Point { x: 100.0, y: 10.0 }), None);
        }

        #[test]
        fn the_settings_button_is_at_the_bottom_of_the_bar() {
            let rect = settings_rect(bar());
            assert_eq!(rect.max_y(), bar().max_y());
            assert_eq!(rect.size.height, ITEM_HEIGHT);
        }

        #[test]
        fn the_activity_that_is_on_screen_is_marked() {
            let items = ActivityBar::layout(
                bar(),
                Some(&Section::Builtin(Activity::Debug)),
                &Badges::default(),
                &[],
            );
            assert!(items.items[3].selected);
            assert!(!items.items[0].selected);
        }

        #[test]
        fn activity_glyphs_are_optically_centred_in_the_bar() {
            let glyph = activity_icon_rect(the_bar().items[0].rect);
            assert_eq!(glyph.origin.x, 13.0);
            assert_eq!(glyph.origin.y, 12.0);
            assert_eq!(glyph.size.width, ICON_SIZE);
        }

        #[test]
        fn a_hidden_side_bar_has_no_activity_on_screen() {
            let items = the_bar();
            assert!(items.items.iter().all(|item| !item.selected));
        }

        #[test]
        fn the_badge_tells_how_much_there_is() {
            let badges = Badges {
                search: 3,
                source_control: 12,
                debug: 0,
                problems: 0,
            };
            let items = ActivityBar::layout(bar(), None, &badges, &[]);
            assert_eq!(items.items[1].badge, Some(3));
            assert_eq!(items.items[2].badge, Some(12));
            // A section with nothing in it has no badge: a zero says nothing.
            assert_eq!(items.items[3].badge, None);
            assert_eq!(items.items[0].badge, None);
        }

        #[test]
        fn the_keyboard_can_walk_through_the_activities() {
            let mut side = SideBar::default();
            let sections = Activity::sections();
            // The walk is the caller's: `next` says which one comes next, and
            // the caller shows it.
            assert_eq!(side.next(&sections), Section::Builtin(Activity::Search));
            side.show(Section::Builtin(Activity::Search));
            assert_eq!(
                side.next(&sections),
                Section::Builtin(Activity::SourceControl)
            );
            side.show(Section::Builtin(Activity::Extensions));
            assert_eq!(side.next(&sections), Section::Builtin(Activity::Problems));
            assert_eq!(side.previous(&sections), Section::Builtin(Activity::Debug));
            side.show(Section::Builtin(Activity::Debug));
            assert_eq!(
                side.previous(&sections),
                Section::Builtin(Activity::SourceControl)
            );
        }

        #[test]
        fn the_side_bar_starts_with_the_files_of_the_project() {
            let side = SideBar::default();
            assert!(side.is_open());
            assert_eq!(side.selected(), Some(&Section::Builtin(Activity::Files)));
        }

        #[test]
        fn picking_an_activity_shows_its_section() {
            let mut side = SideBar::default();
            side.pick(Section::Builtin(Activity::Debug));
            assert!(side.is_open());
            assert_eq!(side.selected(), Some(&Section::Builtin(Activity::Debug)));
        }

        #[test]
        fn picking_the_same_activity_again_hides_the_side_bar() {
            let mut side = SideBar::default();
            side.pick(Section::Builtin(Activity::Files));
            assert!(!side.is_open());
            assert_eq!(side.selected(), None);
        }

        #[test]
        fn the_section_is_a_state_and_stays_what_it_was() {
            let mut side = SideBar::default();
            side.pick(Section::Builtin(Activity::Search));
            side.pick(Section::Builtin(Activity::Debug));
            // The side bar was hidden and shown again: the section it shows is
            // the one that was picked last.
            assert_eq!(side.selected(), Some(&Section::Builtin(Activity::Debug)));
            side.pick(Section::Builtin(Activity::Debug));
            assert_eq!(side.section, Section::Builtin(Activity::Debug));
        }

        #[test]
        fn the_side_bar_can_be_hidden_and_shown_again() {
            let mut side = SideBar::default();
            side.hide();
            assert!(!side.is_open());
            side.show(Section::Builtin(Activity::Extensions));
            assert!(side.is_open());
            assert_eq!(
                side.selected(),
                Some(&Section::Builtin(Activity::Extensions))
            );
        }

        #[test]
        fn the_view_of_an_extension_is_on_the_bar_after_the_own_ones() {
            let view = a_view("one.panel", "我的面板");
            let items =
                ActivityBar::layout(bar(), None, &Badges::default(), std::slice::from_ref(&view));
            assert_eq!(items.items.len(), 8);
            assert_eq!(items.items[7].section, view);
            // It is drawn below the seven of the editor.
            assert_eq!(items.items[7].rect.origin.y, 7.0 * ITEM_HEIGHT);
        }

        #[test]
        fn the_view_of_an_extension_can_be_clicked() {
            let view = a_view("one.panel", "我的面板");
            let items =
                ActivityBar::layout(bar(), None, &Badges::default(), std::slice::from_ref(&view));
            assert_eq!(
                items.hit(Point {
                    x: 24.0,
                    y: 7.0 * ITEM_HEIGHT + 10.0
                }),
                Some(view)
            );
        }

        #[test]
        fn two_views_with_one_id_are_one_section() {
            let one = a_view("one.panel", "第一个名字");
            let another = a_view("one.panel", "第二个名字");
            assert_eq!(one, another);
            // The name is what the person reads; the id is what the view **is**.
            assert_eq!(one.label(), "第一个名字");
            assert_eq!(another.label(), "第二个名字");
        }

        #[test]
        fn the_keyboard_walks_into_the_view_of_an_extension() {
            let view = a_view("one.panel", "我的面板");
            let mut sections = Activity::sections();
            sections.push(view.clone());
            let mut side = SideBar::default();
            side.show(Section::Builtin(Activity::Extensions));
            assert_eq!(side.next(&sections), Section::Builtin(Activity::Problems));
            side.show(Section::Builtin(Activity::Problems));
            assert_eq!(side.next(&sections), Section::Builtin(Activity::Agent));
            side.show(Section::Builtin(Activity::Agent));
            assert_eq!(side.next(&sections), view);
            side.show(view);
            assert_eq!(side.next(&sections), Section::Builtin(Activity::Files));
        }

        #[test]
        fn a_section_that_is_gone_falls_back_to_the_first_one() {
            let mut side = SideBar::default();
            side.show(a_view("gone.panel", "走了的视图"));
            let sections = Activity::sections();
            assert_eq!(side.next(&sections), Section::Builtin(Activity::Files));
        }

        /// A view an extension added, with the icon it brings.
        fn a_view_with_icon(id: &str, name: &str, icon: &str) -> Section {
            Section::View {
                id: id.to_owned(),
                name: name.to_owned(),
                icon: Some(icon.to_owned()),
                picture: None,
            }
        }

        /// Draws the bar and returns the glyphs that were drawn.
        fn the_glyphs(views: &[Section]) -> Vec<String> {
            let items = ActivityBar::layout(bar(), None, &Badges::default(), views);
            let mut scene = FrameScene::default();
            let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
            let theme = Palette {
                text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
                window,
            };
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 48.0, 800.0),
                Rect::new(0.0, 0.0, 48.0, 800.0),
                &items.items,
                &theme,
            );
            scene
                .glyph_runs
                .iter()
                .map(|run| run.text.clone())
                .collect()
        }

        #[test]
        fn a_view_is_drawn_with_the_icon_of_its_extension() {
            let view = a_view_with_icon("one.panel", "我的面板", "beaker");
            let glyphs = the_glyphs(std::slice::from_ref(&view));
            let beaker = icons::codepoint_of_name("beaker").expect("the font has it");
            assert!(
                glyphs.contains(&beaker.to_string()),
                "the icon of the extension is drawn: {glyphs:?}"
            );
        }

        #[test]
        fn a_view_without_an_icon_is_drawn_with_the_icon_of_the_extensions() {
            let view = a_view("one.panel", "我的面板");
            let glyphs = the_glyphs(std::slice::from_ref(&view));
            let extensions = icons::Icon::Extensions.codepoint().to_string();
            assert!(
                glyphs.contains(&extensions),
                "the icon of the extensions is drawn: {glyphs:?}"
            );
        }

        #[test]
        fn a_view_with_an_icon_the_font_does_not_have_is_drawn_with_the_icon_of_the_extensions() {
            let view = a_view_with_icon("one.panel", "我的面板", "not-an-icon-at-all");
            let glyphs = the_glyphs(std::slice::from_ref(&view));
            let extensions = icons::Icon::Extensions.codepoint().to_string();
            assert!(
                glyphs.contains(&extensions),
                "the icon of the extensions is drawn: {glyphs:?}"
            );
        }
    }
}

pub(crate) mod sidebar {
    //! The side bar: the section that the activity bar picked.
    //!
    //! Every activity has its own section, and the section shows what belongs to
    //! it: the file tree, the hits of the last search, the files that git knows
    //! have changed, the breakpoints of the file that is open.
    //!
    //! The component knows nothing about the editor: the rows are given to it,
    //! and it says where they are and draws them. What a row does when it is
    //! clicked is said in the row itself, so that the drawing and the clicking
    //! cannot disagree.

    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::{TextMeasurer, button::ButtonAlignment};
    use mobius_workspace::{NodeKind, TreeNode};

    use crate::theme::Palette;
    use crate::{file_icons, icons};

    /// The height of the title of a section.
    pub const TITLE_HEIGHT: f32 = 28.0;
    /// The height of one row.
    pub const ROW_HEIGHT: f32 = 22.0;
    /// The room the box that filters the files takes.
    ///
    /// The box stands at the top of the file tree, under the title of the
    /// section, and the rows of the tree are under the box.
    pub const FILTER_HEIGHT: f32 = 28.0;
    /// How much a level of the tree is indented.
    pub const INDENT: f32 = 14.0;
    /// The space on the left of the rows.
    const PADDING: f32 = 8.0;
    /// The inset of a hierarchy guide from the start of its indentation level.
    const GUIDE_INSET: f32 = 5.0;
    /// The room the mark of a row takes before the name of the file.
    ///
    const MARK_WIDTH: f32 = file_icons::SIZE + file_icons::GAP;
    /// The file and folder icons share a column after the disclosure arrow.
    const DISCLOSURE_WIDTH: f32 = 12.0;

    /// What happens when a row is clicked.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub enum Action {
        /// Nothing happens: the row is there to be read.
        None,
        /// The file is opened.
        OpenFile(PathBuf),
        OpenFolder(PathBuf),
        OpenRemoteEntry(String),
        ToggleSearchGroup(PathBuf),
        /// The file is opened at a line.
        OpenFileAt {
            path: PathBuf,
            line: usize,
        },
        /// A frame of the active debug session is selected.
        SelectDebugFrame(usize),
        /// The breakpoint of a line is put in, or taken out.
        ToggleBreakpoint(u32),
        /// An exception is caught, or not caught any more.
        ///
        /// The name is the one the adapter gave: the editor does not make them
        /// up.
        ToggleExceptionBreak(String),
        /// A function the program is to stop in is asked for.
        AddFunctionBreakpoint,
        /// A function the program was to stop in is taken away.
        ForgetFunctionBreakpoint(String),
        /// An expression to watch is asked for.
        AddWatchExpression,
        /// An expression that was watched is not watched any more.
        ForgetWatchExpression(String),
        /// One changed path is put in the Git staging area.
        StageGitPath(String),
        /// One changed path is taken out of the Git staging area.
        UnstageGitPath(String),
        /// A directory of the tree is opened, or closed.
        ToggleDirectory(PathBuf),
        /// The name of an entry is being typed in this row.
        ///
        /// The path is the one the entry has, or the one it is about to have: the
        /// mark in front of the name is the mark of that kind of file, and it
        /// follows the name while the name is typed.
        Editing(PathBuf),
        /// An extension is switched on, or off.
        ///
        /// The id is the one the extension is known by: `publisher.name`.
        ToggleExtension(String),
        /// A command is run: the row of a view of an extension.
        ///
        /// The id is the id of the command: `publisher.name.something`.
        RunCommand(String),
        /// The row has no command: clicking it says so.
        NoCommand,
    }

    /// One row of the side bar.
    #[derive(Clone, Debug, PartialEq)]
    pub struct Row {
        /// What the row says.
        pub title: String,
        /// What is written on the right of it.
        pub detail: String,
        /// How deep the row is below the top of the section.
        pub depth: usize,
        /// Whether the row is a directory that can be opened.
        pub directory: bool,
        /// Whether the directory is open.
        pub expanded: bool,
        /// What happens when the row is clicked.
        pub action: Action,
        /// Whether the row is one of the rows that are picked.
        pub selected: bool,
        /// Where the row is drawn.
        pub rect: Rect,
    }

    impl Row {
        /// A row that says one thing.
        pub fn text(title: impl Into<String>, detail: impl Into<String>) -> Row {
            Row {
                title: title.into(),
                detail: detail.into(),
                depth: 0,
                directory: false,
                expanded: false,
                action: Action::None,
                selected: false,
                rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            }
        }
    }

    /// What a button of the title bar says and does.
    ///
    /// The component does not know where the button comes from: it knows what the
    /// button says and what it does.
    #[derive(Clone, Debug, PartialEq, Eq)]
    pub struct TitleAction {
        /// The text of the button.
        pub title: String,
        /// The command the button runs.
        pub command: String,
    }

    /// One button of the title bar, and where it is drawn.
    #[derive(Clone, Debug, PartialEq)]
    pub struct TitleButton {
        /// The text of the button.
        pub title: String,
        /// The command the button runs.
        pub command: String,
        /// Where the button is drawn.
        pub rect: Rect,
    }

    pub const MORE_COMMAND: &str = "workbench.sidebarMore";
    const ICON_BUTTON_WIDTH: f32 = 24.0;

    fn title_icon(command: &str) -> Option<icons::Icon> {
        match command {
            "explorer.newFile" => Some(icons::Icon::NewFile),
            "explorer.newFolder" => Some(icons::Icon::NewFolder),
            "explorer.refresh" => Some(icons::Icon::Refresh),
            "explorer.collapseAll" => Some(icons::Icon::CollapseAll),
            "search.replaceInFiles" => Some(icons::Icon::Replace),
            "search.refresh" => Some(icons::Icon::Refresh),
            "search.clearResults" => Some(icons::Icon::Close),
            "search.collapseAll" => Some(icons::Icon::CollapseAll),
            MORE_COMMAND => Some(icons::Icon::Ellipsis),
            _ => None,
        }
    }

    /// Works out where the buttons of the title bar are.
    ///
    /// The buttons come **from the right**: the first one in the list is the one
    /// nearest to the edge of the window, the way VS Code puts the button of a
    /// view next to the edge.
    ///
    /// A button that does not fit is **left out**: a button that is drawn half is
    /// a button that cannot be pressed.
    pub fn title_buttons(
        panel: Rect,
        title: &str,
        actions: &[TitleAction],
        measurer: &mut dyn TextMeasurer,
    ) -> Vec<TitleButton> {
        let mut buttons = Vec::new();
        let mut right = panel.max_x() - PADDING;
        let title_width = measurer
            .measure(title, 12.0)
            .width
            .min(panel.size.width * 0.5);
        let left = panel.origin.x + 2.0 * PADDING + title_width;
        for action in actions {
            if matches!(
                action.command.as_str(),
                "explorer.rename" | "explorer.delete"
            ) {
                break;
            }
            let width = if title_icon(&action.command).is_some() {
                ICON_BUTTON_WIDTH
            } else {
                let label = measurer.measure(&action.title, 12.0);
                mobius_ui::button::ButtonLayout::ideal_size(
                    [label.width, 16.0],
                    None,
                    [7.0, 3.0],
                    0.0,
                )[0]
            };
            if right - width < left {
                break;
            }
            right -= width;
            buttons.push(TitleButton {
                title: action.title.clone(),
                command: action.command.clone(),
                rect: Rect::new(right, panel.origin.y + 3.0, width, TITLE_HEIGHT - 6.0),
            });
        }
        if buttons.len() < actions.len() {
            let width = ICON_BUTTON_WIDTH;
            let left =
                left.min((panel.max_x() - PADDING - width).max(panel.origin.x + 2.0 * PADDING));
            while right - width < left {
                let Some(button) = buttons.pop() else {
                    break;
                };
                right = button.rect.max_x();
            }
            if right - width >= left {
                buttons.push(TitleButton {
                    title: "更多".to_owned(),
                    command: MORE_COMMAND.to_owned(),
                    rect: Rect::new(
                        right - width,
                        panel.origin.y + 3.0,
                        width,
                        TITLE_HEIGHT - 6.0,
                    ),
                });
            }
        }
        // The list keeps the order the extension wrote them in: the first one is
        // the one nearest to the edge of the window.
        buttons
    }

    /// The button under the point, if one is.
    pub fn hit_button(buttons: &[TitleButton], point: Point) -> Option<&TitleButton> {
        buttons
            .iter()
            .find(|button| crate::button_ui::hit(button.rect, point))
    }

    /// The rows of the file tree, in the order they are drawn.
    ///
    /// The rows that do not fit in the panel are left out: a row that is drawn
    /// under the edge of the panel cannot be clicked.
    ///
    /// The `badges` are the letters that git writes next to the files that
    /// changed: `M` for a file that changed, `A` for a new one, and so on. A
    /// file that git does not know has no letter.
    pub fn tree_rows(
        nodes: &[TreeNode],
        panel: Rect,
        badges: &BTreeMap<PathBuf, String>,
    ) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut y = panel.origin.y;
        for node in nodes {
            if y + ROW_HEIGHT > panel.origin.y + panel.size.height {
                break;
            }
            rows.push(Row {
                title: node.name.clone(),
                detail: badges.get(&node.path).cloned().unwrap_or_default(),
                depth: node.depth,
                directory: node.kind == NodeKind::Directory,
                expanded: node.expanded,
                action: if node.kind == NodeKind::Directory {
                    Action::ToggleDirectory(node.path.clone())
                } else {
                    Action::OpenFile(node.path.clone())
                },
                selected: false,
                rect: Rect::new(panel.origin.x, y, panel.size.width, ROW_HEIGHT),
            });
            y += ROW_HEIGHT;
        }
        rows
    }

    /// The rows of a list of things, one under the other.
    pub fn list_rows(panel: Rect, things: Vec<Row>) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut y = panel.origin.y;
        for mut thing in things {
            if y + ROW_HEIGHT > panel.origin.y + panel.size.height {
                break;
            }
            thing.rect = Rect::new(panel.origin.x, y, panel.size.width, ROW_HEIGHT);
            rows.push(thing);
            y += ROW_HEIGHT;
        }
        rows
    }

    /// Lays out an inset empty state using the same bounds for drawing and clicks.
    pub fn empty_state_rows(
        panel: Rect,
        rows: impl IntoIterator<Item = (Row, f32, f32)>,
    ) -> Vec<Row> {
        let inset = 14.0;
        let width = (panel.size.width - 2.0 * inset).max(0.0);
        let mut y = panel.origin.y + 10.0;
        rows.into_iter()
            .map_while(|(mut row, height, gap)| {
                if width <= 0.0 || y + height > panel.max_y() {
                    return None;
                }
                row.rect = Rect::new(panel.origin.x + inset, y, width, height);
                y += height + gap;
                Some(row)
            })
            .collect()
    }

    /// The row that was clicked, if one was.
    ///
    /// The rows stand next to each other, so the edge between two of them
    /// belongs to **one** of them: the one below. A click on the first pixel of
    /// a row is a click on that row, not on the one above it.
    ///
    /// This is why the row is looked for with a half-open range downwards. The
    /// rectangle of the row itself is closed, because that rectangle is also
    /// what is drawn, and a row that is drawn has to be clickable on its last
    /// pixel as well.
    pub fn hit(rows: &[Row], point: Point) -> Option<&Row> {
        rows.iter().find(|row| {
            let rect = row.rect;
            point.x >= rect.origin.x
                && point.x <= rect.max_x()
                && point.y >= rect.origin.y
                && point.y < rect.max_y()
        })
    }

    /// The kind of thing a row stands for, when the row is a file.
    ///
    /// The row says what happens when it is clicked, and a row that opens a file
    /// is a file: the mark in front of the name is the mark of that file. A row
    /// that opens nothing has no mark.
    fn file_path(action: &Action) -> Option<&Path> {
        match action {
            Action::OpenFile(path) | Action::OpenFileAt { path, .. } => Some(path),
            // The mark of the row that is being named follows the name: it is the
            // mark of the file the name would make.
            Action::Editing(path) => Some(path),
            Action::None
            | Action::OpenFolder(_)
            | Action::ToggleSearchGroup(_)
            | Action::SelectDebugFrame(_)
            | Action::ToggleBreakpoint(_)
            | Action::ToggleExceptionBreak(_)
            | Action::AddFunctionBreakpoint
            | Action::ForgetFunctionBreakpoint(_)
            | Action::AddWatchExpression
            | Action::ForgetWatchExpression(_)
            | Action::StageGitPath(_)
            | Action::UnstageGitPath(_)
            | Action::ToggleDirectory(_)
            | Action::ToggleExtension(_)
            | Action::RunCommand(_)
            | Action::OpenRemoteEntry(_)
            | Action::NoCommand => None,
        }
    }

    /// The place the row stands for, whether it is a file or a directory.
    ///
    /// It is the place the row is about, and it is what the drag of a file is
    /// compared with: the row that is under the pointer says where the file would
    /// land.
    fn the_path_of_the_row(action: &Action) -> Option<&Path> {
        match action {
            Action::OpenFile(path)
            | Action::OpenFileAt { path, .. }
            | Action::ToggleDirectory(path)
            | Action::Editing(path) => Some(path),
            _ => None,
        }
    }

    /// Draws the section: its title, the buttons of its title, and its rows.
    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        title: &str,
        buttons: &[TitleButton],
        rows: &[Row],
        // Where the caret stands in the name that is being typed in one of the
        // rows, counted in bytes. It is given for the row whose action is
        // `Editing`, and for no other: a name that is not being typed has no
        // caret of its own.
        name_caret: Option<usize>,
        // Whether the section has the keyboard: a row that is picked is drawn in
        // the color of the selection that is in force while it does.
        focus: bool,
        // The row a file that is being dragged would land in. It is drawn in the
        // color of a place where a file may be put, the way VS Code draws it.
        drop_target: Option<&Path>,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // The color of the panel.
        scene.push_quad(panel, theme.window.side_bar_background, viewport);
        // The color of the border on the right of the panel.
        scene.push_quad(
            Rect::new(panel.max_x() - 1.0, panel.origin.y, 1.0, panel.size.height),
            theme.window.side_bar_border,
            viewport,
        );
        // The ground of the title bar: it is a shade of the panel of its own.
        scene.push_quad(
            Rect::new(
                panel.origin.x,
                panel.origin.y,
                panel.size.width,
                TITLE_HEIGHT,
            ),
            theme.window.side_bar_background,
            viewport,
        );
        // A quiet divider gives the title and the tree their own visual levels
        // without turning the title into a heavy toolbar.
        scene.push_quad(
            Rect::new(
                panel.origin.x,
                panel.origin.y + TITLE_HEIGHT - 1.0,
                panel.size.width,
                1.0,
            ),
            theme.window.side_bar_border,
            viewport,
        );
        let title_x = panel.origin.x + PADDING;
        let title_right = buttons
            .last()
            .map_or(panel.max_x(), |button| button.rect.origin.x)
            - PADDING;
        let title_bounds = Rect::new(
            title_x,
            panel.origin.y + 6.0,
            (title_right - title_x).max(0.0),
            18.0,
        );
        if title_bounds.size.width > 0.0 {
            scene.push_text(
                title,
                title_bounds,
                TextStyle {
                    clip: title_bounds,
                    // The color of the title of the section.
                    color: theme.window.side_bar_title_foreground,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }

        // The buttons of the title bar are on the right of the title: they are
        // what the person can do with the section that is on screen.
        for button in buttons {
            if let Some(icon) = title_icon(&button.command) {
                let layout = crate::button_ui::layout(
                    button.rect,
                    [0.0; 2],
                    Some([16.0, 16.0]),
                    [0.0; 2],
                    0.0,
                    ButtonAlignment::Center,
                );
                icons::draw(
                    scene,
                    panel,
                    crate::button_ui::rect(
                        layout.icon_bounds().expect("the title button has an icon"),
                    ),
                    icon,
                    theme.window.side_bar_title_foreground,
                );
                continue;
            }
            // The ground of a button: it is a shade of the panel of its own.
            let measured = measurer.measure(&button.title, 12.0);
            let layout = crate::button_ui::layout(
                button.rect,
                [measured.width, 16.0],
                None,
                [7.0, 2.0],
                0.0,
                ButtonAlignment::Center,
            );
            scene.push_quad(button.rect, theme.window.side_bar_border, viewport);
            scene.push_text(
                button.title.clone(),
                crate::button_ui::rect(layout.label_bounds()),
                TextStyle {
                    clip: viewport,
                    // The color of the title of the section.
                    color: theme.window.side_bar_title_foreground,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }

        draw_rows(
            scene,
            viewport,
            panel,
            rows,
            name_caret,
            focus,
            drop_target,
            measurer,
            theme,
        );
    }

    /// Draws the rows of the side bar.
    ///
    /// Every row is drawn in the same order: the ground of the row, the
    /// guides of the tree, the field of the name that is being typed, the
    /// mark of the entry, the name itself, the caret in it, and the text
    /// that stands on the right of the row.
    ///
    /// The rows that run a command are drawn as buttons: they are the
    /// actions the section offers, and not entries of the tree.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rows(
        scene: &mut FrameScene,
        viewport: Rect,
        panel: Rect,
        rows: &[Row],
        // Where the caret stands in the name of the row that is being named.
        name_caret: Option<usize>,
        // Whether the section has the keyboard.
        focus: bool,
        // The row a file that is being dragged would land in.
        drop_target: Option<&Path>,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        for row in rows {
            if matches!(&row.action, Action::RunCommand(id) if matches!(id.as_str(), "workspace.openFolder" | "git.clone" | "git.openRemote" | "git.closeRemote") || (id == "debug.start" && row.rect.size.height > ROW_HEIGHT))
            {
                draw_command_row(scene, panel, row, measurer, theme);
                continue;
            }
            if row.action == Action::None && row.rect.size.height > ROW_HEIGHT {
                scene.push_text(
                    &row.title,
                    row.rect,
                    TextStyle {
                        clip: row.rect,
                        color: if row.rect.size.height >= 38.0 {
                            theme.window.side_bar_detail_foreground
                        } else {
                            theme.window.text_strong
                        },
                        font_size: 13.0,
                        line_height: 18.0,
                        family: TextFamily::SansSerif,
                    },
                );
                continue;
            }
            draw_selection_ground(scene, panel, row, focus, theme);
            draw_drop_ground(scene, panel, row, drop_target, theme);
            let indent = mobius_ui::tree::indent_x(row.rect.origin.x + PADDING, row.depth, INDENT);
            draw_hierarchy_guides(scene, panel, row, theme);
            let path = file_path(&row.action);
            let editing = matches!(&row.action, Action::Editing(_));
            let tree_entry = matches!(
                &row.action,
                Action::ToggleDirectory(_)
                    | Action::OpenFile(_)
                    | Action::Editing(_)
                    | Action::OpenRemoteEntry(_)
            );
            let icon_x = indent + if tree_entry { DISCLOSURE_WIDTH } else { 0.0 };
            let name_x = if row.directory || path.is_some() {
                icon_x + MARK_WIDTH
            } else {
                indent
            };
            // The name that is being typed is typed into a field of its own, in
            // the row where the entry will stand: the way VS Code asks for the
            // name of a new file or folder. The field has the ground of an input,
            // and the caret stands where the next character will go.
            let field = Rect::new(
                name_x - 4.0,
                row.rect.origin.y + 1.0,
                (panel.max_x() - name_x - PADDING + 4.0).max(1.0),
                ROW_HEIGHT - 2.0,
            );
            draw_editing_field(scene, panel, editing, field, theme);
            if row.directory {
                draw_directory_icon(
                    scene, panel, row, indent, icon_x, editing, tree_entry, theme,
                );
            } else if let Some(path) = path {
                draw_file_icon(scene, panel, row, icon_x, path, theme);
            }
            draw_row_title(
                scene, panel, row, name_x, field, editing, focus, measurer, theme,
            );
            draw_editing_caret(
                scene, row, editing, name_x, field, name_caret, measurer, theme,
            );
            draw_row_detail(scene, viewport, panel, row, measurer, theme);
        }
    }

    /// Draws a row that runs a command as a button.
    ///
    /// The row that opens a folder and the row that clones a repository are not
    /// entries of the tree: they are the actions the section offers, and a
    /// button says so.
    fn draw_command_row(
        scene: &mut FrameScene,
        panel: Rect,
        row: &Row,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        scene.push_rounded_quad(row.rect, theme.window.button_background, panel, 5.0);
        let measured = measurer.measure(&row.title, 12.0);
        let button = crate::button_ui::layout(
            row.rect,
            [measured.width.ceil().min(row.rect.size.width), 16.0],
            None,
            [0.0, 0.0],
            0.0,
            ButtonAlignment::Center,
        );
        scene.push_text(
            &row.title,
            crate::button_ui::rect(button.label_bounds()),
            TextStyle {
                clip: row.rect,
                color: theme.window.button_foreground,
                font_size: 12.0,
                line_height: 16.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    /// Draws the ground of a row that is picked.
    ///
    /// The ground tells the person that the row is the one that is in force.
    fn draw_selection_ground(
        scene: &mut FrameScene,
        panel: Rect,
        row: &Row,
        focus: bool,
        theme: &Palette,
    ) {
        // A row that is picked has the ground of the selection: the color of
        // the one that is in force while the section has the keyboard, and a
        // quieter one while it does not, the way VS Code draws a list it is
        // not writing in.
        if row.selected {
            scene.push_quad(
                row.rect,
                if focus {
                    theme.window.list_active_selection_background
                } else {
                    theme.window.list_inactive_selection_background
                },
                panel,
            );
        }
    }

    /// Draws the ground of the row a file that is being dragged would land in.
    ///
    /// The ground says that a file may be put there.
    fn draw_drop_ground(
        scene: &mut FrameScene,
        panel: Rect,
        row: &Row,
        drop_target: Option<&Path>,
        theme: &Palette,
    ) {
        // The row a file that is being dragged would land in has the ground of
        // a place where a file may be put.
        if let Some(target) = drop_target
            && the_path_of_the_row(&row.action) == Some(target)
        {
            scene.push_quad(row.rect, theme.window.list_drop_background, panel);
        }
    }

    /// Draws the lines that show how deep a row stands in the tree.
    ///
    /// The lines are thin: they are there to make a deep tree readable, and not
    /// to spend the room of the names on them.
    fn draw_hierarchy_guides(scene: &mut FrameScene, panel: Rect, row: &Row, theme: &Palette) {
        // Thin hierarchy guides make a deep tree readable without spending
        // more horizontal room on exaggerated indentation.
        for level in 0..row.depth {
            let x = panel.origin.x + PADDING + level as f32 * INDENT + GUIDE_INSET;
            scene.push_quad(
                Rect::new(x, row.rect.origin.y, 1.0, row.rect.size.height),
                theme.window.side_bar_border,
                panel,
            );
        }
    }

    /// Draws the field the name that is being typed is written in.
    ///
    /// The field has the ground of an input, and the caret stands where the next
    /// character will go.
    fn draw_editing_field(
        scene: &mut FrameScene,
        panel: Rect,
        editing: bool,
        field: Rect,
        theme: &Palette,
    ) {
        if editing {
            scene.push_quad(field, theme.window.input_background, panel);
            scene.push_quad(
                Rect::new(field.origin.x, field.origin.y, 1.0, field.size.height),
                theme.window.focus_border,
                panel,
            );
            scene.push_quad(
                Rect::new(field.origin.x, field.origin.y, field.size.width, 1.0),
                theme.window.focus_border,
                panel,
            );
            scene.push_quad(
                Rect::new(field.origin.x, field.max_y() - 1.0, field.size.width, 1.0),
                theme.window.focus_border,
                panel,
            );
        }
    }

    /// Draws the marks of a directory: the arrow that opens it and its icon.
    ///
    /// A row that is being named has no arrow yet: there is nothing under it to
    /// open.
    #[allow(clippy::too_many_arguments)]
    fn draw_directory_icon(
        scene: &mut FrameScene,
        panel: Rect,
        row: &Row,
        indent: f32,
        icon_x: f32,
        editing: bool,
        tree_entry: bool,
        theme: &Palette,
    ) {
        // A row that is being named has no arrow yet: there is nothing
        // under it to open.
        if !editing {
            let marker = if row.expanded {
                icons::Icon::ChevronDown
            } else {
                icons::Icon::ChevronRight
            };
            icons::draw(
                scene,
                panel,
                Rect::new(indent, row.rect.origin.y + 5.0, DISCLOSURE_WIDTH, 12.0),
                marker,
                // The color of the name of a directory.
                theme.window.side_bar_directory_foreground,
            );
        }
        if tree_entry {
            icons::draw(
                scene,
                panel,
                Rect::new(
                    icon_x,
                    row.rect.origin.y + (ROW_HEIGHT - file_icons::SIZE) / 2.0,
                    file_icons::SIZE,
                    file_icons::SIZE,
                ),
                if row.expanded {
                    icons::Icon::FolderOpened
                } else {
                    icons::Icon::Folder
                },
                theme.window.file_icon_setting,
            );
        }
    }

    /// Draws the mark of a file: it says what kind of file it is.
    fn draw_file_icon(
        scene: &mut FrameScene,
        panel: Rect,
        row: &Row,
        icon_x: f32,
        path: &Path,
        theme: &Palette,
    ) {
        // The mark of the file says what kind of file it is.
        file_icons::draw_path(
            scene,
            panel,
            Rect::new(
                icon_x,
                row.rect.origin.y + (ROW_HEIGHT - file_icons::SIZE) / 2.0,
                file_icons::SIZE,
                file_icons::SIZE,
            ),
            path,
            theme,
        );
    }

    /// Draws the name of the row.
    ///
    /// The name of a directory and the name of a file are told apart by their
    /// color.
    #[allow(clippy::too_many_arguments)]
    fn draw_row_title(
        scene: &mut FrameScene,
        _panel: Rect,
        row: &Row,
        name_x: f32,
        field: Rect,
        editing: bool,
        focus: bool,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // The detail is right-aligned on the same row. Reserve its room here
        // so a narrow side bar elides the title instead of painting both texts
        // on top of each other.
        let detail_width = if row.detail.is_empty() {
            0.0
        } else {
            measurer
                .measure(&row.detail, 12.0)
                .width
                .min((row.rect.size.width - 2.0 * PADDING).max(0.0))
                + PADDING
        };
        let title_width = (row.rect.max_x() - name_x - PADDING - detail_width).max(0.0);
        if title_width <= 0.0 {
            return;
        }
        let bounds = Rect::new(name_x, row.rect.origin.y + 3.0, title_width, 18.0);
        scene.push_text(
            row.title.clone(),
            bounds,
            TextStyle {
                clip: if editing { field } else { bounds },
                // The name of a directory and the name of a file are told
                // apart by their color.
                color: if editing {
                    theme.window.input_foreground
                } else if row.selected && focus {
                    theme.window.list_active_selection_foreground
                } else if row.directory {
                    theme.window.side_bar_directory_foreground
                } else {
                    theme.window.side_bar_file_foreground
                },
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
    }

    /// Draws the caret that stands in the name that is being typed.
    #[allow(clippy::too_many_arguments)]
    fn draw_editing_caret(
        scene: &mut FrameScene,
        row: &Row,
        editing: bool,
        name_x: f32,
        field: Rect,
        name_caret: Option<usize>,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        if editing {
            let caret = name_caret.unwrap_or(row.title.len()).min(row.title.len());
            let before = row.title.get(..caret).unwrap_or(&row.title);
            let width = measurer.measure(before, 13.0).width;
            scene.push_overlay_quad(
                Rect::new(
                    name_x + width + 1.0,
                    row.rect.origin.y + 4.0,
                    1.0,
                    ROW_HEIGHT - 8.0,
                ),
                theme.window.editor_cursor_foreground,
                field,
            );
        }
    }

    /// Draws the text that stands on the right of the row.
    fn draw_row_detail(
        scene: &mut FrameScene,
        _viewport: Rect,
        panel: Rect,
        row: &Row,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        if !row.detail.is_empty() {
            let width = measurer
                .measure(&row.detail, 12.0)
                .width
                .min((panel.size.width - 2.0 * PADDING).max(0.0));
            if width <= 0.0 {
                return;
            }
            let bounds = Rect::new(
                (panel.max_x() - PADDING - width).max(panel.origin.x + PADDING),
                row.rect.origin.y + 4.0,
                width,
                16.0,
            );
            scene.push_text(
                row.detail.clone(),
                bounds,
                TextStyle {
                    clip: bounds,
                    // The color of the text on the right of a row.
                    color: theme.window.side_bar_detail_foreground,
                    font_size: 12.0,
                    line_height: 16.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
    }

    /// The place the box that filters the files stands in.
    ///
    /// The box stands at the top of the file tree, the way VS Code puts it under
    /// the title of the section.
    pub fn filter_area(content: Rect) -> Rect {
        Rect::new(
            content.origin.x + PADDING,
            content.origin.y + 4.0,
            (content.size.width - 2.0 * PADDING).max(1.0),
            FILTER_HEIGHT - 8.0,
        )
    }

    /// Draws the box that filters the files.
    ///
    /// The box has the look of an input: a border, a ground, and a caret that
    /// stands where the next character will go. The text that is written in it
    /// slides to the left when it does not fit, so that the caret is always
    /// visible.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_filter(
        scene: &mut FrameScene,
        viewport: Rect,
        area: Rect,
        text: &str,
        caret: usize,
        placeholder: &str,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        let Some(clip) = area.intersection(viewport) else {
            return;
        };
        scene.push_quad(area, theme.window.input_border, clip);
        scene.push_quad(
            Rect::new(
                area.origin.x + 1.0,
                area.origin.y + 1.0,
                (area.size.width - 2.0).max(0.0),
                (area.size.height - 2.0).max(0.0),
            ),
            theme.window.input_background,
            clip,
        );
        let field = Rect::new(
            area.origin.x + 8.0,
            area.origin.y + 4.0,
            (area.size.width - 16.0).max(0.0),
            18.0,
        );
        let Some(field_clip) = field.intersection(clip) else {
            return;
        };
        let advance = measurer.measure(text, 13.0).width;
        let offset = (advance + 1.0 - field.size.width).max(0.0);
        scene.push_text(
            if text.is_empty() { placeholder } else { text },
            Rect::new(
                field.origin.x - offset,
                field.origin.y,
                field.size.width + offset,
                18.0,
            ),
            TextStyle {
                clip: field_clip,
                color: if text.is_empty() {
                    theme.window.input_placeholder_foreground
                } else {
                    theme.window.input_foreground
                },
                font_size: 13.0,
                line_height: 18.0,
                family: TextFamily::SansSerif,
            },
        );
        // The caret stands where the next character will go.
        let before: String = text.chars().take(caret).collect();
        let before_width = measurer.measure(&before, 13.0).width;
        scene.push_quad(
            Rect::new(
                field.origin.x + before_width - offset,
                field.origin.y,
                1.0,
                18.0,
            ),
            theme.window.editor_cursor_foreground,
            field_clip,
        );
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mobius_ui::MonospaceMeasurer;

        /// The colors of the window, as the default theme gives them.
        fn theme() -> Palette {
            let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
            Palette {
                text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
                window,
            }
        }

        /// The panel of a side bar.
        fn panel() -> Rect {
            Rect::new(48.0, 0.0, 220.0, 400.0)
        }

        /// A tree with one directory and one file.
        fn nodes() -> Vec<TreeNode> {
            vec![
                TreeNode {
                    name: "src".to_owned(),
                    path: PathBuf::from("src"),
                    kind: NodeKind::Directory,
                    children: Vec::new(),
                    expanded: true,
                    depth: 0,
                },
                TreeNode {
                    name: "main.rs".to_owned(),
                    path: PathBuf::from("src/main.rs"),
                    kind: NodeKind::File,
                    children: Vec::new(),
                    expanded: false,
                    depth: 1,
                },
            ]
        }

        #[test]
        fn the_rows_of_the_tree_are_under_each_other() {
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].rect.origin.y, panel().origin.y);
            assert_eq!(rows[1].rect.origin.y, panel().origin.y + ROW_HEIGHT);
        }

        #[test]
        fn a_directory_is_told_from_a_file() {
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            assert!(rows[0].directory);
            assert!(rows[0].expanded);
            assert!(!rows[1].directory);
            assert_eq!(rows[1].depth, 1);
        }

        #[test]
        fn the_rows_that_do_not_fit_are_left_out() {
            let small = Rect::new(48.0, 0.0, 220.0, 30.0);
            let rows = tree_rows(&nodes(), small, &BTreeMap::new());
            assert_eq!(rows.len(), 1);
        }

        #[test]
        fn the_row_that_was_clicked_is_the_one_under_the_point() {
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            let first = rows[0].rect;
            assert_eq!(
                hit(
                    &rows,
                    Point {
                        x: 60.0,
                        y: first.origin.y + 4.0
                    }
                ),
                Some(&rows[0])
            );
            assert_eq!(hit(&rows, Point { x: 60.0, y: 380.0 }), None);
        }

        #[test]
        fn clicking_a_row_of_the_tree_opens_the_file() {
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            assert_eq!(
                rows[1].action,
                Action::OpenFile(PathBuf::from("src/main.rs"))
            );
        }

        #[test]
        fn the_file_has_a_mark_that_says_what_kind_of_file_it_is() {
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(8.0);
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                panel(),
                "文件",
                &[],
                &rows,
                None,
                true,
                None,
                &mut measurer,
                &theme(),
            );
            // The mark of the file is drawn in the colour of its kind, as a glyph
            // of the icon font.
            let code = file_icons::color_of(file_icons::Kind::Code, &theme());
            assert!(
                scene
                    .glyph_runs
                    .iter()
                    .any(|run| run.color == code && run.family == TextFamily::Icon),
                "the mark of the file is drawn"
            );
        }

        #[test]
        fn the_name_of_the_file_starts_after_its_mark() {
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(8.0);
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                panel(),
                "文件",
                &[],
                &rows,
                None,
                true,
                None,
                &mut measurer,
                &theme(),
            );
            assert!(
                scene
                    .glyph_runs
                    .iter()
                    .any(|run| { run.text == icons::Icon::FolderOpened.codepoint().to_string() })
            );
            let name = scene
                .glyph_runs
                .iter()
                .find(|run| run.text == "main.rs")
                .unwrap()
                .bounds;
            assert_eq!(
                name.origin.x,
                panel().origin.x + PADDING + INDENT + DISCLOSURE_WIDTH + MARK_WIDTH
            );
        }

        #[test]
        fn the_row_a_file_would_land_in_has_the_ground_of_a_place_where_a_file_may_be_put() {
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(8.0);
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                panel(),
                "文件",
                &[],
                &rows,
                None,
                true,
                Some(Path::new("src")),
                &mut measurer,
                &theme(),
            );
            assert!(
                scene
                    .quads
                    .iter()
                    .any(|quad| quad.color == theme().window.list_drop_background),
                "the row the file would land in is drawn in the colour of a place where a file may be put"
            );
        }

        /// A button of the title bar.
        fn an_action(title: &str, command: &str) -> TitleAction {
            TitleAction {
                title: title.to_owned(),
                command: command.to_owned(),
            }
        }

        #[test]
        fn the_letter_of_a_changed_file_is_written_next_to_it() {
            let mut badges = BTreeMap::new();
            badges.insert(PathBuf::from("src/main.rs"), "M".to_owned());

            let rows = tree_rows(&nodes(), panel(), &badges);

            assert_eq!(rows[1].detail, "M", "the file that changed says so");
            assert_eq!(rows[0].detail, "", "the folder says nothing of its own");
        }

        #[test]
        fn a_file_that_git_does_not_know_has_no_letter() {
            let rows = tree_rows(&nodes(), panel(), &BTreeMap::new());

            assert_eq!(rows[1].detail, "");
        }

        #[test]
        fn a_narrow_row_keeps_its_title_out_of_its_detail() {
            let narrow = Rect::new(48.0, 0.0, 96.0, ROW_HEIGHT);
            let rows = list_rows(
                narrow,
                vec![Row::text(
                    "language server diagnostics",
                    "many problems found",
                )],
            );
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(8.0);

            draw_rows(
                &mut scene,
                Rect::new(0.0, 0.0, 800.0, 600.0),
                narrow,
                &rows,
                None,
                false,
                None,
                &mut measurer,
                &theme(),
            );

            let title = scene
                .glyph_runs
                .iter()
                .find(|run| run.text == "language server diagnostics")
                .map(|run| run.bounds);
            let detail = scene
                .glyph_runs
                .iter()
                .find(|run| run.text == "many problems found")
                .expect("the detail is drawn")
                .bounds;
            assert!(
                title.is_none_or(|title| title.max_x() <= detail.origin.x),
                "the title is clipped before the detail begins"
            );
            assert!(detail.origin.x >= narrow.origin.x + PADDING);
            assert!(detail.max_x() <= narrow.max_x() - PADDING);
        }

        #[test]
        fn the_buttons_of_the_title_bar_come_from_the_right() {
            let mut measurer = MonospaceMeasurer::new(8.0);
            let actions = vec![an_action("一", "one.go"), an_action("二", "two.go")];
            let buttons = title_buttons(panel(), "文件", &actions, &mut measurer);
            assert_eq!(buttons.len(), 2);
            // The first one in the list is the one nearest to the edge of the
            // window, the way VS Code puts it.
            assert!(buttons[0].rect.max_x() > buttons[1].rect.max_x());
            assert_eq!(buttons[0].title, "一");
            assert_eq!(buttons[0].command, "one.go");
        }

        #[test]
        fn a_narrow_title_bar_reserves_space_for_its_title() {
            let mut measurer = MonospaceMeasurer::new(8.0);
            let narrow = Rect::new(40.0, 0.0, 72.0, 200.0);
            let actions = [an_action("新文件夹", "explorer.newFolder")];
            assert!(
                title_buttons(narrow, "资源管理器", &actions, &mut measurer)
                    .iter()
                    .all(|button| button.command == MORE_COMMAND)
            );
        }

        #[test]
        fn a_button_that_does_not_fit_is_left_out() {
            let mut measurer = MonospaceMeasurer::new(8.0);
            let actions: Vec<TitleAction> = (0..8)
                .map(|number| an_action("一个按钮", &format!("command{number}")))
                .collect();
            let buttons = title_buttons(panel(), "资源管理器", &actions, &mut measurer);
            assert!(
                buttons.len() < actions.len(),
                "the buttons that do not fit are left out"
            );
            // Every button that is there is whole: a button that is drawn half is
            // a button that cannot be pressed.
            for button in &buttons {
                assert!(button.rect.max_x() <= panel().max_x());
                assert!(button.rect.origin.x >= panel().origin.x);
            }
        }

        #[test]
        fn the_button_under_the_point_is_the_one_that_was_pressed() {
            let mut measurer = MonospaceMeasurer::new(8.0);
            let actions = vec![an_action("刷新", "one.go")];
            let buttons = title_buttons(panel(), "文件", &actions, &mut measurer);
            let button = &buttons[0];
            let point = Point {
                x: button.rect.origin.x + 2.0,
                y: button.rect.origin.y + 2.0,
            };
            assert_eq!(
                hit_button(&buttons, point).map(|one| one.command.as_str()),
                Some("one.go")
            );
            assert!(hit_button(&buttons, Point { x: 0.0, y: 500.0 }).is_none());
        }
    }
}

pub(crate) mod status_bar {
    //! The status bar at the bottom of the window.
    //!
    //! The bar says three things: on the left what is open and what is wrong
    //! with it, in the middle what the editor is doing inside, on the right
    //! where the caret is.
    //!
    //! It is at the bottom of the window because that is where it belongs: the
    //! text of the document is the thing the person looks at, and a bar above it
    //! pushes the text down.

    use mobius_render::{FrameScene, Point, Rect, TextFamily, TextStyle};
    use mobius_ui::TextMeasurer;

    use crate::theme::Palette;
    use crate::ui_element::{Element, LayoutContext, PaintContext};

    /// The space on the left of the text.
    const PADDING: f32 = 12.0;

    /// The room of the bell of the messages.
    const BELL: f32 = 16.0;

    /// The bell of the messages, when the bar has one.
    ///
    /// The bell is the way the messages of the editor are found: it stands at the
    /// far right of the bar, and it has a dot on it while there is something that
    /// has not been read.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Bell {
        /// How many messages have not been read.
        pub unread: usize,
        /// Whether the messages stay off the screen.
        pub do_not_disturb: bool,
    }

    /// What the status bar says.
    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct StatusBar {
        /// The file that is open, and what is wrong with it.
        pub left: String,
        /// Error and warning counts for the active document.
        pub problems: Option<(usize, usize)>,
        /// What the editor is doing inside.
        pub middle: String,
        /// Where the caret is, and what the file is.
        pub right: String,
        /// The bell of the messages, when the editor has something to say.
        pub bell: Option<Bell>,
    }

    impl StatusBar {
        /// Where the bell of the messages is, when the bar has one.
        ///
        /// The drawing and the clicking both go through here: a bell that is
        /// drawn in one place and clicked in another is a bell that cannot be
        /// clicked.
        pub fn the_bell(&self, rect: Rect) -> Option<Rect> {
            self.bell.map(|_| {
                Rect::new(
                    rect.max_x() - PADDING - BELL,
                    rect.origin.y + 4.0,
                    BELL,
                    (rect.size.height - 8.0).max(8.0),
                )
            })
        }

        /// The name of the glyph of the bell.
        ///
        /// The same four pictures VS Code uses: a bell, a bell with a dot when
        /// something has not been read, and the two of them with a line through
        /// them when the messages are not to be shown.
        fn the_name_of_the_bell(bell: Bell) -> &'static str {
            match (bell.do_not_disturb, bell.unread) {
                (true, 0) => "bell-slash",
                (true, _) => "bell-slash-dot",
                (false, 0) => "bell",
                (false, _) => "bell-dot",
            }
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Hit {
        Bell,
    }

    /// One-frame adapter that gives the status bar the common UI lifecycle.
    pub struct StatusBarElement<'a> {
        bar: &'a StatusBar,
        theme: &'a Palette,
        bounds: Rect,
    }

    impl<'a> StatusBarElement<'a> {
        pub fn new(bar: &'a StatusBar, theme: &'a Palette) -> Self {
            Self {
                bar,
                theme,
                bounds: Rect::default(),
            }
        }
    }

    impl Element for StatusBarElement<'_> {
        type Hit = Hit;

        fn layout(&mut self, cx: &mut LayoutContext, bounds: Rect) -> Rect {
            self.bounds = bounds.intersection(cx.viewport).unwrap_or_default();
            self.bounds
        }

        fn hit_test(&self, point: Point) -> Option<Self::Hit> {
            self.bar
                .the_bell(self.bounds)
                .filter(|bell| bell.contains(point))
                .map(|_| Hit::Bell)
        }

        fn paint(&self, cx: &mut PaintContext<'_>) {
            draw(
                cx.scene,
                cx.viewport,
                self.bounds,
                self.bar,
                cx.measurer,
                self.theme,
            );
        }

        fn accessibility(&self) -> crate::accessibility::Node {
            let value = [&self.bar.left, &self.bar.middle, &self.bar.right]
                .into_iter()
                .filter(|part| !part.is_empty())
                .map(String::as_str)
                .collect::<Vec<_>>()
                .join("; ");
            crate::accessibility::Node::new(
                crate::accessibility::Role::StatusBar,
                "状态栏",
                self.bounds,
            )
            .with_value(value)
        }
    }

    /// Draws the bar.
    pub fn draw(
        scene: &mut FrameScene,
        viewport: Rect,
        rect: Rect,
        bar: &StatusBar,
        measurer: &mut dyn TextMeasurer,
        theme: &Palette,
    ) {
        // The color of the bar.
        scene.push_quad(rect, theme.window.status_bar_background, viewport);
        // The color of the line above the bar.
        scene.push_quad(
            Rect::new(rect.origin.x, rect.origin.y, rect.size.width, 1.0),
            theme.window.status_bar_border,
            viewport,
        );

        let height = rect.size.height;
        // The bell of the messages stands at the far right of the bar: the things
        // that say something are the last thing a person reads.
        let bell = bar.the_bell(rect);
        let mut x = rect.origin.x + PADDING;
        if let Some((errors, warnings)) = bar.problems {
            let color = theme.window.status_bar_foreground;
            for (name, count) in [("error", errors), ("warning", warnings)] {
                let slot = Rect::new(x, rect.origin.y, 14.0, height);
                crate::icons::draw_by_name(
                    scene,
                    viewport,
                    crate::icons::centered_rect(slot, 14.0),
                    name,
                    color,
                );
                x += 16.0;
                let count = count.to_string();
                let width = measurer.measure(&count, 12.0).width;
                scene.push_text(
                    count,
                    Rect::new(x, rect.origin.y + 4.0, width + 2.0, height - 4.0),
                    TextStyle {
                        clip: viewport,
                        color,
                        font_size: 12.0,
                        line_height: height - 6.0,
                        family: TextFamily::SansSerif,
                    },
                );
                x += width + 8.0;
            }
        }
        if !bar.left.is_empty() {
            let width = measurer.measure(&bar.left, 12.0).width;
            scene.push_text(
                bar.left.clone(),
                Rect::new(x, rect.origin.y + 4.0, width + 2.0, height - 4.0),
                TextStyle {
                    clip: viewport,
                    // The color of the text on the left.
                    color: theme.window.status_bar_foreground,
                    font_size: 12.0,
                    line_height: height - 6.0,
                    family: TextFamily::SansSerif,
                },
            );
            x += width + 24.0;
        }
        if !bar.middle.is_empty() {
            let width = measurer.measure(&bar.middle, 12.0).width;
            scene.push_text(
                bar.middle.clone(),
                Rect::new(x, rect.origin.y + 4.0, width + 2.0, height - 4.0),
                TextStyle {
                    clip: viewport,
                    // The color of the text in the middle.
                    color: theme.window.text_faint,
                    font_size: 12.0,
                    line_height: height - 6.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        if !bar.right.is_empty() {
            let width = measurer.measure(&bar.right, 12.0).width;
            // The text of the right gives the bell its room.
            let room = bell.map_or(0.0, |bell| bell.size.width + 8.0);
            scene.push_text(
                bar.right.clone(),
                Rect::new(
                    rect.max_x() - PADDING - room - width,
                    rect.origin.y + 4.0,
                    width + 2.0,
                    height - 4.0,
                ),
                TextStyle {
                    clip: viewport,
                    // The color of the text on the right.
                    color: theme.window.status_bar_item_foreground,
                    font_size: 12.0,
                    line_height: height - 6.0,
                    family: TextFamily::SansSerif,
                },
            );
        }
        // The bell itself.
        if let (Some(bell), Some(rect)) = (bar.bell, bell) {
            let name = StatusBar::the_name_of_the_bell(bell);
            crate::icons::draw_by_name(
                scene,
                viewport,
                rect,
                name,
                theme.window.status_bar_item_foreground,
            );
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use mobius_render::Point;
        use mobius_ui::MonospaceMeasurer;

        /// The colors of the window, as the default theme gives them.
        fn theme() -> Palette {
            let window = crate::theme::Window::from_colors(&std::collections::BTreeMap::new());
            Palette {
                text: crate::theme::Text::from_colors(&std::collections::HashMap::new(), &window),
                window,
            }
        }

        #[test]
        fn the_bar_is_drawn_at_the_bottom_of_the_window() {
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(6.0);
            let rect = Rect::new(0.0, 776.0, 1280.0, 24.0);
            let bar = StatusBar {
                left: "main.rs".to_owned(),
                middle: "Buffer v0".to_owned(),
                right: "行 1，列 1".to_owned(),
                problems: None,
                bell: None,
            };
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 1280.0, 800.0),
                rect,
                &bar,
                &mut measurer,
                &theme(),
            );
            assert_eq!(scene.quads[0].bounds, rect);
            assert_eq!(scene.glyph_runs.len(), 3);
        }

        #[test]
        fn an_empty_bar_says_nothing() {
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(6.0);
            let bar = StatusBar::default();
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 1280.0, 800.0),
                Rect::new(0.0, 776.0, 1280.0, 24.0),
                &bar,
                &mut measurer,
                &theme(),
            );
            assert!(scene.glyph_runs.is_empty());
        }

        #[test]
        fn the_bell_is_at_the_far_right_of_the_bar() {
            let mut scene = FrameScene::default();
            let mut measurer = MonospaceMeasurer::new(6.0);
            let rect = Rect::new(0.0, 776.0, 1280.0, 24.0);
            let bar = StatusBar {
                left: String::new(),
                middle: String::new(),
                right: "行 1，列 1".to_owned(),
                problems: None,
                bell: Some(Bell {
                    unread: 2,
                    do_not_disturb: false,
                }),
            };
            let bell = bar.the_bell(rect).expect("the bar has a bell");
            assert_eq!(bell.max_x(), rect.max_x() - 12.0);
            draw(
                &mut scene,
                Rect::new(0.0, 0.0, 1280.0, 800.0),
                rect,
                &bar,
                &mut measurer,
                &theme(),
            );
            assert_eq!(
                scene.glyph_runs.len(),
                2,
                "the text of the bar and the bell"
            );
            assert_eq!(
                scene.glyph_runs[1].family,
                mobius_render::TextFamily::Icon,
                "the bell is a glyph of the icon font"
            );
        }

        #[test]
        fn a_bell_that_is_clicked_is_the_one_that_is_drawn() {
            let rect = Rect::new(0.0, 776.0, 1280.0, 24.0);
            let bar = StatusBar {
                problems: None,
                bell: Some(Bell::default()),
                ..StatusBar::default()
            };
            let bell = bar.the_bell(rect).expect("the bar has a bell");
            assert!(bell.contains(Point {
                x: 1260.0,
                y: 788.0
            }));
            assert!(!bell.contains(Point {
                x: 1200.0,
                y: 788.0
            }));
        }
    }
}
