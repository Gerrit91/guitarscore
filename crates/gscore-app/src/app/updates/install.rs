//! Installing the update the check offered: the download, the progress and ready windows,
//! the restart, and the probation confirmation. Kept apart from the check itself.

use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use egui::RichText;

use super::super::GuitarScoreApp;
use crate::update::Release;

/// How long the new build must stay up before its first start counts as healthy.
const HEALTH_SECONDS: u64 = 5;

use super::super::alert::{AlertIcon, Answer, Reply, WIDE, alert_with_width};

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
    },
    /// Ready to swap on restart.
    Ready {
        prepared: gscore_update::Prepared,
        tag: String,
        sha256: String,
    },
    /// The attempt failed; the old version is untouched.
    Failed(String),
}

/// A line for the progress window, kept between frames.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct ProgressLine {
    text: String,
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
    pub(super) fn prepare_offer(&mut self, release: &Release) {
        // The write test runs here, when a release is offered, never at startup: the
        // permission bits alone call a root-owned folder or Program Files writable.
        let layout = gscore_update::confirm_writable(gscore_update::detect_current(
            gscore_version::RELEASE,
            &gscore_update::RealProbe,
        ));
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

    /// Starts the download on its own thread; the window shows its progress.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn start_install(&mut self, ctx: &egui::Context) {
        let (Some(release), Some(offer)) = (self.updates.found.clone(), self.updates.offer.clone())
        else {
            return;
        };
        let (Some(asset), Some(checksums)) = (offer.asset, offer.checksums) else {
            return;
        };
        let request = gscore_update::InstallRequest {
            layout: offer.layout,
            tag: release.tag.clone(),
            from_version: gscore_version::VERSION.to_owned(),
            asset,
            checksums_url: checksums.url,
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
                    },
                };
            }
            Err(error) => {
                self.updates.install =
                    Install::Failed(format!("the download could not start ({error})"));
            }
        }
    }

    /// Takes the install thread's progress and result.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn poll_install(&mut self) {
        let mut done = None;
        if let Install::Working { events, phase, .. } = &mut self.updates.install {
            loop {
                match events.try_recv() {
                    Ok(InstallEvent::Progress(progress)) => {
                        phase.text = progress_text(progress);
                    }
                    Ok(InstallEvent::Done(result)) => {
                        done = Some(result);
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
                let tag = self
                    .updates
                    .found
                    .as_ref()
                    .map_or_else(String::new, |release| release.tag.clone());
                let sha256 = prepared.sha256.clone();
                self.updates.install = Install::Ready {
                    prepared,
                    tag,
                    sha256,
                };
            }
            Some(Err(error)) if error == "the update was cancelled" => {
                self.updates.install = Install::Idle;
            }
            Some(Err(error)) => self.updates.install = Install::Failed(error),
        }
    }

    /// The progress window while the update downloads, unpacks and is checked.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_install_progress(&mut self, ctx: &egui::Context) {
        let Install::Working { phase, cancel, .. } = &self.updates.install else {
            return;
        };
        let cancelled = cancel.load(std::sync::atomic::Ordering::Relaxed);
        let text = if cancelled {
            "Cancelling…".to_owned()
        } else {
            phase.text.clone()
        };
        let reply = alert_with_width(
            ctx,
            WIDE,
            "Updating",
            AlertIcon::Update,
            "Downloading the update",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(16.0));
                    ui.label(text);
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Nothing in the install folder changes until the download is checked \
                         and you choose to restart.",
                    )
                    .weak(),
                );
            },
            &[Answer {
                text: "Cancel",
                main: false,
            }],
        );
        if reply == Reply::Answer(0) {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        // A repaint while downloading, so the byte count moves even without input.
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    /// The window once the update is staged: restart now, or keep the old version.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_update_ready(&mut self, ctx: &egui::Context) {
        let Install::Ready {
            prepared,
            tag,
            sha256,
        } = &self.updates.install
        else {
            return;
        };
        let tag = tag.clone();
        let sha256 = sha256.clone();
        let reply = alert_with_width(
            ctx,
            WIDE,
            "Update ready",
            AlertIcon::Update,
            &format!("GuitarScore {tag} is ready"),
            |ui| {
                ui.label(
                    "The download was checked against the release's SHA-256. Restart to use \
                     the new version; your songs, settings and presets stay as they are. \
                     Not now leaves everything as it is, and the staged copy is removed.",
                );
                ui.add_space(4.0);
                ui.label(RichText::new(format!("SHA-256 {sha256}")).small().weak());
            },
            &[
                Answer {
                    text: "Not now",
                    main: false,
                },
                Answer {
                    text: "Restart now",
                    main: true,
                },
            ],
        );
        match reply {
            Reply::Answer(0) | Reply::Closed => {
                let prepared = prepared.clone();
                if let Err(error) = gscore_update::discard(&prepared.journal) {
                    self.notice = Some(format!("The update was not installed: {error}"));
                }
                self.updates.install = Install::Idle;
                self.updates.found = None;
            }
            Reply::Answer(1) => {
                self.updates.relaunch = Some(Relaunch {
                    prepared: prepared.clone(),
                });
                self.updates.install = Install::Idle;
                self.updates.found = None;
                self.request_close(ctx);
            }
            Reply::Open | Reply::Answer(_) => {}
        }
    }

    /// A failed download: one message, the release page, and no change to the install.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn show_install_failed(&mut self, ctx: &egui::Context, error: &str) {
        let reply = alert_with_width(
            ctx,
            WIDE,
            "Update not installed",
            AlertIcon::Warning,
            "The update could not be installed",
            |ui| {
                ui.label(error);
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "The version you have is untouched. You can try again, or download \
                         the release yourself.",
                    )
                    .weak(),
                );
            },
            &[
                Answer {
                    text: "Close",
                    main: true,
                },
                Answer {
                    text: "Open release page",
                    main: false,
                },
            ],
        );
        match reply {
            Reply::Answer(0) | Reply::Closed => {
                self.updates.install = Install::Idle;
                self.updates.found = None;
            }
            Reply::Answer(1) => {
                if let Some(release) = &self.updates.found {
                    ctx.open_url(egui::OpenUrl::new_tab(release.url.clone()));
                }
                self.updates.install = Install::Idle;
                self.updates.found = None;
            }
            Reply::Open | Reply::Answer(_) => {}
        }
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
            self.updates.helper_stdin = Some(stdin);
            Ok(())
        }
        #[cfg(not(windows))]
        {
            let entry = gscore_update::apply(&journal).map_err(|error| error.to_string())?;
            gscore_update::start_new(&entry).map_err(|error| error.to_string())
        }
    }

    /// Stops a download that is still running when the app quits (its staging folder is
    /// removed by `prepare`; the next start removes any journal left by an older attempt).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cancel_install(&mut self) {
        if let Install::Working { cancel, .. } = &self.updates.install {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Forgets a staged update whose restart the user cancelled: nothing is swapped, and
    /// the staged files go on the next start.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn cancel_pending_update(&mut self) {
        self.updates.relaunch = None;
    }

    /// Records what a start found of an interrupted update and what it did.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_update_recovery(
        &mut self,
        notice: Option<String>,
        health: Option<std::path::PathBuf>,
    ) {
        if let Some(notice) = notice {
            self.notice = Some(match self.notice.take() {
                Some(previous) => format!("{previous}\n{notice}"),
                None => notice,
            });
        }
        if let Some(journal) = health {
            self.updates.health = Some(Health {
                journal,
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
        let Some(health) = &self.updates.health else {
            return;
        };
        if health.since.elapsed().as_secs() < HEALTH_SECONDS {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
            return;
        }
        let journal = health.journal.clone();
        self.updates.health = None;
        if let Err(error) = gscore_update::confirm_healthy(&journal) {
            self.notice = Some(format!(
                "The new version is running, but the old files could not be removed: {error}"
            ));
        }
    }
}

/// What the progress window says for one step.
#[cfg(not(target_arch = "wasm32"))]
fn progress_text(progress: gscore_update::Progress) -> String {
    match progress {
        gscore_update::Progress::Checksums => "Reading the release checksums…".to_owned(),
        gscore_update::Progress::Downloading(bytes) => {
            format!("Downloading… {:.1} MB", bytes as f64 / (1024.0 * 1024.0))
        }
        gscore_update::Progress::Verifying => "Checking the download…".to_owned(),
        gscore_update::Progress::Extracting => "Unpacking the new version…".to_owned(),
        gscore_update::Progress::Preflight => "Checking that the new version starts…".to_owned(),
        gscore_update::Progress::Ready => "Ready.".to_owned(),
    }
}
