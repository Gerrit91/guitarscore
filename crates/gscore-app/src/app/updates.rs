//! The update check in the app: at the first start the user is asked whether the app may
//! look for a new version once a day; Help › Check for updates asks GitHub at once. A
//! newer release is shown with its notes, a link to the release page and - for a copy the
//! app may replace - "Download and replace". Nothing is downloaded before that click, and
//! the new version starts only when the user chooses to restart.
//!
//! Only the desktop binary checks on its own (`enable_automatic_update_check`): tests,
//! examples and the snapshot tool never contact anyone unless told to, and the browser
//! always serves the latest build, so it only asks when the user does (Help › Check for
//! updates). The browser keeps its service-worker update and never installs a version.

use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use egui::RichText;

use super::GuitarScoreApp;
use super::alert::{AlertIcon, Answer, Reply, WIDE, alert, alert_with_width};
use crate::update::{self, Release};

#[cfg(not(target_arch = "wasm32"))]
mod install;
mod notes;
#[cfg(not(target_arch = "wasm32"))]
use self::install::{Health, Install, Offer, Relaunch};

/// What the status bar says while a check the user asked for runs (not a result: those go
/// to the notifications).
const CHECKING: &str = "Checking for updates…";

/// The update check's state while the app runs.
#[derive(Debug, Default)]
pub(super) struct Updates {
    /// Whether the app may ask at the first start and check once a day on its own.
    automatic: bool,
    /// The first-start question was answered or dismissed in this run.
    asked: bool,
    /// The check that is running, if any.
    running: Option<Running>,
    /// A newer release to tell the user about (its window is shown).
    found: Option<Release>,
    /// A newer release the daily check found: a message behind the bell tells about it,
    /// and its button shows the window.
    waiting: Option<Release>,
    /// This build's version (another one in tests, so snapshots do not follow the commit).
    current: Current,
    /// A newer release given by a test instead of GitHub.
    #[cfg(test)]
    pub(super) fake_answer: Option<Result<String, String>>,
    /// What can be installed from the offered release, and where it would go.
    #[cfg(not(target_arch = "wasm32"))]
    offer: Option<Offer>,
    /// The download, unpack or preflight in progress, or its result.
    #[cfg(not(target_arch = "wasm32"))]
    install: Install,
    /// The first start of a new build, waiting to be confirmed healthy.
    #[cfg(not(target_arch = "wasm32"))]
    health: Option<Health>,
    /// An installed update waiting for the window to close.
    #[cfg(not(target_arch = "wasm32"))]
    relaunch: Option<Relaunch>,
    /// The helper's stdin on Windows, held open until this process exits (dropping it
    /// would let the helper run while the app is still using its files).
    #[cfg(not(target_arch = "wasm32"))]
    #[allow(dead_code)]
    helper: Option<(std::process::ChildStdin, gscore_update::Hold)>,
}

/// The version the update check compares with GitHub's latest release: this build's, or
/// an older one the update test names ([`update::test_version`]).
#[derive(Debug)]
struct Current {
    version: String,
    /// Whether it came from the update test's variable (the window says so).
    test: bool,
}

impl Current {
    #[cfg(test)]
    fn of(version: &str) -> Self {
        Current {
            version: version.to_owned(),
            test: false,
        }
    }

    /// As the update window names it.
    fn shown(&self) -> String {
        if self.test {
            format!("{} (update test)", self.version)
        } else {
            self.version.clone()
        }
    }
}

impl Default for Current {
    fn default() -> Self {
        match update::test_version() {
            Some(version) => Current {
                version,
                test: true,
            },
            None => Current {
                version: gscore_version::VERSION.to_owned(),
                test: false,
            },
        }
    }
}

/// A check on its own thread.
#[derive(Debug)]
struct Running {
    answer: Receiver<Result<String, String>>,
    /// Whether the user asked for it (then "up to date" and errors are shown too).
    manual: bool,
    /// How this copy is installed, worked out by the check's thread when it found a newer
    /// release (write test and helper start included, so the UI never waits for them).
    /// Sent before the answer.
    #[cfg(not(target_arch = "wasm32"))]
    layout: Option<Receiver<gscore_update::Layout>>,
}

