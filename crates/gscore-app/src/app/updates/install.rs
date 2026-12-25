//! Installing the update the check offered: the download in the background (its progress
//! in the notifications), the ready and failure notifications, the restart, and the
//! probation confirmation. Kept apart from the check itself.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use super::super::GuitarScoreApp;
use crate::update::Release;

/// How long quitting waits for a download that was told to stop to remove its files.
#[cfg(not(target_arch = "wasm32"))]
const STOP_WAIT: std::time::Duration = std::time::Duration::from_secs(3);

/// How long the new build must stay up before its first start counts as healthy.
const HEALTH_SECONDS: u64 = 5;

use super::super::messages::{Activity, MessageAction};

/// The release asset that fits this copy, and the checksum file that verifies it.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone)]
pub(super) struct Offer {
    pub(super) layout: gscore_update::Layout,
    pub(super) asset: Option<gscore_update::ReleaseAsset>,
    pub(super) checksums: Option<gscore_update::ReleaseAsset>,
}

/// The download in progress, or what it left.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Default)]
pub(super) enum Install {
    /// Nothing is being installed.
    #[default]
    Idle,
    /// Downloading, verifying, unpacking or preflighting.
    Working {
        events: Receiver<InstallEvent>,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        phase: ProgressLine,
        /// The release's title, for the notifications.
        title: String,
        /// The download's size in bytes, from the release (0: unknown).
        total: u64,
    },
    /// Ready to swap on restart.
    Ready { prepared: gscore_update::Prepared },
}

/// The download's progress, kept between frames.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq)]
pub(super) struct ProgressLine {
    text: String,
    /// Done so far (0..=1) while bytes arrive; `None` for the steps that cannot say.
    fraction: Option<f32>,
}

#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(super) enum InstallEvent {
    Progress(gscore_update::Progress),
    Done(Result<gscore_update::Prepared, String>),
}

/// The probation start of a new build.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(super) struct Health {
    journal: std::path::PathBuf,
    /// Kept until the build is confirmed ([`gscore_update::Recovery::Probation`]).
    _hold: gscore_update::Hold,
    since: crate::Instant,
}

/// An installed update, waiting for the app to close.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug)]
pub(super) struct Relaunch {
    pub(super) prepared: gscore_update::Prepared,
}

