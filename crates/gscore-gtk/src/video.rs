//! The YouTube view over the egui Video window (M27, docs/milestones/m27-plan-gtk-video.md phase
//! 4).
//!
//! A `WebKitWebView` is a child of the window's `GtkOverlay`, above the `GtkGLArea` that
//! draws egui. The app asks for it through [`gscore_app::VideoPlayer`]: it is moved and
//! sized to the Video window's picture every frame, and its report (ready, state, time,
//! duration, error, rate) is polled on a GLib timeout only while the picture is shown.
//! While the picture steps aside (a window or a tooltip covers it, or the window was
//! closed) the page stays loaded and playing: the view is parked past the window's left
//! edge, invisible but mapped, because WebKit pauses a web view that is not visible.
//!
//! The page is YouTube's official embedded player (the IFrame Player API), loaded from
//! `http://localhost/` because YouTube refuses embeds without an origin. Nothing is
//! downloaded or re-encoded: YouTube plays the video itself, ads included, and the app
//! drives only play/pause/seek/rate/volume. The page shows "Loading the video…" until
//! the player is ready, and the reason when YouTube refuses or cannot play the video.
//!
//! The view is a GTK overlay above the whole egui drawing, so an egui menu or dialog that
//! opens over the Video window's picture stays behind it (as a browser's video does).
//! Clicking the picture gives YouTube's controls the keyboard; clicking the score returns
//! focus to the GL area, whose click handler takes it (`input.rs`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use webkit6::prelude::*;

use gscore_app::video_page::{BASE, parse_report, valid_video_id, youtube_page};
use gscore_app::{VideoPlayer, VideoStatus};

/// The status poll: ten times a second, as the app's one-way driver corrects drift.
const POLL: Duration = Duration::from_millis(100);

/// The video view, laid over the egui Video window's picture.
#[derive(Debug)]
pub(crate) struct WebKitVideo {
    inner: Rc<RefCell<Inner>>,
    /// The GL area that takes the keyboard back when the video is hidden while focused.
    focus_back: gtk4::GLArea,
    /// The GLib timeout that polls the page while the picture is shown.
    poll: Option<glib::SourceId>,
}

impl WebKitVideo {
    /// A hidden view in the window's overlay; the app shows it when a video is linked.
    pub(crate) fn new(focus_back: &gtk4::GLArea) -> Self {
        let view = webkit6::WebView::new();
        view.set_halign(gtk4::Align::Start);
        view.set_valign(gtk4::Align::Start);
        view.set_focusable(true);
        view.set_visible(false);
        // WebKit draws its last picture at that picture's size, also in a smaller view.
        view.set_overflow(gtk4::Overflow::Hidden);
        // A black page, so there is no white flash while the page loads.
        view.set_background_color(&gtk4::gdk::RGBA::new(0.0, 0.0, 0.0, 1.0));
        if let Some(settings) = WebViewExt::settings(&view) {
            // The app's Play is the user gesture; an autoplay policy would otherwise block
            // the programmatic play after a seek.
            settings.set_media_playback_requires_user_gesture(false);
            settings.set_media_playback_allows_inline(true);
            settings.set_enable_media(true);
            settings.set_hardware_acceleration_policy(webkit6::HardwareAccelerationPolicy::Always);
        }
        let inner = Rc::new(RefCell::new(Inner {
            view: view.clone(),
            loaded: None,
            status: VideoStatus::default(),
            placed: None,
            live: false,
        }));
        // A page that cannot load at all (a missing WebKit network process, disk) is one
        // error the app reports once; the recording keeps playing.
        view.connect_load_failed({
            let inner = Rc::downgrade(&inner);
            move |_view, _event, _uri, error| {
                if let Some(inner) = inner.upgrade() {
                    let mut inner = inner.borrow_mut();
                    if inner.live {
                        inner.status.ready = false;
                        inner.status.error = format!("The video page could not load: {error}");
                    }
                }
                false
            }
        });
        Self {
            inner,
            focus_back: focus_back.clone(),
            poll: None,
        }
    }

    /// Adds the view to the window's `overlay`, allocated exactly where the picture is.
    ///
    /// GTK's size request is only a minimum: an overlay child with a start alignment is
    /// given its natural size, which for a web view can be far larger than the picture
    /// (and does not shrink with it). The overlay's `get-child-position` hands the view
    /// the picture's rectangle itself.
    pub(crate) fn attach(&self, overlay: &gtk4::Overlay) {
        let view = self.widget();
        overlay.add_overlay(&view);
        let inner = Rc::clone(&self.inner);
        overlay.connect_get_child_position(move |_overlay, child| {
            let inner = inner.try_borrow().ok()?;
            if child.upcast_ref::<gtk4::Widget>() != inner.view.upcast_ref::<gtk4::Widget>() {
                return None;
            }
            let place = inner.placed?;
            Some(gtk4::gdk::Rectangle::new(
                place.x,
                place.y,
                place.width,
                place.height,
            ))
        });
    }

    /// The GTK widget the window adds to its overlay.
    fn widget(&self) -> webkit6::WebView {
        self.inner.borrow().view.clone()
    }
}

