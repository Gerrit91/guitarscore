//! The video player a window backend installs (M27), and what it reports.
//!
//! The app owns the clock: the recording's time (plus the video's one offset) says where
//! the video goes, and the video never moves the score (`media_video`). The player is only
//! the picture and its sound:
//!
//! - the browser's YouTube iframe (`web/youtube.js`);
//! - the Linux GTK host's WebKitGTK view (`gscore-gtk`), laid over the egui Video window.
//!
//! A backend without a web view installs none: the Video window says the video needs one
//! and the recording or the song's tracks are heard instead, never silence.

use egui::Rect;

/// What the video player last reported.
#[derive(Debug, Clone, PartialEq)]
pub struct VideoStatus {
    /// The player has loaded and answers; not the same as the video playing.
    pub ready: bool,
    /// The state the player names: `"playing"`, `"paused"`, `"buffering"`, `"unstarted"`,
    /// `"cued"`, `"ended"`, or `"loading"` before the player exists.
    pub state: String,
    /// The video's position, in microseconds.
    pub micros: i64,
    /// The video's length, in microseconds (`0` while unknown).
    pub duration_micros: i64,
    /// Why the video does not play (removed, embedding refused, no network), or empty.
    pub error: String,
    /// The video's title, once YouTube reports it (empty until then).
    pub title: String,
    /// The rate the player actually plays at (YouTube rounds one it does not offer).
    pub rate: f64,
}

impl Default for VideoStatus {
    fn default() -> Self {
        Self {
            ready: false,
            state: "loading".to_owned(),
            micros: 0,
            duration_micros: 0,
            error: String::new(),
            title: String::new(),
            rate: 1.0,
        }
    }
}

impl VideoStatus {
    /// Whether the player says the video is playing.
    pub fn playing(&self) -> bool {
        self.state == "playing"
    }

    /// Whether the player loaded and has no error: the video is usable.
    pub fn usable(&self) -> bool {
        self.ready && self.error.is_empty()
    }
}

/// A web view that shows one linked YouTube video, owned by the window backend.
///
/// Every method is called on the UI thread, once a frame while the Video window is shown.
/// The player may start loading in [`VideoPlayer::show`] and answer
/// [`VideoPlayer::status`] with `ready: false` until it is.
pub trait VideoPlayer: std::fmt::Debug {
    /// Whether this host can show a video at all. False makes the Video window say which
    /// web view is missing instead of drawing a black rectangle.
    fn available(&self) -> bool;

    /// The window's physical pixels per egui point (native scale times the interface
    /// zoom). A host whose native view is placed in physical pixels (the Windows/macOS
    /// system web view) needs it; the GTK and browser hosts keep their own logical scaling
    /// and ignore it.
    fn set_pixels_per_point(&mut self, _pixels_per_point: f32) {}

    /// Shows video `id` where the Video window's picture is: `rect` in egui points, with
    /// `zoom` egui's zoom factor, which turns points into the widget's logical pixels. A
    /// new id loads a new page; the same id only moves the picture.
    fn show(&mut self, id: &str, rect: Rect, zoom: f32);

    /// Hides the picture (the window was closed, or another song is active). The page is
    /// kept loaded and playing: the video may keep playing for its sound, and the app still
    /// hears it when it is the chosen source. A host must not pause or unload the page here.
    fn hide(&mut self);

    /// Takes the video away entirely (the song no longer links one): stop and unload it.
    fn remove(&mut self);

    /// Moves the video to `micros` into it.
    fn seek(&mut self, micros: i64);

    /// Sends a command the one-way driver asks for: `play`, `pause`, `rate` (one argument)
    /// or `volume` (0 to 100, one argument). Unknown names are ignored, so a newer app and
    /// an older host still work together; the values are fire-and-forget.
    fn call(&mut self, name: &str, args: &[f64]);

    /// The last report the player received. Polling happens while the picture is shown
    /// (see [`VideoPlayer::show`]), so this is cheap and never blocks.
    fn status(&mut self) -> VideoStatus;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fresh_report_is_loading_not_an_error() {
        let status = VideoStatus::default();
        assert!(!status.ready);
        assert!(!status.usable());
        assert!(!status.playing());
        assert_eq!(status.state, "loading");
        assert_eq!(status.rate, 1.0);
        assert!(status.error.is_empty());
    }

    #[test]
    fn a_player_error_makes_the_video_unusable_even_when_ready() {
        let status = VideoStatus {
            ready: true,
            state: "paused".to_owned(),
            error: "the video is not there (removed or private)".to_owned(),
            ..VideoStatus::default()
        };
        assert!(!status.usable(), "the recording must be heard instead");
        assert!(!status.playing());
        let playing = VideoStatus {
            ready: true,
            state: "playing".to_owned(),
            ..VideoStatus::default()
        };
        assert!(playing.usable());
        assert!(playing.playing());
    }
}
