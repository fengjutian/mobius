// The video behavior of the window.
//
// Part of `NativeApplication`; the parts live in `crates/platform/src/app/`.

use super::*;

impl NativeApplication {
    /// The video of the tab in front, when that tab is a video.
    pub(crate) fn the_active_video(&self) -> Option<TabId> {
        let pane = self.panes.get(front_tab(&self.groups))?;
        self.tabs_state
            .videos
            .contains_key(&pane.tab)
            .then_some(pane.tab)
    }

    /// Gives every video its next picture, and lets it play its sound.
    ///
    /// The answer says whether the window has to be drawn again: a video that
    /// plays is drawn again for as long as it plays, and a tab that went
    /// behind another one stops.
    pub(crate) fn pump_video(&mut self) -> bool {
        let active = self.the_active_video();
        let mut changed = false;
        let any_playing = self
            .tabs_state
            .videos
            .values()
            .any(|video| video.player.playing());
        // Every video that is not the one in front stops: a tab that is not on
        // the screen has no business playing its sound.
        for (tab, video) in self.tabs_state.videos.iter_mut() {
            if Some(*tab) != active && video.player.playing() {
                video.player.pause();
                changed = true;
            }
        }
        for video in self.tabs_state.videos.values_mut() {
            if let Some(renderer) = self.renderer.as_mut()
                && let Some(frame) = video.player.next_frame()
            {
                let (width, height) = (video.player.info().width, video.player.info().height);
                match renderer.insert_image(width, height, &frame.rgba) {
                    Ok(texture) => {
                        if let Some(old) = video.texture.replace(texture) {
                            renderer.textures_mut().remove(old);
                        }
                        video.width = width;
                        video.height = height;
                        changed = true;
                    }
                    Err(error) => {
                        video.player.fail(format!("{error:?}"));
                        changed = true;
                    }
                }
            }
            if video.player.tick() {
                changed = true;
            }
        }
        changed || any_playing
    }

    /// Handles the keys of the page of a video.
    ///
    /// Space plays and pauses, the arrows move the play head, Home and End go
    /// to the two ends. The answer says whether the key was one of these.
    pub(crate) fn handle_video_key<T: AsRef<str>>(&mut self, key: &Key<T>, repeat: bool) -> bool {
        let Some(tab) = self.the_active_video() else {
            return false;
        };
        let Some(video) = self.tabs_state.videos.get_mut(&tab) else {
            return false;
        };
        match key {
            Key::Named(NamedKey::Space) => {
                if !repeat {
                    video.player.toggle();
                }
            }
            Key::Named(NamedKey::ArrowLeft) => {
                let at = (video.player.position() - 5.0).max(0.0);
                video.player.seek(at);
            }
            Key::Named(NamedKey::ArrowRight) => {
                let at = video.player.position() + 5.0;
                video.player.seek(at);
            }
            Key::Named(NamedKey::Home) => video.player.seek(0.0),
            Key::Named(NamedKey::End) => {
                let at = video.player.info().duration;
                video.player.seek(at);
            }
            _ => return false,
        }
        true
    }

    /// Handles a click in the page of a video.
    pub(crate) fn press_video_page(&mut self, cursor: Point, place: &ColumnLayout) {
        let Some(tab) = self.groups.front() else {
            return;
        };
        let Some(pane) = self.panes.get(tab) else {
            return;
        };
        let tab = pane.tab;
        let Some(video) = self.tabs_state.videos.get_mut(&tab) else {
            return;
        };
        let duration = video.player.info().duration;
        match video_player::hit(page_area(place), cursor, duration) {
            Some(video_player::Action::Toggle) => video.player.toggle(),
            Some(video_player::Action::Seek(at)) => video.player.seek(at),
            None => {}
        }
    }
}