impl VideoPlayer for WebKitVideo {
    fn available(&self) -> bool {
        true
    }

    fn show(&mut self, id: &str, rect: egui::Rect, zoom: f32) {
        if !valid_video_id(id) {
            self.inner.borrow_mut().status = VideoStatus {
                error: "The video link is not a YouTube video.".to_owned(),
                ..VideoStatus::default()
            };
            return;
        }
        let reload = self.inner.borrow().loaded.as_deref() != Some(id);
        if reload {
            {
                let mut inner = self.inner.borrow_mut();
                inner.loaded = Some(id.to_owned());
                inner.live = true;
                // The last page's report does not describe the new one.
                inner.status = VideoStatus::default();
            }
            let view = self.widget();
            view.load_html(&youtube_page(id), Some(BASE));
        }
        self.place(rect, zoom);
        self.start_poll();
    }

    fn hide(&mut self) {
        self.stop_poll();
        let focused = {
            let mut inner = self.inner.borrow_mut();
            // The page is kept loaded and playing: WebKit treats a web view that is not
            // visible as a hidden page, and YouTube then pauses its sound. The view stays
            // mapped but is moved past the window's left edge, where it cannot be seen.
            park(&mut inner);
            inner.view.has_focus()
        };
        if focused {
            // Closing or hiding the video gives the score (and its shortcuts) the keyboard.
            self.focus_back.grab_focus();
        }
    }

    fn remove(&mut self) {
        self.stop_poll();
        let (view, focused, idle) = {
            let mut inner = self.inner.borrow_mut();
            let focused = inner.view.has_focus();
            // Idempotent: the app calls this every frame while no video is linked.
            if inner.loaded.take().is_none() && !inner.live {
                (inner.view.clone(), focused, true)
            } else {
                // Out of sight as a hidden one: made visible again, a view without a place
                // stands in the window's corner for a frame, with the picture it had.
                park(&mut inner);
                inner.live = false;
                inner.status = VideoStatus::default();
                (inner.view.clone(), focused, false)
            }
        };
        if focused {
            self.focus_back.grab_focus();
        }
        if !idle {
            // After the borrow: a load signal must not find the state already borrowed.
            view.load_uri("about:blank");
        }
    }

    fn seek(&mut self, micros: i64) {
        let seconds = micros.max(0) as f64 / 1e6;
        self.evaluate(&format!(
            "if (typeof guitarscore === 'object') guitarscore.seek({seconds});"
        ));
    }

    fn call(&mut self, name: &str, args: &[f64]) {
        let script = match name {
            "play" => "if (typeof guitarscore === 'object') guitarscore.play();".to_owned(),
            "pause" => "if (typeof guitarscore === 'object') guitarscore.pause();".to_owned(),
            // YouTube rounds a rate it does not offer; the driver corrects the picture.
            "rate" => {
                let rate = args.first().copied().filter(|rate| rate.is_finite());
                let rate = rate.unwrap_or(1.0).clamp(0.25, 2.0);
                format!("if (typeof guitarscore === 'object') guitarscore.rate({rate});")
            }
            // 0 to 100; 0 mutes.
            "volume" => {
                let volume = args.first().copied().filter(|volume| volume.is_finite());
                let volume = volume.unwrap_or(0.0).clamp(0.0, 100.0);
                format!("if (typeof guitarscore === 'object') guitarscore.volume({volume});")
            }
            _ => return,
        };
        self.evaluate(&script);
    }

    fn status(&mut self) -> VideoStatus {
        self.inner.borrow().status.clone()
    }
}

impl WebKitVideo {
    /// Places the view where the Video window's picture is: `rect` in egui points, with
    /// egui's `zoom` turning them into GTK's logical pixels.
    fn place(&mut self, rect: egui::Rect, zoom: f32) {
        self.place_at(placement(rect, zoom));
    }

    /// Places the view at `placement`, showing it.
    fn place_at(&mut self, placement: Placement) {
        let mut inner = self.inner.borrow_mut();
        inner.view.set_visible(true);
        if inner.placed == Some(placement) {
            return;
        }
        inner.placed = Some(placement);
        inner
            .view
            .set_size_request(placement.width, placement.height);
        // The overlay's `get-child-position` places the view; ask it to look again.
        if let Some(parent) = inner.view.parent() {
            parent.queue_allocate();
        }
    }

    /// Runs a command for the page; commands are fire-and-forget and a failure is not a
    /// video error (the page may still be loading, and its own report says why).
    fn evaluate(&self, script: &str) {
        let view = self.inner.borrow().view.clone();
        view.evaluate_javascript(
            script,
            None,
            None,
            gtk4::gio::Cancellable::NONE,
            |_result| {},
        );
    }

    fn start_poll(&mut self) {
        if self.poll.is_some() {
            return;
        }
        poll(&self.inner);
        let inner = Rc::clone(&self.inner);
        self.poll = Some(glib::timeout_add_local(POLL, move || {
            poll(&inner);
            glib::ControlFlow::Continue
        }));
    }

