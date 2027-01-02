//! The app's plugins (M24, experimental, desktop only): the plugin thread (started when
//! first needed), the controls of the plugin blocks playing in track chains, and what the
//! Sound chain window shows of a plugin (its parameters, the installed plugins). The
//! browser build has a stand-in with the same calls that never offers a plugin.

use std::path::PathBuf;

use crate::chain_settings::PluginBlock;

/// Where a plugin block plays: its chain and its place in it. The track chain, a drum
/// part's chain, a mixer bus and the master each keep their own plugin controls, so a
/// slider or an editor reaches the right playing instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Owner {
    /// A track's own chain (a drum track's is its bus).
    Track { track: usize, place: usize },
    /// A drum part's chain, before the kit's bus.
    DrumPart {
        track: usize,
        part: usize,
        place: usize,
    },
    /// A mixer bus: the reverb, compressor or chorus bus.
    Bus {
        bus: gscore_audio::Bus,
        place: usize,
    },
    /// The master chain, after every track and bus.
    Master { place: usize },
    /// The effects of the recording played along.
    Recording { place: usize },
    /// A track's sound source: the plugin instrument that plays it.
    Instrument { track: usize },
}

impl Owner {
    pub(crate) fn track(track: usize, place: usize) -> Self {
        Owner::Track { track, place }
    }

    pub(crate) fn drum_part(track: usize, part: usize, place: usize) -> Self {
        Owner::DrumPart { track, part, place }
    }

    pub(crate) fn bus(bus: gscore_audio::Bus, place: usize) -> Self {
        Owner::Bus { bus, place }
    }

    pub(crate) fn master(place: usize) -> Self {
        Owner::Master { place }
    }

    pub(crate) fn instrument(track: usize) -> Self {
        Owner::Instrument { track }
    }
}

/// Something asked of the plugin thread: not there yet, there, or why not (the browser
/// has no plugins: only why not).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) enum Found<T> {
    Waiting,
    Ready(T),
    Failed(String),
}

/// A plugin's format (CLAP or VST3).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use gscore_plugin::Format as PluginFormat;

/// A plugin's format, in the browser build (which hosts no plugins, so lists none).
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)] // Never made: the browser finds no plugins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PluginFormat {
    Clap,
    Vst3,
}

#[cfg(target_arch = "wasm32")]
impl PluginFormat {
    /// Its name, as the found-plugins table shows it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            PluginFormat::Clap => "CLAP",
            PluginFormat::Vst3 => "VST3",
        }
    }
}

/// One installed plugin a block can hold.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Listed {
    pub(crate) library: PathBuf,
    /// CLAP or VST3 (shown in the found-plugins table).
    pub(crate) format: PluginFormat,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) vendor: String,
    pub(crate) version: String,
    pub(crate) features: Vec<String>,
}

impl Listed {
    /// The key the settings keep when the user hides this plugin.
    pub(crate) fn key(&self) -> String {
        plugin_key(&self.library, &self.id)
    }

    /// Whether the plugin makes sound from notes.
    pub(crate) fn is_instrument(&self) -> bool {
        self.features.iter().any(|feature| feature == "instrument")
    }

    /// Whether the plugin changes sound it is given.
    pub(crate) fn is_effect(&self) -> bool {
        self.features
            .iter()
            .any(|feature| feature == "audio-effect")
    }

    /// A fresh block of this plugin: its own defaults, nothing turned.
    pub(crate) fn block(&self) -> PluginBlock {
        PluginBlock {
            library: self.library.clone(),
            id: self.id.clone(),
            name: self.name.clone(),
            vendor: self.vendor.clone(),
            state: String::new(),
            values: Vec::new(),
        }
    }
}

/// A plugin's key in the settings' hidden list: its library and its id (a library can
/// offer several plugins).
pub(crate) fn plugin_key(library: &std::path::Path, id: &str) -> String {
    format!("{}#{id}", library.display())
}

