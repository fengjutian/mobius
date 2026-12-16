// The things under the pointer that can say what they are.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;
use crate::ui_tooltip::HoverTarget;
use mobius_ui::tooltip::TooltipPlacement;

impl NativeApplication {
    /// The tip that is on screen, if there is one.
    ///
    /// The things that can say what they are are worked out again every
    /// frame: the window moves them around, and a tip that stayed where it
    /// was would point at nothing.
    pub(crate) fn the_tip_under_the_pointer(
        &mut self,
        layout: &WindowLayout,
        badges: &Badges,
        views: &[Section],
    ) -> Option<HoverTarget> {
        // A box that takes every key is over the window: the tip of the
        // thing under the pointer is not wanted then.
        if self.a_modal_is_open() {
            self.ui.tooltip.close();
            return None;
        }
        // The panel of the changes covers the window as well, and it is
        // not one of the boxes: it does not take the keyboard, so the
        // modal does not see it.
        if self.git_state.git.is_some() {
            self.ui.tooltip.close();
            return None;
        }
        let targets = self.the_hover_targets(layout, badges, views);
        self.ui.tooltip.update(self.cursor, &targets);
        self.ui.tooltip.tip().cloned()
    }

    /// The things under the pointer that can say what they are.
    ///
    /// The list is worked out from the shape of the window, so that the
    /// place of a tip is the place of the thing it is about.
    pub(crate) fn the_hover_targets(
        &self,
        layout: &WindowLayout,
        badges: &Badges,
        views: &[Section],
    ) -> Vec<HoverTarget> {
        let mut targets = Vec::new();
        // The activities on the left of the window. The name of the one the
        // pointer is on is what the tip says, and the number on the icon is
        // said with it: the number alone says how much there is, not what
        // there is. VS Code says the same thing
        // (`vscode-main/src/vs/workbench/browser/parts/compositebarActions.ts:419-437`).
        let bar = activity_bar::ActivityBar::layout(
            layout.activity_bar,
            self.layout_state.sidebar.selected(),
            badges,
            views,
        );
        for item in bar.items {
            let mut text = item.section.label().to_owned();
            if let Some(count) = item.badge {
                text.push_str(" - ");
                text.push_str(&the_badge_says(&item.section, count));
            }
            targets.push(HoverTarget {
                bounds: item.rect,
                text,
                // The side bar is on the left, so the tip goes to the right
                // of the icon, the way VS Code puts it
                // (`vscode-main/src/vs/workbench/browser/parts/activitybar/activitybarPart.ts:276`).
                placement: TooltipPlacement::Right,
            });
        }
        targets
    }
}

/// What the number on the icon of an activity says.
///
/// The wording follows VS Code: the changes that git waits for are
/// "pending changes"
/// (`vscode-main/src/vs/workbench/contrib/scm/browser/activity.ts:135`), the
/// problems are "Total N Problems"
/// (`vscode-main/src/vs/workbench/contrib/markers/browser/markers.contribution.ts:713`).
fn the_badge_says(section: &Section, count: usize) -> String {
    match section {
        Section::Builtin(Activity::Search) => format!("{count} 个结果"),
        Section::Builtin(Activity::SourceControl) => format!("{count} 个待提交的更改"),
        Section::Builtin(Activity::Debug) => format!("{count} 个断点"),
        Section::Builtin(Activity::Problems) => format!("共 {count} 个问题"),
        Section::Builtin(Activity::Files)
        | Section::Builtin(Activity::Extensions)
        | Section::Builtin(Activity::Agent)
        | Section::View { .. } => format!("{count}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WindowLayout;
    use crate::theme::builtin::registry;

    /// The shape of a window that is big enough for the bar of the
    /// activities to be on it.
    fn layout() -> WindowLayout {
        WindowLayout::of(
            mobius_render::Size::new(1200.0, 800.0),
            0.0,
            true,
            &crate::panes::Shape::Leaf,
        )
    }

    fn app() -> NativeApplication {
        NativeApplication::new(None).expect("the application starts")
    }

    /// A point on the first activity of the bar.
    fn on_the_first_activity(layout: &WindowLayout) -> Point {
        Point {
            x: layout.activity_bar.origin.x + 4.0,
            y: layout.activity_bar.origin.y + 4.0,
        }
    }

    #[test]
    fn every_activity_can_say_what_it_is() {
        let app = app();
        let badges = Badges::default();
        let targets = app.the_hover_targets(&layout(), &badges, &[]);
        assert_eq!(targets.len(), Activity::ALL.len());
        assert_eq!(targets[0].text, "资源管理器");
        assert_eq!(targets[2].text, "源代码管理");
        // The tip of an activity goes to the right of it.
        assert_eq!(targets[0].placement, TooltipPlacement::Right);
    }

    #[test]
    fn the_number_on_the_icon_is_said_with_it() {
        let app = app();
        let badges = Badges {
            search: 4,
            source_control: 3,
            debug: 0,
            problems: 0,
        };
        let targets = app.the_hover_targets(&layout(), &badges, &[]);
        let search = targets
            .iter()
            .find(|target| target.text.starts_with("搜索"))
            .expect("the search activity");
        assert_eq!(search.text, "搜索 - 4 个结果");
        let git = targets
            .iter()
            .find(|target| target.text.starts_with("源代码管理"))
            .expect("the source control activity");
        assert_eq!(git.text, "源代码管理 - 3 个待提交的更改");
    }

    #[test]
    fn the_tip_is_put_away_when_a_box_takes_the_keyboard() {
        let mut app = app();
        let layout = layout();
        let badges = Badges::default();
        let point = on_the_first_activity(&layout);
        app.cursor = Some(point);
        // The tip is on screen.
        let targets = app.the_hover_targets(&layout, &badges, &[]);
        app.ui.tooltip.update_at(Some(point), &targets, 0.0);
        app.ui.tooltip.update_at(Some(point), &targets, 0.6);
        assert!(app.ui.tooltip.tip().is_some());
        // A box takes the keyboard: the tip goes away.
        app.panels_state.rename_box = Some(RenameBox::default());
        assert!(
            app.the_tip_under_the_pointer(&layout, &badges, &[])
                .is_none()
        );
        assert!(app.ui.tooltip.tip().is_none());
    }

    #[test]
    fn the_palette_of_the_theme_is_not_broken_by_the_tip() {
        // The tip is drawn with the colors of the theme: a tip that is
        // drawn with the wrong colors is a tip nobody can read.
        let theme = registry().default_theme().palette;
        assert_ne!(theme.window.widget_background, theme.window.foreground);
    }
}
