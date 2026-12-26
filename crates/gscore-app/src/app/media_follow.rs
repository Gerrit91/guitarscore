//! When the score follows the linked media's sync points (M27): only while the recording
//! or the video plays along. A song opened to practice with its own sound keeps its
//! written tempo; the video's sound or its window brings the recording's time.

use super::GuitarScoreApp;
use super::media::MediaState;

impl GuitarScoreApp {
    /// Keeps the Video window's state with its tab. A song opens with the window shown only
    /// if its saved levels let the video be heard; afterwards the tab remembers the user's
    /// choice. A video that becomes heard before its page was loaded shows the window,
    /// since only a shown window loads the page; silent again, that window closes again, so
    /// the song is back in its own tempo. One opened by hand stays.
    fn settle_video_window(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            self.video.tab = None;
            return;
        };
        let id = tab.id;
        let remembered = tab.video_hidden;
        let linked = self.linked_video();
        let heard = linked
            .as_ref()
            .is_some_and(|(_, state)| state.heard().video);
        if self.video.tab != Some(id) {
            if let Some(before) = self.video.tab
                && let Some(tab) = self.tabs.iter_mut().find(|tab| tab.id == before)
            {
                tab.video_hidden = Some((self.video.hidden, self.video.by_sound));
            }
            self.video.tab = Some(id);
            (self.video.hidden, self.video.by_sound) =
                remembered.unwrap_or((self.links_video() && !heard, None));
        } else {
            // Opened or closed by hand since: that choice holds.
            let hidden = self.video.hidden;
            let by_sound = self.video.by_sound.filter(|set| *set == hidden);
            let opens = heard
                && !self.video.heard
                && hidden
                && self.video.available()
                && (by_sound.is_some()
                    || linked.is_some_and(|(video, _)| !self.video.loaded(&video)));
            let closes = !heard && self.video.heard && by_sound == Some(false);
            if opens || closes {
                self.video.hidden = closes;
            }
            self.video.by_sound = if opens || closes {
                Some(closes)
            } else {
                by_sound
            };
        }
        self.video.heard = heard;
    }

    /// Tells playback whether the score follows the sync points now (see
    /// [`GuitarScoreApp::media_plays_along`]); a change retimes the song in place.
    pub(super) fn sync_media_follow(&mut self) {
        self.settle_video_window();
        let follows = self.media_plays_along();
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        if let Err(error) = self.playback.set_media_followed(tab.sound_song(), follows) {
            self.notice = Some(error);
        }
    }

    /// Whether only the open Video window makes the score follow the sync points: neither the
    /// recording nor the video is heard.
    pub(super) fn follows_silent_video(&self) -> bool {
        let heard = self.document().and_then(|d| MediaState::of_song(d.song()));
        let heard = heard.map(|state| state.heard());
        self.playback.follows_media()
            && !self.video.hidden
            && !self.sync_mode_active()
            && heard.is_some_and(|heard| !heard.video && !heard.recording)
    }

    /// Whether linked media plays along: the recording is heard (or is about to be, while
    /// it is decoded), or the video is heard or its window is open. Media that cannot play
    /// here (a file on another computer, no web view, a removed video) does not count. A
    /// picture that only steps aside for a moment (the mixer, a dialog) still does.
    fn media_plays_along(&mut self) -> bool {
        let Some(state) = self
            .tabs
            .get(self.active)
            .filter(|tab| tab.shows_media())
            .and_then(|tab| MediaState::of_song(tab.sound_song()))
            .filter(|state| state.enabled)
        else {
            return false;
        };
        let heard = state.heard();
        // The Sync mode always plays the recording, whatever the rows say.
        let recording =
            (heard.recording || self.sync_mode_active()) && self.recording_plays_or_decodes();
        if recording {
            return true;
        }
        if !state.has_video() || !self.video.available() {
            return false;
        }
        let open = !self.video.hidden || self.video.sync.is_some();
        let Some(player) = self.video.player.as_mut() else {
            return false;
        };
        let status = player.status();
        (open && status.error.is_empty()) || (heard.video && status.usable())
    }
}