impl GuitarScoreApp {
    /// Lets the app ask the user, at the first start, whether to check for updates, and
    /// check once a day after a yes. The desktop binary calls this.
    pub fn enable_automatic_update_check(&mut self) {
        self.updates.automatic = true;
    }

    /// Whether the first-start question about updates is still to be answered in this run
    /// (other first-start questions wait for it; the desktop menu's).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn update_question_pending(&self) -> bool {
        self.updates.automatic && self.settings.check_for_updates.is_none() && !self.updates.asked
    }

    /// Whether an update check is running.
    pub(super) fn checking_for_updates(&self) -> bool {
        self.updates.running.is_some()
    }

    /// Asks GitHub for the latest release now (Help › Check for updates).
    pub(super) fn check_for_updates(&mut self, ctx: &egui::Context) {
        // An update already downloading or ready: show it where it is.
        #[cfg(not(target_arch = "wasm32"))]
        if self.install_busy() {
            self.inbox.open = true;
            return;
        }
        self.status = Some(CHECKING.to_owned());
        self.start_update_check(ctx, true);
    }

    fn start_update_check(&mut self, ctx: &egui::Context, manual: bool) {
        if self.updates.running.is_some() {
            return;
        }
        let (sender, answer) = sync_channel(1);
        #[cfg(test)]
        if let Some(fake) = self.updates.fake_answer.clone() {
            let _ = sender.send(fake);
            self.updates.running = Some(Running {
                answer,
                manual,
                #[cfg(not(target_arch = "wasm32"))]
                layout: None,
            });
            return;
        }
        let repaint = ctx.clone();
        // The browser asks through its page's `fetch`, awaited on the UI thread's event
        // loop; the desktop on a thread of its own, so the request never blocks a frame.
        #[cfg(target_arch = "wasm32")]
        {
            wasm_bindgen_futures::spawn_local(async move {
                let answer = update::fetch_latest_web().await;
                // A send fails only once the app is gone; nobody is left to tell.
                let _ = sender.try_send(answer);
                repaint.request_repaint();
            });
            self.updates.running = Some(Running { answer, manual });
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let pre_releases = self.settings.update_pre_releases;
            let current = self.updates.current.version.clone();
            let (layout_sender, layout) = sync_channel(1);
            let spawned = std::thread::Builder::new()
                .name("update-check".to_owned())
                .spawn(move || {
                    let answer = update::fetch_latest(pre_releases);
                    // Only for a newer release: how this copy is installed, whether its
                    // folders can be written and (Windows) whether its helper starts.
                    if let Ok(json) = &answer
                        && let Ok(Some(_)) = update::newer_release(json, &current)
                    {
                        let layout = gscore_update::confirm_helper(
                            gscore_update::confirm_writable(gscore_update::detect_current(
                                gscore_version::RELEASE,
                                &gscore_update::RealProbe,
                            )),
                        );
                        let _ = layout_sender.send(layout);
                    }
                    // A send fails only once the app is gone; nobody is left to tell.
                    let _ = sender.send(answer);
                    repaint.request_repaint();
                });
            match spawned {
                Ok(_) => {
                    self.updates.running = Some(Running {
                        answer,
                        manual,
                        layout: Some(layout),
                    });
                }
                Err(error) if manual => {
                    self.notice = Some(format!("Could not check for updates: {error}"));
                }
                Err(_) => {}
            }
        }
    }

    /// Once a frame: the first-start question, the automatic check, the answer of a running
    /// check, a download in progress, and the window about a newer release.
    pub(super) fn show_updates(&mut self, ctx: &egui::Context) {
        self.receive_update_answer();
        #[cfg(not(target_arch = "wasm32"))]
        self.poll_install();
        // Questions about the user's work (unsaved changes, crash recovery) go first.
        let busy = self.dialog.is_some() || !self.recoverable.is_empty();
        if self.updates.automatic && !busy {
            match self.settings.check_for_updates {
                None if !self.updates.asked => self.ask_about_updates(ctx),
                // Right after a yes, and again once a day while the app stays open: the
                // time of the last check is stored when one starts.
                Some(true) if self.updates.running.is_none() => {
                    let now = update::now_seconds();
                    if update::check_due(self.settings.update_checked_at, now) {
                        self.settings.update_checked_at = Some(now);
                        self.start_update_check(ctx, false);
                    }
                }
                _ => {}
            }
        }
        if !busy && self.updates.found.is_some() {
            self.show_new_release(ctx);
        }
    }

    /// Takes the running check's answer, if it has come.
    fn receive_update_answer(&mut self) {
        let Some(running) = &self.updates.running else {
            return;
        };
        let manual = running.manual;
        #[cfg(not(target_arch = "wasm32"))]
        let layout = running
            .layout
            .as_ref()
            .and_then(|layout| layout.try_recv().ok());
        let answer = match running.answer.try_recv() {
            Ok(answer) => answer,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("the check stopped unexpectedly".to_owned()),
        };
        self.updates.running = None;
        // The progress line makes way for the answer (a notification or a notice).
        if manual && self.status.as_deref() == Some(CHECKING) {
            self.status = None;
        }
        let current = self.updates.current.version.clone();
        match answer.and_then(|json| update::newer_release(&json, &current)) {
            Ok(Some(release)) => {
                #[cfg(not(target_arch = "wasm32"))]
                self.prepare_offer(&release, layout);
                let skipped = self.settings.skipped_update.as_deref() == Some(&release.tag);
                if manual {
                    self.updates.found = Some(release);
                } else if !skipped {
                    // Found on its own: the bell tells, without a window over the work.
                    self.inform_with(
                        format!("{} is available.", release.title),
                        super::messages::MessageAction::ShowUpdate,
                    );
                    self.updates.waiting = Some(release);
                }
            }
            Ok(None) if manual => {
                // The user asked, so the answer belongs in the notifications (the bell),
                // not in the status bar, which is only a passing confirmation.
                self.inform(format!("GuitarScore {current} is the latest version"));
            }
            Err(error) if manual => {
                self.notice = Some(format!("Could not check for updates: {error}"));
            }
            // An automatic check stays quiet: being offline is normal.
            Ok(None) | Err(_) => {}
        }
    }

    /// Shows the window about the release the daily check found (a message's button).
    pub(super) fn show_waiting_update(&mut self) {
        if let Some(release) = self.updates.waiting.take() {
            self.updates.found = Some(release);
        }
    }

    /// The first-start question.
    fn ask_about_updates(&mut self, ctx: &egui::Context) {
        let reply = alert(
            ctx,
            "Updates",
            AlertIcon::Update,
            "Check for updates automatically?",
            |ui| {
                ui.label(
                    "Once a day, GuitarScore can ask GitHub whether a newer version is out. \
                     Nothing about you or your songs is sent.",
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "You can change this in Settings › Editor. Help › Check for updates \
                         always works.",
                    )
                    .weak(),
                );
            },
            &[
                Answer {
                    text: "Don't check",
                    main: false,
                },
                Answer {
                    text: "Check daily",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Open => return,
            Reply::Answer(index) => {
                self.settings.check_for_updates = Some(index == 1);
                self.save_settings();
            }
            // Dismissed: asked again at the next start.
            Reply::Closed => {}
        }
        self.updates.asked = true;
    }

    /// The window about a newer release: its notes, the facts of the download, and what
    /// happens on each answer.
    fn show_new_release(&mut self, ctx: &egui::Context) {
        // A download in the background (or waiting for its restart) is in the notifications;
        // no window covers the work meanwhile.
        #[cfg(not(target_arch = "wasm32"))]
        if self.install_busy() {
            return;
        }
        let Some(release) = self.updates.found.clone() else {
            return;
        };
        let current = self.updates.current.shown();
        #[cfg(not(target_arch = "wasm32"))]
        let (installable, facts) = self.install_facts();
        #[cfg(target_arch = "wasm32")]
        let (installable, facts) = (false, None::<String>);
        let refusal: Option<String> = {
            #[cfg(not(target_arch = "wasm32"))]
            {
                self.updates
                    .offer
                    .as_ref()
                    .and_then(|offer| offer.layout.refusal())
            }
            #[cfg(target_arch = "wasm32")]
            {
                None
            }
        };
        // Turning installs off for good lives in Settings › Editor, not here: a button
        // beside "Skip this version" read as skipping or as silencing the check.
        let mut answers = vec![Answer {
            text: "Skip this version",
            main: false,
        }];
        if installable {
            answers.push(Answer {
                text: "Open release page",
                main: false,
            });
            answers.push(Answer {
                text: "Download and replace",
                main: true,
            });
        } else {
            answers.push(Answer {
                text: "Open release page",
                main: true,
            });
        }
        let reply = alert_with_width(
            ctx,
            WIDE,
            "Update available",
            AlertIcon::Update,
            &format!("{} is available", release.title),
            |ui| {
                ui.label(format!("You have {current}."));
                if let Some(refusal) = &refusal {
                    ui.add_space(4.0);
                    ui.label(RichText::new(refusal).weak());
                } else if let Some(facts) = &facts {
                    ui.add_space(4.0);
                    ui.label(RichText::new(facts).weak());
                }
                ui.add_space(6.0);
                if !release.notes.is_empty() {
                    release_notes(ui, &release.notes);
                }
            },
            &answers,
        );
        match reply {
            Reply::Open => return,
            Reply::Answer(0) => {
                self.settings.skipped_update = Some(release.tag);
                self.save_settings();
            }
            #[cfg(not(target_arch = "wasm32"))]
            Reply::Answer(2) if installable => {
                self.start_install(ctx);
                return;
            }
            Reply::Answer(_) => ctx.open_url(egui::OpenUrl::new_tab(release.url)),
            Reply::Closed => {}
        }
        self.updates.found = None;
    }
}