impl GuitarScoreApp {
    /// Whether this copy can install the offered release, and what the window should say.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn install_facts(&self) -> (bool, Option<String>) {
        let Some(offer) = &self.updates.offer else {
            return (false, None);
        };
        if !self.settings.install_updates {
            return (
                false,
                Some(
                    "Installing from the app is turned off (Settings › Editor); the release \
                     page has the downloads."
                        .to_owned(),
                ),
            );
        }
        if let Some(refusal) = offer.layout.refusal() {
            return (false, Some(refusal));
        }
        let (Some(asset), Some(_checksums)) = (&offer.asset, &offer.checksums) else {
            return (
                false,
                Some(
                    "This release has no download for this copy; the release page has the \
                     files for every system."
                        .to_owned(),
                ),
            );
        };
        let target = offer
            .layout
            .install_root()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "this copy".to_owned());
        (
            true,
            Some(format!(
                "The update downloads {}, {:.1} MB, checks it against the release's \
                 SHA256SUMS and replaces the files in {target}. Your songs, settings and \
                 presets stay where they are.",
                asset.name,
                asset.size as f64 / (1024.0 * 1024.0)
            )),
        )
    }

    /// The release's asset for this copy (none when the release has no matching file).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn prepare_offer(
        &mut self,
        release: &Release,
        layout: Option<gscore_update::Layout>,
    ) {
        // The check's thread worked the layout out (write test and Windows helper start
        // included). Without it (a test's fake answer) the write test runs here; either
        // way only when a release is offered, never at startup: the permission bits alone
        // call a root-owned folder or Program Files writable.
        let layout = layout.unwrap_or_else(|| {
            gscore_update::confirm_writable(gscore_update::detect_current(
                gscore_version::RELEASE,
                &gscore_update::RealProbe,
            ))
        });
        let assets: Vec<gscore_update::ReleaseAsset> = release
            .assets
            .iter()
            .map(|asset| gscore_update::ReleaseAsset {
                name: asset.name.clone(),
                url: asset.url.clone(),
                size: asset.size,
            })
            .collect();
        let asset = gscore_update::pick_asset(&assets, &layout).ok().cloned();
        let checksums = assets
            .iter()
            .find(|asset| asset.name == gscore_update::CHECKSUMS_NAME)
            .cloned();
        self.updates.offer = Some(Offer {
            layout,
            asset,
            checksums,
        });
    }

    /// Starts the download on its own thread; the notifications open to show its progress,
    /// and the app stays usable meanwhile.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn start_install(&mut self, ctx: &egui::Context) {
        let (Some(release), Some(offer)) = (self.updates.found.clone(), self.updates.offer.clone())
        else {
            return;
        };
        let (Some(asset), Some(checksums)) = (offer.asset, offer.checksums) else {
            return;
        };
        let total = asset.size;
        let request = gscore_update::InstallRequest {
            layout: offer.layout,
            tag: release.tag.clone(),
            from_version: gscore_version::VERSION.to_owned(),
            asset,
            checksums_url: checksums.url,
            release_keys: gscore_update::release_keys(),
        };
        let (sender, events) = sync_channel(16);
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let cancel_thread = std::sync::Arc::clone(&cancel);
        let repaint = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("update-install".to_owned())
            .spawn(move || {
                // Progress never blocks the download: a window that does not repaint
                // (minimised) drains nothing, and a full channel just drops a step. Only
                // the result waits for room.
                let mut progress = |progress| {
                    let _ = sender.try_send(InstallEvent::Progress(progress));
                };
                let result = gscore_update::prepare(&request, &cancel_thread, &mut progress)
                    .map_err(|error| error.to_string());
                let _ = sender.send(InstallEvent::Done(result));
                repaint.request_repaint();
            });
        match spawned {
            Ok(_) => {
                self.updates.install = Install::Working {
                    events,
                    cancel,
                    phase: ProgressLine {
                        text: "Preparing the download…".to_owned(),
                        fraction: Some(0.0),
                    },
                    title: release.title.clone(),
                    total,
                };
                self.sync_install_activity();
                // Opened at once, so the download is seen; it runs on while the list is
                // closed again (the bell's ring keeps showing it).
                self.inbox.open = true;
            }
            Err(error) => {
                self.install_failed(&format!("the download could not start ({error})"));
            }
        }
    }

    /// Takes the install thread's progress and result, and tells the notifications.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn poll_install(&mut self) {
        let mut done = None;
        if let Install::Working {
            events,
            cancel,
            phase,
            total,
            ..
        } = &mut self.updates.install
        {
            loop {
                match events.try_recv() {
                    Ok(InstallEvent::Progress(progress)) => {
                        *phase = progress_line(progress, *total);
                    }
                    Ok(InstallEvent::Done(result)) => {
                        // Cancelled just as it became ready: it goes, as asked.
                        done = Some(match result {
                            Ok(prepared) if cancel.load(Ordering::Relaxed) => {
                                discard(&prepared);
                                Err(gscore_update::Error::Cancelled.to_string())
                            }
                            result => result,
                        });
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        done = Some(Err("the download stopped unexpectedly".to_owned()));
                        break;
                    }
                }
            }
        }
        match done {
            None => {}
            Some(Ok(prepared)) => {
                let title = self
                    .updates
                    .found
                    .take()
                    .map_or_else(|| "The update".to_owned(), |release| release.title);
                self.updates.install = Install::Ready { prepared };
                self.inform_with(
                    format!(
                        "{title} is downloaded and checked. Restart to use it; your songs, \
                         settings and presets stay as they are."
                    ),
                    MessageAction::RestartForUpdate,
                );
                self.inbox.open = true;
            }
            Some(Err(error)) if error == gscore_update::Error::Cancelled.to_string() => {
                self.updates.install = Install::Idle;
                self.updates.found = None;
                self.inform("The update download was cancelled.");
            }
            Some(Err(error)) => self.install_failed(&error),
        }
        self.sync_install_activity();
    }

    /// The download's state as the notifications' running entry (none once it is over).
    #[cfg(not(target_arch = "wasm32"))]
    fn sync_install_activity(&mut self) {
        self.inbox.activity = match &self.updates.install {
            Install::Working {
                phase,
                cancel,
                title,
                ..
            } => Some(Activity {
                title: format!("Downloading {title}"),
                detail: phase.text.clone(),
                fraction: phase.fraction,
                cancelling: cancel.load(Ordering::Relaxed),
            }),
            Install::Idle | Install::Ready { .. } => None,
        };
    }

    /// A failed download: an alert in the notifications (the list opens) whose button shows
    /// the offer again, for the release page or another try. Nothing was installed.
    #[cfg(not(target_arch = "wasm32"))]
    fn install_failed(&mut self, error: &str) {
        self.updates.install = Install::Idle;
        self.updates.waiting = self.updates.found.take();
        self.inbox.push(
            format!(
                "The update could not be installed: {error}. The version you have is \
                 untouched."
            ),
            true,
            Some(MessageAction::ShowUpdate),
        );
    }

    /// "Restart now" on the ready notification: the update is swapped in once the window
    /// has closed (unsaved songs are asked about first).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn restart_for_update(&mut self, ctx: &egui::Context) {
        let Install::Ready { prepared } = std::mem::take(&mut self.updates.install) else {
            return;
        };
        self.updates.relaunch = Some(Relaunch { prepared });
        self.updates.found = None;
        self.request_close(ctx);
    }

    /// Whether a download runs or waits for its restart (a new check then only opens the
    /// notifications, where it is).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn install_busy(&self) -> bool {
        !matches!(self.updates.install, Install::Idle)
    }

    /// Applies a pending update and starts the new version when the window closes. Returns
    /// an error (and leaves the window open) when the swap could not start.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn launch_update_if_pending(&mut self) -> Result<(), String> {
        let Some(relaunch) = self.updates.relaunch.take() else {
            return Ok(());
        };
        let journal = relaunch.prepared.journal.clone();
        #[cfg(windows)]
        {
            let current = std::env::current_exe()
                .map_err(|error| format!("the app's own path is unknown ({error})"))?;
            let cli = current
                .parent()
                .map(|folder| folder.join("gscore-cli.exe"))
                .ok_or_else(|| "the app's folder is unknown".to_owned())?;
            let stdin = gscore_update::spawn_helper(&journal, &cli, false)
                .map_err(|error| error.to_string())?;
            // The update stays this window's until the process is gone.
            self.updates.helper = Some((stdin, relaunch.prepared.hold));
            Ok(())
        }
        #[cfg(not(windows))]
        {
            drop(relaunch);
            let entry = gscore_update::apply(&journal).map_err(|error| error.to_string())?;
            gscore_update::start_new(&entry).map_err(|error| error.to_string())
        }
    }

    /// Quitting: a download still running stops, and is waited for shortly, so that its
    /// staging folder does not stay on the disk.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn stop_install_at_exit(&mut self) {
        self.cancel_install();
        let Install::Working { events, .. } = &self.updates.install else {
            return;
        };
        let started = crate::Instant::now();
        while let Some(left) = STOP_WAIT.checked_sub(started.elapsed()) {
            match events.recv_timeout(left) {
                Ok(InstallEvent::Progress(_)) => {}
                Ok(InstallEvent::Done(Ok(prepared))) => {
                    discard(&prepared);
                    break;
                }
                Ok(InstallEvent::Done(Err(_))) | Err(_) => break,
            }
        }
        self.updates.install = Install::Idle;
    }

    /// Stops a download that is still running (its staging folder is removed by `prepare`),
    /// or removes one that is ready.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cancel_install(&mut self) {
        match &self.updates.install {
            Install::Working { cancel, .. } => {
                cancel.store(true, Ordering::Relaxed);
                self.sync_install_activity();
            }
            // Downloaded but not restarted for: the staged copy goes now, as "Not now"
            // did. A restart that was chosen took the state already.
            Install::Ready { prepared } => {
                discard(prepared);
                self.updates.install = Install::Idle;
            }
            Install::Idle => {}
        }
    }

    /// A restart for the update that was called off (the close was cancelled at a question
    /// about unsaved songs): nothing is swapped, and the update waits again, with its
    /// notification back, until a restart or the next quit (which removes it).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cancel_pending_update(&mut self) {
        if let Some(relaunch) = self.updates.relaunch.take() {
            self.updates.install = Install::Ready {
                prepared: relaunch.prepared,
            };
            self.inform_with(
                "The update was not installed: the app stayed open. Restart when you are ready.",
                MessageAction::RestartForUpdate,
            );
        }
    }

    /// Records what a start found of an interrupted update and what it did.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_update_recovery(
        &mut self,
        notice: Option<String>,
        health: Option<(std::path::PathBuf, gscore_update::Hold)>,
    ) {
        if let Some(notice) = notice {
            self.notice = Some(match self.notice.take() {
                Some(previous) => format!("{previous}\n{notice}"),
                None => notice,
            });
        }
        if let Some((journal, hold)) = health {
            self.updates.health = Some(Health {
                journal,
                _hold: hold,
                since: crate::Instant::now(),
            });
        }
    }

    /// A normal quit during the probation start confirms the new build: it started and
    /// ran until the user closed it. Without this, a quit within [`HEALTH_SECONDS`] of the
    /// first start would roll a working update back at the next start.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn confirm_update_at_exit(&mut self) {
        if let Some(health) = self.updates.health.take()
            && let Err(error) = gscore_update::confirm_healthy(&health.journal)
        {
            eprintln!("guitarscore: the old files of the update were not removed: {error}");
        }
    }

    /// Once the new build has stayed up a little, marks it healthy and deletes the old
    /// files. Before that a crash loop restores the previous version at the next start.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn update_health_tick(&mut self, ctx: &egui::Context) {
        let Some(health) = self.updates.health.take() else {
            return;
        };
        if health.since.elapsed().as_secs() < HEALTH_SECONDS {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            self.updates.health = Some(health);
            return;
        }
        if let Err(error) = gscore_update::confirm_healthy(&health.journal) {
            self.notice = Some(format!(
                "The new version is running, but the old files could not be removed: {error}"
            ));
        }
    }
}