/// The installed plugins found by a scan, and the libraries that could not be opened.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Installed {
    /// Every plugin found (effects and instruments), sorted by name.
    pub(crate) plugins: Vec<Listed>,
    /// Libraries that failed to open, with why.
    pub(crate) problems: Vec<String>,
    /// Libraries skipped because they crashed while scanned (the Found plugins window
    /// can allow one again).
    pub(crate) blocked: Vec<PathBuf>,
    /// Libraries that crashed in this scan; the caller adds them to the settings once.
    pub(crate) crashed: Vec<PathBuf>,
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) use native::{ExportPlugins, Plugins};
#[cfg(target_arch = "wasm32")]
pub(crate) use web::{ExportPlugins, Plugins};

#[cfg(not(target_arch = "wasm32"))]
mod native {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::mpsc::{self, Receiver, TryRecvError};

    use gscore_audio::{PluginControl, PluginSource};
    use gscore_guitar::{BlockKind, External};
    use gscore_plugin::{PluginError, PluginInfo, remote};

    use super::{Found, Installed, Listed, Owner, PluginBlock};

    /// One library's plugins, or why it could not be opened.
    type Scanned = Vec<(PathBuf, Result<Vec<PluginInfo>, PluginError>)>;

    /// A request to a plugin host and its answer once it came.
    #[derive(Debug)]
    enum Asked<T, A> {
        Waiting(Receiver<A>),
        Done(Found<T>),
    }

    /// The plugins of the app. Every plugin runs in a host process of its own (also to
    /// be described or listed), so a plugin that crashes never takes the app with it.
    #[derive(Debug, Default)]
    pub(crate) struct Plugins {
        enabled: bool,
        /// The user's plugin folders (Settings › Audio I/O), searched before the standard
        /// ones.
        folders: Vec<PathBuf>,
        /// Libraries not opened again after they crashed while scanned.
        blocked: Vec<PathBuf>,
        /// Crashes found in a scan, not written to the settings yet.
        pending_blocked: Vec<PathBuf>,
        controls: HashMap<Owner, Arc<PluginControl>>,
        installed: Option<Asked<Installed, Scanned>>,
        /// What an export being prepared plays.
        exported: ExportPlugins,
    }

    /// The plugins of an export, by name: they play in hosts of their own, so only the
    /// export can say that one did not.
    #[derive(Debug, Clone, Default)]
    pub(crate) struct ExportPlugins(Vec<(String, Arc<PluginControl>)>);

    impl ExportPlugins {
        fn control(&mut self, name: &str) -> Arc<PluginControl> {
            let control = Arc::new(PluginControl::default());
            self.0.push((name.to_owned(), Arc::clone(&control)));
            control
        }

        /// Each plugin that could not start or stopped in the last render, and why.
        pub(crate) fn silent(&self) -> Vec<String> {
            self.0
                .iter()
                .filter_map(|(name, control)| Some(format!("{name}: {}", control.problem()?)))
                .collect()
        }
    }