/// The notes in a framed, darker box that scrolls when they are long, with a scroll bar
/// that stays visible (the app's floating bars show only on hover, so a cut-off list did
/// not look scrollable).
fn release_notes(ui: &mut egui::Ui, text: &str) {
    let tokens = super::style::tokens(ui);
    egui::Frame::new()
        .fill(tokens.chrome)
        .stroke(egui::Stroke::new(1.0, tokens.line))
        .corner_radius(4.0)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .auto_shrink([false, true])
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                .show(ui, |ui| notes::show(ui, text));
        });
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    const PAGE: &str = "https://github.com/Gerrit91/guitarscore/releases/tag/v99.0.0";

    fn answer(tag: &str) -> Result<String, String> {
        Ok(serde_json::json!({
            "tag_name": tag,
            "name": format!("GuitarScore {tag}"),
            "html_url": PAGE,
            "body": "Notes",
            "assets": [],
        })
        .to_string())
    }

    /// Runs the frame logic without drawing until the fake answer is taken.
    fn checked(app: &mut GuitarScoreApp, manual: bool) {
        let ctx = egui::Context::default();
        app.start_update_check(&ctx, manual);
        app.receive_update_answer();
        assert!(app.updates.running.is_none());
    }

    fn app_answering(fake: Result<String, String>) -> GuitarScoreApp {
        let mut app = GuitarScoreApp::new(&egui::Context::default(), None);
        app.updates.fake_answer = Some(fake);
        app
    }

    #[test]
    fn an_update_test_says_so_beside_the_version() {
        let current = Current {
            version: "v0.5.1".to_owned(),
            test: true,
        };
        assert_eq!(current.shown(), "v0.5.1 (update test)");
        assert_eq!(Current::of("v0.5.2").shown(), "v0.5.2");
    }

    fn release(tag: &str) -> Release {
        Release {
            tag: tag.to_owned(),
            title: format!("GuitarScore {tag}"),
            url: PAGE.to_owned(),
            notes: "Notes".to_owned(),
            assets: Vec::new(),
        }
    }

    #[test]
    fn a_newer_release_is_shown() {
        // Found by the daily check: the bell tells, the window waits for its button.
        let mut app = app_answering(answer("v99.0.0"));
        checked(&mut app, false);
        assert!(app.updates.found.is_none());
        assert!(!app.inbox.open, "information does not open the list");
        assert_eq!(app.notice(), Some("GuitarScore v99.0.0 is available."));
        app.show_waiting_update();
        let found = app.updates.found.clone().unwrap();
        assert_eq!(found.tag, "v99.0.0");
        // Asked for: the window at once.
        let mut app = app_answering(answer("v99.0.0"));
        checked(&mut app, true);
        assert!(app.updates.found.is_some());
    }

    #[test]
    fn a_skipped_release_is_offered_again_only_when_asked_for() {
        let mut app = app_answering(answer("v99.0.0"));
        app.settings.skipped_update = Some("v99.0.0".to_owned());
        checked(&mut app, false);
        assert!(app.updates.found.is_none());
        checked(&mut app, true);
        assert!(app.updates.found.is_some());
    }

    #[test]
    fn an_up_to_date_build_says_so_in_the_notifications_when_asked() {
        let mut app = app_answering(answer("v0.0.1"));
        checked(&mut app, false);
        assert_eq!((app.status.clone(), app.notice.clone()), (None, None));
        assert_eq!(app.inbox.messages().count(), 0);
        checked(&mut app, true);
        assert!(
            app.notice()
                .is_some_and(|text| text.contains("is the latest version")),
            "the answer is a notification, not the status bar"
        );
        assert_eq!(app.status, None, "no transient status for an answer");
        assert!(app.updates.found.is_none());
    }

    #[test]
    fn failures_are_quiet_unless_asked_for() {
        let mut app = app_answering(Err("GitHub could not be reached (offline)".to_owned()));
        checked(&mut app, false);
        assert_eq!(app.notice, None);
        checked(&mut app, true);
        assert_eq!(
            app.notice.as_deref(),
            Some("Could not check for updates: GitHub could not be reached (offline)")
        );
        // A broken answer is an error too, not a panic.
        let mut app = app_answering(Ok("{\"tag_name\": [".to_owned()));
        checked(&mut app, true);
        assert!(
            app.notice
                .unwrap()
                .starts_with("Could not check for updates")
        );
    }

    #[test]
    fn a_second_click_does_not_start_another_check() {
        let mut app = app_answering(answer("v0.0.1"));
        let ctx = egui::Context::default();
        app.start_update_check(&ctx, true);
        assert!(app.updates.running.is_some());
        // The menu item is disabled while it runs; a second call (a double click before
        // the frame) must still not start a second check.
        app.check_for_updates(&ctx);
        assert!(app.updates.running.is_some());
        assert_eq!(
            app.status.as_deref(),
            Some(CHECKING),
            "it says it is checking"
        );
        app.receive_update_answer();
        assert!(app.updates.running.is_none());
        assert_eq!(
            app.status, None,
            "the progress line makes way for the answer"
        );
        assert_eq!(
            app.inbox.messages().count(),
            1,
            "one answer for one check, not two"
        );
    }

    #[test]
    fn without_permission_nothing_is_asked_or_checked() {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::new(&ctx, None);
        app.updates.fake_answer = Some(answer("v99.0.0"));
        app.show_updates(&ctx);
        assert!(app.updates.running.is_none(), "not enabled: no check");
        assert!(!app.updates.asked);
    }

    #[test]
    fn the_new_release_window_matches_its_snapshot() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.updates.current = Current::of("v0.2.0");
                app.updates.found = Some(Release {
                    tag: "v0.3.0".to_owned(),
                    title: "GuitarScore 0.3.0".to_owned(),
                    url: PAGE.to_owned(),
                    notes: "## What's new\n- Tones for every instrument\n- Faster \
                            opening of large files\n- Fixes for GP5 import\n\n**Full \
                            Changelog**: v0.2.0...v0.3.0"
                        .to_owned(),
                    assets: Vec::new(),
                });
                app
            });
        harness.run();
        harness.snapshot("update_available");
        harness.get_by_label("Skip this version").click();
        harness.run();
        let app = harness.state();
        assert!(app.updates.found.is_none());
        assert_eq!(app.settings.skipped_update.as_deref(), Some("v0.3.0"));
    }

    #[test]
    fn the_release_page_button_asks_for_the_release_page() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.updates.found = Some(release("v0.3.0"));
                app
            });
        harness.run();
        harness.get_by_label("Open release page").click();
        // One frame handles the click and asks egui to open the URL. The integration opens
        // it only when eframe's `links` feature is on (`cargo xtask layers` checks that).
        harness.step();
        let opened: Vec<&str> = harness
            .output()
            .platform_output
            .commands
            .iter()
            .filter_map(|command| match command {
                egui::OutputCommand::OpenUrl(open) => Some(open.url.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(opened, [PAGE]);
        assert!(harness.state().updates.found.is_none(), "the window closes");
    }

    #[test]
    fn the_offer_has_no_never_install_button() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.updates.found = Some(release("v0.3.0"));
                app
            });
        harness.run();
        assert!(harness.query_by_label("Never install").is_none());
        harness.get_by_label("Skip this version");
        harness.get_by_label("Open release page");
        assert!(harness.state().settings.install_updates);
    }

    #[test]
    fn a_replaceable_copy_is_offered_download_and_replace() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let asset = gscore_update::ReleaseAsset {
            name: "guitarscore-v9-x86_64-unknown-linux-gnu.zip".to_owned(),
            url: format!(
                "{}v9/guitarscore-v9-x86_64-unknown-linux-gnu.zip",
                update::DOWNLOAD_PREFIX
            ),
            size: 2048,
        };
        let checksums = gscore_update::ReleaseAsset {
            name: "SHA256SUMS".to_owned(),
            url: format!("{}v9/SHA256SUMS", update::DOWNLOAD_PREFIX),
            size: 100,
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                app.updates.found = Some(release("v9.0.0"));
                app.updates.offer = Some(Offer {
                    layout: gscore_update::Layout::Directory {
                        root: std::path::PathBuf::from("/home/me/guitarscore"),
                        kind: gscore_update::DirectoryKind::LinuxTarball,
                    },
                    asset: Some(asset),
                    checksums: Some(checksums),
                });
                app
            });
        harness.run();
        harness.get_by_label("Download and replace");
        harness.get_by_label("Skip this version");
        harness.get_by_label("Open release page");
    }

    #[test]
    fn a_yes_to_the_question_checks_at_once() {
        let ctx = egui::Context::default();
        let mut app = app_answering(answer("v99.0.0"));
        app.enable_automatic_update_check();
        // As after "Check daily" was clicked in this run.
        app.updates.asked = true;
        app.settings.check_for_updates = Some(true);
        app.show_updates(&ctx);
        assert!(app.updates.running.is_some());
    }

    #[test]
    fn the_daily_check_runs_once_when_due() {
        let ctx = egui::Context::default();
        let mut app = app_answering(answer("v99.0.0"));
        app.enable_automatic_update_check();
        app.settings.check_for_updates = Some(true);
        app.settings.update_checked_at = Some(update::now_seconds());
        app.show_updates(&ctx);
        assert!(app.updates.running.is_none(), "checked less than a day ago");

        let mut app = app_answering(answer("v99.0.0"));
        app.enable_automatic_update_check();
        app.settings.check_for_updates = Some(true);
        app.show_updates(&ctx);
        assert!(app.updates.running.is_some(), "never checked: due");
        assert!(app.settings.update_checked_at.is_some());
        app.updates.running = None;
        app.show_updates(&ctx);
        assert!(app.updates.running.is_none(), "not again within the day");
        // The app stays open for a day: it checks again.
        app.settings.update_checked_at =
            Some(update::now_seconds().saturating_sub(update::CHECK_EVERY_SECONDS));
        app.show_updates(&ctx);
        assert!(
            app.updates.running.is_some(),
            "a day later, while still open"
        );
    }

    #[test]
    fn only_a_writable_copy_offers_download_and_replace() {
        let mut app = GuitarScoreApp::new(&egui::Context::default(), None);
        let asset = gscore_update::ReleaseAsset {
            name: "guitarscore-v9-x86_64-unknown-linux-gnu.zip".to_owned(),
            url: format!(
                "{}v9/guitarscore-v9-x86_64-unknown-linux-gnu.zip",
                update::DOWNLOAD_PREFIX
            ),
            size: 1024,
        };
        let checksums = gscore_update::ReleaseAsset {
            name: "SHA256SUMS".to_owned(),
            url: format!("{}v9/SHA256SUMS", update::DOWNLOAD_PREFIX),
            size: 100,
        };
        app.updates.offer = Some(Offer {
            layout: gscore_update::Layout::Directory {
                root: std::path::PathBuf::from("/home/me/guitarscore"),
                kind: gscore_update::DirectoryKind::LinuxTarball,
            },
            asset: Some(asset),
            checksums: Some(checksums),
        });
        assert!(app.install_facts().0);
        app.settings.install_updates = false;
        assert!(!app.install_facts().0);
        // A package-managed copy is refused whatever the setting says.
        app.settings.install_updates = true;
        app.updates.offer = Some(Offer {
            layout: gscore_update::Layout::PackageManaged {
                what: "Snap".to_owned(),
            },
            asset: None,
            checksums: None,
        });
        assert!(!app.install_facts().0);
    }

    #[test]
    fn an_installed_update_can_be_abandoned_before_restart() {
        let mut app = GuitarScoreApp::new(&egui::Context::default(), None);
        app.updates.relaunch = Some(Relaunch {
            prepared: gscore_update::Prepared {
                journal: std::path::PathBuf::from("/tmp/does-not-exist.json"),
                entry: std::path::PathBuf::from("/tmp/guitarscore"),
                sha256: "a".repeat(64),
                hold: gscore_update::Hold::default(),
            },
        });
        app.cancel_pending_update();
        assert!(app.updates.relaunch.is_none());
    }
    #[test]
    fn github_alerts_in_the_notes_match_their_snapshot() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(480.0, 540.0))
            .wgpu()
            .build_ui(|ui| {
                if ui.ctx().cumulative_pass_nr() == 0 {
                    // The bold face is there from the next frame on.
                    crate::fonts::install(ui.ctx());
                    super::super::style::install(ui.ctx());
                    ui.ctx().request_repaint();
                    return;
                }
                notes::show(
                    ui,
                    "## What's new\n- Colors for all tracks\n\n\
                     > [!NOTE]\n> The **first** start takes longer.\n\n\
                     > [!TIP]\n> Press `F1` for the shortcuts.\n\n\
                     > [!IMPORTANT]\n> Songs are saved in a new format:\n>\n\
                     > - older versions cannot open them\n> - Guitar Pro can\n\n\
                     > [!WARNING]\n> Back up your songs before you update to this version, \
                     because the first save changes the file for good.\n\n\
                     > [!CAUTION]\n> See https://github.com/x/y/issues/1 first.\n\n\
                     Text after it.\n\n> An ordinary quote.",
                );
            });
        harness.run();
        harness.get_by_label("Warning");
        assert!(harness.query_by_label_contains("[!").is_none());
        harness.snapshot("release_note_alerts");
    }

    #[test]
    fn release_notes_are_drawn_from_their_markdown() {
        use egui_kittest::kittest::Queryable as _;

        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(1000.0, 700.0))
            .wgpu()
            .build_eframe(|cc| {
                let mut app = GuitarScoreApp::new(&cc.egui_ctx, None);
                let mut found = release("v0.3.0");
                found.notes = "## What's new\n- Saves keep `.bak` files\n- Fix by someone in \
                               https://github.com/x/y/pull/58\n\n**Full \
                               Changelog**: [v0.2.0...v0.3.0](https://github.com/x/y/compare)"
                    .to_owned();
                app.updates.found = Some(found);
                app
            });
        harness.run();
        // The heading without its marks, inline code without backticks, the link as a link.
        harness.get_by_label("What's new");
        harness.get_by_label(".bak");
        harness.get_by_label("Full Changelog");
        harness.get_by_role_and_label(egui::accesskit::Role::Link, "v0.2.0...v0.3.0");
        // A bare address, as GitHub's generated notes name a pull request, is a link too.
        harness.get_by_role_and_label(
            egui::accesskit::Role::Link,
            "https://github.com/x/y/pull/58",
        );
        assert!(harness.query_by_label_contains("**").is_none());
        assert!(harness.query_by_label_contains("](").is_none());
    }
}