/// Removes an update that was downloaded and will not be installed.
#[cfg(not(target_arch = "wasm32"))]
fn discard(prepared: &gscore_update::Prepared) {
    if let Err(error) = gscore_update::discard(&prepared.journal) {
        eprintln!("guitarscore: the staged update was not removed: {error}");
    }
}

/// What the notifications say about `progress`, with how far it is when bytes arrive
/// against a known `total`.
#[cfg(not(target_arch = "wasm32"))]
fn progress_line(progress: gscore_update::Progress, total: u64) -> ProgressLine {
    const MB: f64 = 1024.0 * 1024.0;
    let (text, fraction) = match progress {
        gscore_update::Progress::Checksums => {
            ("Reading the release checksums…".to_owned(), Some(0.0))
        }
        gscore_update::Progress::Downloading(bytes) if total > 0 => (
            format!("{:.1} of {:.1} MB", bytes as f64 / MB, total as f64 / MB),
            Some((bytes as f64 / total as f64).clamp(0.0, 1.0) as f32),
        ),
        gscore_update::Progress::Downloading(bytes) => {
            (format!("{:.1} MB", bytes as f64 / MB), None)
        }
        gscore_update::Progress::Verifying => ("Checking the download…".to_owned(), None),
        gscore_update::Progress::Extracting => ("Unpacking the new version…".to_owned(), None),
        gscore_update::Progress::Preflight => {
            ("Checking that the new version starts…".to_owned(), None)
        }
        gscore_update::Progress::Ready => ("Ready.".to_owned(), Some(1.0)),
    };
    ProgressLine { text, fraction }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::sync::mpsc::{SyncSender, sync_channel};

    use super::*;
    use crate::update::Release;

    fn prepared() -> gscore_update::Prepared {
        gscore_update::Prepared {
            journal: std::path::PathBuf::from("/tmp/gscore-no-such-journal.json"),
            entry: std::path::PathBuf::from("/tmp/guitarscore"),
            sha256: "a".repeat(64),
            hold: gscore_update::Hold::default(),
        }
    }

    /// An app downloading a 100 MB update, and the sender standing in for its thread.
    fn downloading() -> (GuitarScoreApp, SyncSender<InstallEvent>, Arc<AtomicBool>) {
        let mut app = GuitarScoreApp::new(&egui::Context::default(), None);
        let (sender, events) = sync_channel(16);
        let cancel = Arc::new(AtomicBool::new(false));
        app.updates.found = Some(Release {
            tag: "v9.0.0".to_owned(),
            title: "GuitarScore v9.0.0".to_owned(),
            url: "https://github.com/x/y/releases/tag/v9.0.0".to_owned(),
            notes: String::new(),
            assets: Vec::new(),
        });
        app.updates.install = Install::Working {
            events,
            cancel: Arc::clone(&cancel),
            phase: progress_line(gscore_update::Progress::Checksums, 0),
            title: "GuitarScore v9.0.0".to_owned(),
            total: 100 * 1024 * 1024,
        };
        (app, sender, cancel)
    }

    #[test]
    fn the_progress_says_how_much_of_the_download_arrived() {
        let half = progress_line(
            gscore_update::Progress::Downloading(50 * 1024 * 1024),
            100 * 1024 * 1024,
        );
        assert_eq!(half.text, "50.0 of 100.0 MB");
        assert_eq!(half.fraction, Some(0.5));
        // Without a size, and for the steps after the download, the bar cannot measure.
        assert_eq!(
            progress_line(gscore_update::Progress::Downloading(5), 0).fraction,
            None
        );
        assert_eq!(
            progress_line(gscore_update::Progress::Verifying, 9).fraction,
            None
        );
    }

    #[test]
    fn the_download_runs_in_the_notifications_and_ends_with_a_restart_button() {
        let (mut app, sender, _cancel) = downloading();
        sender
            .send(InstallEvent::Progress(
                gscore_update::Progress::Downloading(25 * 1024 * 1024),
            ))
            .unwrap();
        app.poll_install();
        let activity = app.inbox.activity.clone().expect("the download is shown");
        assert_eq!(activity.title, "Downloading GuitarScore v9.0.0");
        assert_eq!(activity.fraction, Some(0.25));
        assert!(app.install_busy());

        sender.send(InstallEvent::Done(Ok(prepared()))).unwrap();
        app.poll_install();
        assert!(app.inbox.activity.is_none());
        assert!(matches!(app.updates.install, Install::Ready { .. }));
        assert!(app.inbox.open, "the ready notification pops up");
        let ready = app.inbox.latest().expect("a notification");
        assert!(ready.text.starts_with("GuitarScore v9.0.0 is downloaded"));
        assert_eq!(ready.action, Some(MessageAction::RestartForUpdate));
    }

    #[test]
    fn a_failed_download_is_an_alert_that_shows_the_offer_again() {
        let (mut app, sender, _cancel) = downloading();
        sender
            .send(InstallEvent::Done(Err(
                "the checksum did not match".to_owned()
            )))
            .unwrap();
        app.poll_install();
        assert!(!app.install_busy());
        assert!(app.inbox.activity.is_none());
        let failed = app.inbox.latest().expect("a notification");
        assert!(failed.alert);
        assert!(failed.text.contains("the checksum did not match"));
        assert_eq!(failed.action, Some(MessageAction::ShowUpdate));
        assert!(app.updates.found.is_none());
        app.show_waiting_update();
        assert_eq!(
            app.updates.found.as_ref().map(|r| r.tag.as_str()),
            Some("v9.0.0")
        );
    }

    #[test]
    fn cancel_in_the_notifications_stops_the_download() {
        let (mut app, sender, cancel) = downloading();
        app.cancel_install();
        assert!(cancel.load(Ordering::Relaxed));
        assert!(
            app.inbox
                .activity
                .as_ref()
                .is_some_and(|activity| activity.cancelling)
        );
        sender
            .send(InstallEvent::Done(Err(
                "the update was cancelled".to_owned()
            )))
            .unwrap();
        app.poll_install();
        assert!(!app.install_busy());
        assert!(app.inbox.activity.is_none());
        assert!(app.updates.found.is_none());
    }

    /// An update staged in a folder of its own, as the download leaves it, and that folder.
    fn staged(name: &str) -> (std::path::PathBuf, gscore_update::Prepared) {
        let dir = std::env::temp_dir().join(format!("gscore-staged-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let install = dir.join("install");
        let staging = dir.join("staging/new");
        std::fs::create_dir_all(&install).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        let layout = gscore_update::Layout::Directory {
            root: install.clone(),
            kind: gscore_update::DirectoryKind::LinuxTarball,
        };
        let entry = install.join("guitarscore");
        let journal = gscore_update::Journal::new(
            &layout,
            "v8",
            "v9",
            install,
            staging,
            entry.clone(),
            Vec::new(),
        );
        let path = gscore_update::journal_path(&layout).unwrap();
        std::fs::write(&path, serde_json::to_vec(&journal.unwrap()).unwrap()).unwrap();
        let prepared = gscore_update::Prepared {
            journal: path,
            entry,
            ..prepared()
        };
        (dir, prepared)
    }

    #[test]
    fn a_cancel_as_the_download_becomes_ready_still_counts() {
        let (mut app, sender, _cancel) = downloading();
        let (dir, prepared) = staged("cancel");
        let journal = prepared.journal.clone();
        app.cancel_install();
        sender.send(InstallEvent::Done(Ok(prepared))).unwrap();
        app.poll_install();
        assert!(!app.install_busy(), "no restart is offered");
        let last = app.inbox.latest().expect("a notification");
        assert_eq!(last.text, "The update download was cancelled.");
        assert!(!journal.exists() && !dir.join("staging").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quitting_during_a_download_leaves_nothing_on_the_disk() {
        let (mut app, sender, cancel) = downloading();
        let (dir, prepared) = staged("quit");
        let journal = prepared.journal.clone();
        // The download notices the cancel a moment later, when it had just become ready.
        let thread = std::thread::spawn(move || {
            while !cancel.load(Ordering::Relaxed) {
                std::thread::yield_now();
            }
            let step = gscore_update::Progress::Verifying;
            sender.send(InstallEvent::Progress(step)).unwrap();
            sender.send(InstallEvent::Done(Ok(prepared))).unwrap();
        });
        app.stop_install_at_exit();
        assert!(!journal.exists() && !dir.join("staging").exists());
        thread.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_called_off_restart_leaves_the_update_waiting() {
        let mut app = GuitarScoreApp::new(&egui::Context::default(), None);
        // "Restart now" was clicked (with a song unsaved, so the window asked first).
        app.updates.relaunch = Some(Relaunch {
            prepared: prepared(),
        });
        // The unsaved-songs question was cancelled: the update waits again.
        app.cancel_pending_update();
        assert!(app.updates.relaunch.is_none());
        assert!(matches!(app.updates.install, Install::Ready { .. }));
        assert_eq!(
            app.inbox.latest().and_then(|message| message.action),
            Some(MessageAction::RestartForUpdate)
        );
        // Quitting without the restart removes it.
        app.cancel_install();
        assert!(!app.install_busy());
    }
}