    fn stop_poll(&mut self) {
        if let Some(source) = self.poll.take() {
            source.remove();
        }
    }
}

impl Drop for WebKitVideo {
    fn drop(&mut self) {
        // The timeout holds a clone of the view; without this, a closed window's WebKit
        // process would outlive the app.
        self.stop_poll();
    }
}

/// What the WebKit view keeps between frames (the timeout shares it).
#[derive(Debug)]
struct Inner {
    view: webkit6::WebView,
    /// The video id the page has (a new one loads a new page).
    loaded: Option<String>,
    /// The page's last report.
    status: VideoStatus,
    /// Where the view was last placed, so a still frame does not move it.
    placed: Option<Placement>,
    /// A page is loaded (a failed page's late report must not replace the error).
    live: bool,
}

/// The view's place in the overlay, in GTK's logical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Placement {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

/// egui points to GTK logical pixels: the two differ by egui's interface zoom (GTK's own
/// scale factor is applied by GDK to both, so it does not enter here).
fn placement(rect: egui::Rect, zoom: f32) -> Placement {
    let zoom = if zoom.is_finite() && zoom > 0.0 {
        zoom
    } else {
        1.0
    };
    let pixels = |value: f32| -> i32 {
        if !value.is_finite() {
            return 0;
        }
        (value * zoom).round().clamp(0.0, i32::MAX as f32) as i32
    };
    Placement {
        x: pixels(rect.min.x),
        y: pixels(rect.min.y),
        width: pixels(rect.width()).max(1),
        height: pixels(rect.height()).max(1),
    }
}

/// Moves the view out of sight without unmapping it: the page stays visible to WebKit (and
/// its sound keeps playing) while nothing of it can be seen. A view that is hidden with
/// `set_visible(false)` is a hidden page, and YouTube then pauses the video.
fn park(inner: &mut Inner) {
    let placement = parked(inner.placed);
    if inner.placed == Some(placement) {
        return;
    }
    inner.placed = Some(placement);
    // A view that was never shown still needs to be mapped for its page to run.
    inner.view.set_visible(true);
    inner
        .view
        .set_size_request(placement.width, placement.height);
    if let Some(parent) = inner.view.parent() {
        parent.queue_allocate();
    }
}

/// Where a parked view goes: fully past the window's left edge, at its last size (so the
/// page is not laid out again), or 1×1 before it was ever placed.
fn parked(placed: Option<Placement>) -> Placement {
    let (width, height) = placed.map_or((1, 1), |place| (place.width.max(1), place.height.max(1)));
    Placement {
        x: -(width.saturating_add(8)),
        y: 0,
        width,
        height,
    }
}

/// Asks the page for its report and keeps it.
fn poll(inner: &Rc<RefCell<Inner>>) {
    let view = inner.borrow().view.clone();
    let inner = Rc::clone(inner);
    view.evaluate_javascript(
        "typeof guitarscore === 'object' ? guitarscore.report() : ''",
        None,
        None,
        gtk4::gio::Cancellable::NONE,
        move |result| {
            let value = match result {
                Ok(value) => value,
                Err(error) => {
                    let mut inner = inner.borrow_mut();
                    if inner.live && inner.status.error.is_empty() {
                        inner.status.ready = false;
                        inner.status.error = format!("The video player failed: {error}");
                    }
                    return;
                }
            };
            if let Some(status) = parse_report(&value.to_str()) {
                inner.borrow_mut().status = status;
            }
        },
    );
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    #[test]
    fn egui_points_become_gtk_logical_pixels() {
        let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.5), egui::vec2(480.0, 270.0));
        assert_eq!(
            placement(rect, 1.0),
            Placement {
                x: 10,
                y: 21,
                width: 480,
                height: 270
            }
        );
        // Interface zoom scales the picture with the interface.
        assert_eq!(
            placement(rect, 1.25),
            Placement {
                x: 13,
                y: 26,
                width: 600,
                height: 338
            }
        );
        // A hostile zoom or rectangle never makes a negative or zero-sized widget.
        assert_eq!(
            placement(
                egui::Rect::from_min_size(egui::pos2(-5.0, 0.0), egui::vec2(0.0, 0.0)),
                f32::NAN
            ),
            Placement {
                x: 0,
                y: 0,
                width: 1,
                height: 1
            }
        );
    }

    #[test]
    fn a_parked_view_is_off_the_window_and_keeps_its_size() {
        let placed = Placement {
            x: 10,
            y: 20,
            width: 480,
            height: 270,
        };
        let parked_place = parked(Some(placed));
        assert_eq!(parked_place.width, 480);
        assert_eq!(parked_place.height, 270, "the page is not laid out again");
        assert!(
            parked_place.x.saturating_add(480) <= 0,
            "not fully left of the window: {parked_place:?}"
        );
        // Parking again does not move it further.
        assert_eq!(parked(Some(parked_place)), parked_place);
        // Before the picture was ever placed there is still somewhere to go.
        let never = parked(None);
        assert!(never.x < 0 && never.width >= 1 && never.height >= 1);
    }
}