    /// Runs `work` on a thread of its own; its answer comes on the receiver (an error if
    /// the thread could not start).
    fn background<A: Send + 'static>(
        work: impl FnOnce() -> A + Send + 'static,
        failed: impl FnOnce(String) -> A,
    ) -> Receiver<A> {
        let (reply, answer) = mpsc::channel();
        let sender = reply.clone();
        if let Err(error) = std::thread::Builder::new()
            .name("plugin request".into())
            .spawn(move || {
                let _ = sender.send(work());
            })
        {
            let _ = reply.send(failed(error.to_string()));
        }
        answer
    }

    impl Plugins {
        /// Whether plugins may be used (Settings › Audio I/O, experimental).
        pub(crate) fn enabled(&self) -> bool {
            self.enabled
        }

        pub(crate) fn set_enabled(&mut self, enabled: bool) {
            self.enabled = enabled;
        }

        /// Keeps `folders` as the user's plugin folders and looks for plugins again if
        /// they changed.
        pub(crate) fn set_folders(&mut self, folders: Vec<PathBuf>) {
            if self.folders == folders {
                return;
            }
            self.folders = folders;
            self.installed = None;
        }

        /// Keeps `blocked` as the libraries not to open, and looks for plugins again if
        /// the list changed.
        pub(crate) fn set_blocked(&mut self, blocked: Vec<PathBuf>) {
            if self.blocked == blocked {
                return;
            }
            self.blocked = blocked;
            self.installed = None;
        }

        /// The libraries a scan found crashing since the last call (for the settings).
        pub(crate) fn take_newly_blocked(&mut self) -> Vec<PathBuf> {
            std::mem::take(&mut self.pending_blocked)
        }

        /// Every folder searched for plugins: the user's first, then the standard ones.
        /// A test binary searches only the folders it was given: what the machine running
        /// it has installed must not change what a test sees (the bus windows' Plugin
        /// choice was enabled on a machine with plugins, greyed on CI's, 2026-11-30).
        pub(crate) fn search_dirs(&self) -> Vec<PathBuf> {
            search_dirs(&self.folders, !gscore_audio::in_test_binary())
        }

        /// The engine's block for `block`, or `None` while plugins are off. A block
        /// playing in a track's chain (`owner`) keeps one control, so the parameter view
        /// reaches it while it plays; others (export) get a control of their own.
        pub(crate) fn block_kind(
            &mut self,
            block: &PluginBlock,
            owner: Option<Owner>,
        ) -> Option<BlockKind> {
            if !self.enabled {
                return None;
            }
            let control = match owner {
                Some(owner) => Arc::clone(self.controls.entry(owner).or_default()),
                None => self.exported.control(&block.name),
            };
            control.set_values(&block.values);
            let source = PluginSource::new(&block.library, &block.id, block.state_bytes(), control);
            Some(BlockKind::External(External(Arc::new(source))))
        }

        /// The engine's instrument for `block` playing a track, or `None` while plugins
        /// are off. Playing at `owner` it keeps one control (the parameter view reaches it);
        /// an export gets one of its own.
        pub(crate) fn instrument_source(
            &mut self,
            block: &PluginBlock,
            owner: Option<Owner>,
        ) -> Option<Arc<dyn gscore_audio::InstrumentSource>> {
            if !self.enabled {
                return None;
            }
            let control = match owner {
                Some(owner) => Arc::clone(self.controls.entry(owner).or_default()),
                None => self.exported.control(&block.name),
            };
            control.set_values(&block.values);
            Some(PluginSource::instrument(
                &block.library,
                &block.id,
                block.state_bytes(),
                control,
            ))
        }

        /// The plugins made for an export (without an owner) since the last call.
        pub(crate) fn take_exported(&mut self) -> ExportPlugins {
            std::mem::take(&mut self.exported)
        }

        /// Plays the block at `owner` with `values` from now on.
        pub(crate) fn set_values(&self, owner: Owner, values: &[(u32, f64)]) {
            if let Some(control) = self.controls.get(&owner) {
                control.set_values(values);
            }
        }

        /// Why the block at `owner` does not play (it could not start, crashed or hung).
        pub(crate) fn problem(&self, owner: Owner) -> Option<String> {
            self.controls.get(&owner).and_then(|c| c.problem())
        }

        /// Opens the plugin's own editor at `owner` in a floating window, kept above the
        /// app's native window `parent` when given.
        pub(crate) fn open_editor(
            &self,
            owner: Owner,
            title: &str,
            scale: f64,
            parent: Option<u64>,
        ) -> Result<(), String> {
            match self.controls.get(&owner) {
                Some(control) if control.open_editor(title, scale, parent) => Ok(()),
                control => Err(not_running(
                    self.enabled,
                    control.and_then(|control| control.problem()),
                )),
            }
        }

        /// Frames the block at `owner` comes out late (the plugin's latency and its
        /// host's), 0 until it runs.
        pub(crate) fn latency(&self, owner: Owner) -> u32 {
            self.controls
                .get(&owner)
                .map_or(0, |control| control.latency())
        }

        /// Whether the block at `owner` may still start: plugins are on, no host plays it
        /// yet and none failed (its chain has not been given to the synthesizer).
        pub(crate) fn starting(&self, owner: Owner) -> bool {
            self.enabled
                && self.problem(owner).is_none()
                && !self
                    .controls
                    .get(&owner)
                    .is_some_and(|control| control.running())
        }

        /// Closes it.
        pub(crate) fn close_editor(&self, owner: Owner) {
            if let Some(control) = self.controls.get(&owner) {
                control.close_editor();
            }
        }

        /// Whether the editor at `owner` is open, or why it could not open.
        pub(crate) fn editor(&self, owner: Owner) -> Result<bool, String> {
            self.controls
                .get(&owner)
                .map_or(Ok(false), |control| control.editor())
        }

        /// Settings changed in the plugins' editors, by where they play.
        pub(crate) fn take_states(&self) -> Vec<(Owner, Vec<u8>)> {
            self.controls
                .iter()
                .filter_map(|(owner, control)| control.take_state().map(|state| (*owner, state)))
                .collect()
        }

        /// Asks every plugin whose editor is open for its settings and waits for them, at
        /// most `wait` (they come in [`Self::take_states`]). The app calls this before it
        /// saves: only the editor changes a plugin's settings, and its closing sends them
        /// anyway.
        pub(crate) fn request_states(&self, wait: std::time::Duration) {
            let requests = self.ask_states();
            let start = crate::Instant::now();
            while !requests.iter().all(gscore_audio::StateRequest::answered)
                && start.elapsed() < wait
            {
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        }

        /// Asks every plugin whose editor is open for its settings, without waiting (the
        /// autosave: they come in [`Self::take_states`] over the next frames): the
        /// requests made.
        pub(crate) fn ask_states(&self) -> Vec<gscore_audio::StateRequest> {
            self.controls
                .values()
                .filter(|control| control.editor() == Ok(true))
                .filter_map(|control| control.request_state())
                .collect()
        }

        /// The installed effects: scanned once (in the background, each library in a host
        /// of its own) on the first call, again after [`Self::rescan`].
        pub(crate) fn installed(&mut self) -> Found<&Installed> {
            if self.installed.is_none() {
                let dirs = self.search_dirs();
                log::info!(
                    target: "gscore_app::plugins",
                    "looking for plugins in {:?}",
                    dirs
                );
                let blocked = self.blocked.clone();
                let answer = background(
                    move || {
                        gscore_plugin::bundles_in(&dirs)
                            .into_iter()
                            .filter(|library| !blocked.contains(library))
                            .map(|library| {
                                let plugins = remote::scan(&library);
                                (library, plugins)
                            })
                            .collect()
                    },
                    |_| Vec::new(),
                );
                self.installed = Some(Asked::Waiting(answer));
            }
            let Some(asked) = self.installed.as_mut() else {
                return Found::Waiting;
            };
            let blocked = self.blocked.clone();
            let was_waiting = matches!(asked, Asked::Waiting(_));
            poll(asked, |scanned| {
                Found::Ready(installed_of(scanned, &blocked))
            });
            if let Asked::Done(Found::Ready(installed)) = asked {
                // Once, when the scan's answer comes (this is asked every frame).
                let listed = if was_waiting {
                    installed.plugins.as_slice()
                } else {
                    &[]
                };
                for listed in listed {
                    log::info!(
                        target: "gscore_app::plugins",
                        "found {} '{}' by {} ({}) in {}",
                        listed.format.label(),
                        listed.name,
                        listed.vendor,
                        listed.id,
                        listed.library.display()
                    );
                }
                let problems = if was_waiting {
                    installed.problems.as_slice()
                } else {
                    &[]
                };
                for problem in problems {
                    log::warn!(target: "gscore_app::plugins", "{problem}");
                }
                // A library that crashed goes on the blocklist once; the app writes it
                // into the settings on its next update.
                if !installed.crashed.is_empty() {
                    for path in std::mem::take(&mut installed.crashed) {
                        if !self.blocked.contains(&path) {
                            self.blocked.push(path.clone());
                            self.pending_blocked.push(path.clone());
                        }
                        if !installed.blocked.contains(&path) {
                            installed.blocked.push(path);
                        }
                    }
                }
            }
            match asked {
                Asked::Done(Found::Ready(installed)) => Found::Ready(installed),
                Asked::Done(Found::Failed(error)) => Found::Failed(error.clone()),
                Asked::Waiting(_) | Asked::Done(Found::Waiting) => Found::Waiting,
            }
        }

        /// Looks for installed plugins again on the next [`Self::installed`].
        pub(crate) fn rescan(&mut self) {
            self.installed = None;
        }
    }

    /// Takes the answer of `asked` if it came.
    fn poll<T, A>(asked: &mut Asked<T, A>, answer: impl FnOnce(A) -> Found<T>) {
        if let Asked::Waiting(receiver) = asked {
            match receiver.try_recv() {
                Ok(value) => *asked = Asked::Done(answer(value)),
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => {
                    *asked = Asked::Done(Found::Failed("the plugin request stopped".into()));
                }
            }
        }
    }

    fn installed_of(scanned: Scanned, blocked: &[PathBuf]) -> Installed {
        let mut installed = Installed {
            blocked: blocked.to_vec(),
            ..Installed::default()
        };
        for (library, found) in scanned {
            match found {
                Ok(plugins) => installed
                    .plugins
                    .extend(plugins.into_iter().map(|info| Listed {
                        library: library.clone(),
                        format: info.format,
                        id: info.id,
                        name: info.name,
                        vendor: info.vendor,
                        version: info.version,
                        features: info.features,
                    })),
                Err(PluginError::Crashed { path, .. }) => installed.crashed.push(path),
                Err(error) => installed.problems.push(error.to_string()),
            }
        }
        installed
            .plugins
            .sort_by_cached_key(|listed| (listed.name.to_lowercase(), listed.id.clone()));
        installed
    }

    /// `folders` (the user's), then the standard plugin folders when `standard`.
    fn search_dirs(folders: &[PathBuf], standard: bool) -> Vec<PathBuf> {
        let mut dirs = folders.to_vec();
        if standard {
            dirs.extend(gscore_plugin::default_dirs());
        }
        dirs
    }

    /// Why a block's editor cannot open: plugins are off, the plugin could not start (or
    /// crashed or hung; `problem` says why), or no chain has started it yet.
    fn not_running(enabled: bool, problem: Option<String>) -> String {
        if !enabled {
            return "plugins are off: switch them on in Settings › Audio I/O".into();
        }
        match problem {
            Some(why) => format!("the plugin is not running: {why}"),
            None => "the plugin has not started yet (play once)".into(),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_block_not_given_to_the_synthesizer_yet_is_still_starting() {
            let mut plugins = Plugins::default();
            let owner = Owner::track(0, 1);
            // Plugins off: nothing starts, the editor says so.
            assert!(!plugins.starting(owner));
            plugins.set_enabled(true);
            // No chain holds it yet, or one does but its host has not started.
            assert!(plugins.starting(owner));
            let block = PluginBlock {
                library: PathBuf::from("/plugins/reverb.clap"),
                id: "com.example.reverb".into(),
                ..PluginBlock::default()
            };
            assert!(plugins.block_kind(&block, Some(owner)).is_some());
            assert!(plugins.starting(owner));
        }

        #[test]
        fn the_editor_says_why_the_plugin_is_not_running() {
            assert!(not_running(false, None).contains("plugins are off"));
            assert_eq!(
                not_running(true, Some("cannot start the plugin host: denied".into())),
                "the plugin is not running: cannot start the plugin host: denied"
            );
            assert!(not_running(true, None).contains("play once"));
            // A block never placed in a playing chain has no control yet.
            let plugins = Plugins::default();
            let refused = plugins.open_editor(Owner::track(0, 0), "Reverb", 1.0, None);
            assert!(refused.unwrap_err().contains("plugins are off"));
        }

        #[test]
        fn the_users_folders_come_before_the_standard_ones() {
            let mine = vec![PathBuf::from("/my/plugins")];
            let dirs = search_dirs(&mine, true);
            assert_eq!(dirs.first(), Some(&PathBuf::from("/my/plugins")));
            assert!(
                dirs.len() > 1,
                "the standard folders follow: {}",
                dirs.len()
            );
            // A test searches only the folders it was given (what this machine has
            // installed must not change what a test sees).
            let mut plugins = Plugins::default();
            plugins.set_folders(mine);
            assert_eq!(plugins.search_dirs(), vec![PathBuf::from("/my/plugins")]);
            // The same list twice is no change; another one looks again.
            plugins.installed = Some(Asked::Done(Found::Ready(Installed::default())));
            plugins.set_folders(vec![PathBuf::from("/my/plugins")]);
            assert!(plugins.installed.is_some());
            plugins.set_folders(vec![PathBuf::from("/other/plugins")]);
            assert!(plugins.installed.is_none());
        }

        #[test]
        fn every_chain_has_its_own_plugin_control() {
            let mut plugins = Plugins::default();
            plugins.set_enabled(true);
            let block = PluginBlock {
                library: PathBuf::from("/plugins/reverb.clap"),
                id: "com.example.reverb".into(),
                ..PluginBlock::default()
            };
            let owners = [
                Owner::track(0, 2),
                Owner::drum_part(0, 1, 2),
                Owner::bus(gscore_audio::Bus::Reverb, 0),
                Owner::master(2),
            ];
            for owner in owners {
                assert!(
                    plugins.block_kind(&block, Some(owner)).is_some(),
                    "{owner:?}"
                );
            }
            assert_eq!(plugins.controls.len(), 4, "one control per chain");
        }

        #[test]
        fn a_crashed_library_is_blocked_once_and_not_a_problem() {
            let path = PathBuf::from("/plugins/crashy.clap");
            let scanned = vec![(
                path.clone(),
                Err(PluginError::Crashed {
                    path: path.clone(),
                    reason: "signal 11".into(),
                }),
            )];
            let installed = installed_of(scanned, &[]);
            assert!(installed.problems.is_empty(), "not a plain open problem");
            assert_eq!(installed.crashed, vec![path.clone()]);
            // The caller adds it to the blocklist; the settings list is what the window
            // shows next time.
            let shown = installed_of(Vec::new(), std::slice::from_ref(&path));
            assert_eq!(shown.blocked, vec![path]);
        }

        #[test]
        fn a_scan_crash_reaches_the_blocklist_once() {
            let path = PathBuf::from("/plugins/crashy.clap");
            let scanned = vec![(
                path.clone(),
                Err(PluginError::Crashed {
                    path: path.clone(),
                    reason: "signal 11".into(),
                }),
            )];
            let mut plugins = Plugins {
                installed: Some(Asked::Done(Found::Ready(installed_of(scanned, &[])))),
                ..Plugins::default()
            };
            // The scan completed: the caller is told once, and the window shows it blocked.
            let shown = match plugins.installed() {
                Found::Ready(installed) => installed.blocked.clone(),
                _ => Vec::new(),
            };
            assert_eq!(shown, vec![path.clone()]);
            assert_eq!(plugins.take_newly_blocked(), vec![path.clone()]);
            assert!(plugins.take_newly_blocked().is_empty());
            assert!(plugins.blocked.contains(&path));
        }

        #[test]
        fn the_blocklist_change_looks_for_plugins_again() {
            let mut plugins = Plugins {
                installed: Some(Asked::Done(Found::Ready(Installed::default()))),
                ..Plugins::default()
            };
            plugins.set_blocked(vec![PathBuf::from("/plugins/crashy.clap")]);
            assert!(plugins.installed.is_none());
            plugins.installed = Some(Asked::Done(Found::Ready(Installed::default())));
            plugins.set_blocked(vec![PathBuf::from("/plugins/crashy.clap")]);
            assert!(plugins.installed.is_some(), "the same list is no change");
            plugins
                .pending_blocked
                .push(PathBuf::from("/plugins/crashy.clap"));
            assert_eq!(
                plugins.take_newly_blocked(),
                vec![PathBuf::from("/plugins/crashy.clap")]
            );
            assert!(plugins.take_newly_blocked().is_empty());
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::path::PathBuf;

    use gscore_guitar::BlockKind;

    use super::{Found, Installed, Owner, PluginBlock};

    /// The browser has no plugins: plugins stay off.
    #[derive(Debug, Default)]
    pub(crate) struct Plugins;

    /// An export plays none either.
    #[derive(Debug, Clone, Default)]
    pub(crate) struct ExportPlugins;

    impl Plugins {
        pub(crate) fn enabled(&self) -> bool {
            false
        }

        pub(crate) fn set_enabled(&mut self, _enabled: bool) {}

        pub(crate) fn set_folders(&mut self, _folders: Vec<PathBuf>) {}

        pub(crate) fn set_blocked(&mut self, _blocked: Vec<PathBuf>) {}

        pub(crate) fn take_newly_blocked(&mut self) -> Vec<PathBuf> {
            Vec::new()
        }

        pub(crate) fn search_dirs(&self) -> Vec<PathBuf> {
            Vec::new()
        }

        pub(crate) fn block_kind(
            &mut self,
            _block: &PluginBlock,
            _owner: Option<Owner>,
        ) -> Option<BlockKind> {
            None
        }

        pub(crate) fn instrument_source(
            &mut self,
            _block: &PluginBlock,
            _owner: Option<Owner>,
        ) -> Option<std::sync::Arc<dyn gscore_audio::InstrumentSource>> {
            None
        }

        pub(crate) fn take_exported(&mut self) -> ExportPlugins {
            ExportPlugins
        }

        pub(crate) fn set_values(&self, _owner: Owner, _values: &[(u32, f64)]) {}

        pub(crate) fn problem(&self, _owner: Owner) -> Option<String> {
            Some("plugins are not available in the browser".into())
        }

        pub(crate) fn open_editor(
            &self,
            _owner: Owner,
            _title: &str,
            _scale: f64,
            _parent: Option<u64>,
        ) -> Result<(), String> {
            Err("plugins are not available in the browser".into())
        }

        pub(crate) fn latency(&self, _owner: Owner) -> u32 {
            0
        }

        pub(crate) fn starting(&self, _owner: Owner) -> bool {
            false
        }

        pub(crate) fn close_editor(&self, _owner: Owner) {}

        pub(crate) fn editor(&self, _owner: Owner) -> Result<bool, String> {
            Ok(false)
        }

        pub(crate) fn take_states(&self) -> Vec<(Owner, Vec<u8>)> {
            Vec::new()
        }

        pub(crate) fn request_states(&self, _wait: std::time::Duration) {}

        pub(crate) fn ask_states(&self) -> Vec<()> {
            Vec::new()
        }

        pub(crate) fn installed(&mut self) -> Found<&Installed> {
            Found::Failed("plugins are not available in the browser".into())
        }

        pub(crate) fn rescan(&mut self) {}
    }
}
