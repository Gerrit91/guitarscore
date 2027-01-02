//! The Sound chain window's Plugin block (M24): choosing one of the plugins installed on
//! this computer, then its own editor, its Mix and why it does not play. Its settings are
//! set in its own editor only (2026-12-01: the parameters as sliders here were read in a
//! host process of their own after every change in the editor, and the editor is what
//! people use). What the plugin thread knows is read before the window is drawn
//! ([`PluginPanel`]), so drawing never waits for it.

use egui::RichText;

use crate::chain_settings::{BlockChoice, ChainSetting, DrumPart};
use crate::plugins::{Found, Installed, Owner};

use super::GuitarScoreApp;
use super::style;

/// What the window shows of the Plugin block in its selected place.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PluginPanel {
    pub(super) place: usize,
    /// Why it does not play, if it does not.
    problem: Option<String>,
    /// Frames its sound comes out late, once it runs (0 before).
    latency: u32,
    /// The installed effects (while choosing).
    installed: Option<Found<Installed>>,
    /// The plugins the user hid from the chooser (their `library#id` keys).
    hidden: Vec<String>,
    /// Plugins are switched off in the settings.
    off: bool,
    /// Whether the plugin's own editor is open, or why it could not open.
    editor: Result<bool, String>,
    /// A track's instrument (the chooser lists instruments, and there is no Mix knob).
    instrument: bool,
}

impl PluginPanel {
    /// Whether an answer of the plugin thread is still to come (the window redraws until
    /// it is there).
    pub(super) fn waiting(&self) -> bool {
        matches!(self.installed, Some(Found::Waiting))
            // An editor asked for: its answer comes from the host.
            || self.editor == Ok(true)
    }
}

/// The undo step a plugin's last settings report made or continued: in tab `tab`, the
/// step `id`, from the block at `owner`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct PluginStateStep {
    tab: usize,
    owner: Owner,
    id: u64,
}

/// What the view changed.
#[derive(Debug, Default)]
pub(super) struct PluginEdit {
    /// The chain with the block changed.
    pub(super) chain: Option<ChainSetting>,
    /// Look for installed plugins again.
    pub(super) rescan: bool,
    /// Show the list of plugins (true) or the chosen one's parameters again (false).
    pub(super) choosing: Option<bool>,
    /// Start the plugin again (it crashed, hung or could not start).
    pub(super) restart: bool,
    /// Open (true) or close (false) the plugin's own editor.
    pub(super) editor: Option<bool>,
    /// Show the window with every found plugin (and the folders, and hiding).
    pub(super) manage: bool,
}

impl GuitarScoreApp {
    /// Settings changed in the plugins' own editors: each goes into its track's tone, the
    /// running plugin kept as it is. One undo step per plugin while nothing else is
    /// edited: a report that follows the same plugin's last one continues its step
    /// (2026-12-01: Padshop reported new settings every second its editor was open, each
    /// its own step, and flooded the history).
    pub(super) fn take_plugin_states(&mut self) {
        let states = self.playback.plugins().take_states();
        self.apply_plugin_states(states);
    }

    /// [`Self::take_plugin_states`] for the reports `states` (block, its settings).
    fn apply_plugin_states(&mut self, states: Vec<(Owner, Vec<u8>)>) {
        for (owner, state) in states {
            let newest = self.newest_undo_id();
            self.plugin_state_merge = newest.is_some_and(|id| {
                self.plugin_state_step
                    == Some(PluginStateStep {
                        tab: self.active,
                        owner,
                        id,
                    })
            });
            let merging = self.plugin_state_merge;
            self.take_plugin_state(owner, &state);
            self.plugin_state_merge = false;
            let after = self.newest_undo_id();
            // A new step, or the one continued: the next report of this plugin joins it.
            if merging || after != newest {
                self.plugin_state_step = after.map(|id| PluginStateStep {
                    tab: self.active,
                    owner,
                    id,
                });
            }
        }
    }

    /// The autosave of plugin settings: no plugin reports its settings while its editor
    /// is open (DAWs take them when they save), so the plugins with an open editor are
    /// asked at the autosave interval; what they answer goes into the song, and with it
    /// into the recovery journal. Nothing with the autosave off.
    pub(super) fn ask_plugin_states_for_autosave(&mut self, ctx: &egui::Context) {
        let every = self.settings.autosave_seconds;
        if every == 0 {
            return;
        }
        let every = std::time::Duration::from_secs(every);
        if self
            .plugin_states_asked
            .is_some_and(|asked| asked.elapsed() < every)
        {
            return;
        }
        self.plugin_states_asked = Some(crate::Instant::now());
        if !self.playback.plugins().ask_states().is_empty() {
            // The answers come in a moment; the next check, after the interval.
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
            ctx.request_repaint_after(every);
        }
    }

    /// Takes the settings of every plugin whose editor is open before the song is saved:
    /// asked and waited for (at most a second), then into the song.
    pub(super) fn take_plugin_states_before_saving(&mut self) {
        self.playback
            .plugins()
            .request_states(std::time::Duration::from_secs(1));
        self.take_plugin_states();
    }

    /// The id of the open document's newest undo step.
    fn newest_undo_id(&self) -> Option<u64> {
        self.tabs
            .get(self.active)
            .and_then(|tab| tab.document.editor().undo_ids().last())
    }

    /// One plugin's changed settings `state` into its block.
    fn take_plugin_state(&mut self, owner: Owner, state: &[u8]) {
        if let Owner::Master { place } = owner {
            let mut chain = self.song_master_chain();
            let Some(plugin) = chain
                .blocks
                .get_mut(place)
                .and_then(|block| block.plugin.as_mut())
            else {
                return;
            };
            let encoded = crate::base64::encode(state);
            if plugin.state == encoded {
                return;
            }
            plugin.state.clone_from(&encoded);
            plugin.values.clear();
            self.playback.accept_master_plugin_state(place, &encoded);
            self.set_song_master_chain(chain);
            return;
        }
        if let Owner::Recording { place } = owner {
            let mut chain = self.recording_chain();
            let Some(plugin) = chain
                .blocks
                .get_mut(place)
                .and_then(|block| block.plugin.as_mut())
            else {
                return;
            };
            let encoded = crate::base64::encode(state);
            if plugin.state == encoded {
                return;
            }
            plugin.state.clone_from(&encoded);
            plugin.values.clear();
            self.playback.accept_recording_plugin_state(place, &encoded);
            self.set_recording_chain(chain);
            return;
        }
        if let Owner::DrumPart { track, part, place } = owner {
            let Some(part) = DrumPart::at(part) else {
                return;
            };
            let mut own = self.track_drum_part(track, part);
            let Some(plugin) = own
                .chain
                .blocks
                .get_mut(place)
                .and_then(|block| block.plugin.as_mut())
            else {
                return;
            };
            let encoded = crate::base64::encode(state);
            if plugin.state == encoded {
                return;
            }
            plugin.state.clone_from(&encoded);
            plugin.values.clear();
            self.playback
                .accept_drum_part_plugin_state(track, part.index(), place, &encoded);
            self.set_track_drum_part(track, part, Some(own), true);
            return;
        }
        if let Owner::Instrument { track } = owner {
            let Some(mut plugin) = self.track_player(track).and_then(|p| p.instrument) else {
                return;
            };
            let encoded = crate::base64::encode(state);
            if plugin.state == encoded {
                return;
            }
            plugin.state.clone_from(&encoded);
            plugin.values.clear();
            self.playback.accept_instrument_state(track, &encoded);
            self.set_track_instrument(track, Some(plugin));
            return;
        }
        let Owner::Track { track, place } = owner else {
            return;
        };
        let Some(player) = self.track_player(track) else {
            return;
        };
        let kind = match player.engine {
            gscore_play::TrackEngine::Modelled(kind) => kind,
            _ => player.preset_kind.unwrap_or(gscore_play::StringKind::Steel),
        };
        let mut tone = self.track_chain_tone(track, &player, kind);
        let Some(plugin) = tone
            .chain
            .blocks
            .get_mut(place)
            .and_then(|block| block.plugin.as_mut())
        else {
            return;
        };
        let encoded = crate::base64::encode(state);
        if plugin.state == encoded {
            return;
        }
        // The settings hold every parameter: none is set apart any more.
        plugin.state.clone_from(&encoded);
        plugin.values.clear();
        self.playback.accept_plugin_state(track, place, &encoded);
        self.set_track_tone(track, tone);
    }

    /// Libraries that crashed while they were scanned go on the settings' blocklist
    /// (once), so the next scan does not open them again. The Found plugins window can
    /// allow one again.
    pub(super) fn collect_blocked_plugins(&mut self) {
        let crashed = self.playback.plugins().take_newly_blocked();
        if crashed.is_empty() {
            return;
        }
        for library in crashed {
            if !self.settings.blocked_plugin_libraries.contains(&library) {
                self.settings.blocked_plugin_libraries.push(library);
            }
        }
        self.settings.sanitize();
        self.save_settings();
        self.playback
            .plugins()
            .set_blocked(self.settings.blocked_plugin_libraries.clone());
    }

    /// What the plugin thread knows of the Plugin block at `place` of `track`'s chain
    /// `chain`; `choosing`: the list of plugins is asked for. `None` if the place holds
    /// another block.
    pub(super) fn plugin_panel(
        &mut self,
        owner: Owner,
        chain: &ChainSetting,
        place: usize,
        choosing: bool,
    ) -> Option<PluginPanel> {
        let block = chain.blocks.get(place)?;
        if block.choice != BlockChoice::Plugin {
            return None;
        }
        let off = !self.playback.plugins_enabled();
        let plugins = self.playback.plugins();
        let choosing = choosing || block.plugin.is_none();
        let installed = (choosing && !off).then(|| plugins.installed().cloned_found());
        let latency = if off { 0 } else { plugins.latency(owner) };
        let problem = (!off).then(|| plugins.problem(owner)).flatten();
        let editor = plugins.editor(owner);
        let hidden = self.settings.hidden_plugins.clone();
        Some(PluginPanel {
            place,
            problem,
            latency,
            installed,
            hidden,
            off,
            editor,
            instrument: matches!(owner, Owner::Instrument { .. }),
        })
    }
}

/// A borrowed answer as an owned one (the panel outlives this frame's borrow).
trait ClonedFound<T> {
    fn cloned_found(self) -> Found<T>;
}

impl<T: Clone> ClonedFound<T> for Found<&T> {
    fn cloned_found(self) -> Found<T> {
        match self {
            Found::Waiting => Found::Waiting,
            Found::Ready(value) => Found::Ready(value.clone()),
            Found::Failed(error) => Found::Failed(error),
        }
    }
}

/// The Plugin block's view: the list to choose from, or the chosen plugin with its editor
/// button, its Mix and its state.
/// `filter` is the text typed into the filter (kept by the window).
pub(super) fn show(
    ui: &mut egui::Ui,
    chain: &ChainSetting,
    panel: &PluginPanel,
    filter: &mut String,
) -> PluginEdit {
    let mut edit = PluginEdit::default();
    let Some(block) = chain.blocks.get(panel.place) else {
        return edit;
    };
    let tokens = style::tokens(ui);
    if panel.off {
        ui.label(RichText::new(block.plugin.as_ref().map_or("Plugin", |p| &p.name)).strong());
        ui.label(
            RichText::new(if panel.instrument {
                "Plugins are off: the MIDI synth plays this track. Switch on \"Plugins (CLAP, \
                 VST3)\" in Settings › Audio I/O to hear the plugin."
            } else {
                "Plugins are off: this place passes the sound unchanged. Switch on \"Plugins \
                 (CLAP, VST3)\" in Settings › Audio I/O to hear it."
            })
            .weak(),
        );
        return edit;
    }
    if let Some(installed) = &panel.installed {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(if panel.instrument {
                    "Choose an instrument"
                } else {
                    "Choose a plugin"
                })
                .strong(),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if block.plugin.is_some() && ui.button("Back").clicked() {
                    edit.choosing = Some(false);
                }
                if ui
                    .button("Look again")
                    .on_hover_text("Look for installed plugins again (after installing one)")
                    .clicked()
                {
                    edit.rescan = true;
                }
                if ui
                    .button("Found plugins…")
                    .on_hover_text(
                        "Every plugin found, where it is, and hiding the ones you do not use",
                    )
                    .clicked()
                {
                    edit.manage = true;
                }
            });
        });
        filter_field(ui, filter, "Filter plugins");
        match installed {
            Found::Waiting => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Looking for installed plugins…").weak());
                });
            }
            Found::Failed(error) => {
                ui.label(RichText::new(error).color(tokens.mute));
            }
            Found::Ready(installed) => {
                if let Some(listed) =
                    plugin_list(ui, installed, filter, &panel.hidden, panel.instrument)
                {
                    let mut new_chain = chain.clone();
                    if let Some(slot) = new_chain.blocks.get_mut(panel.place) {
                        slot.plugin = Some(Box::new(listed.block()));
                    }
                    edit.chain = Some(new_chain);
                    edit.choosing = Some(false);
                    filter.clear();
                }
            }
        }
        return edit;
    }
    let Some(plugin) = &block.plugin else {
        return edit;
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(&plugin.name).strong());
        if !plugin.vendor.is_empty() {
            ui.label(RichText::new(&plugin.vendor).weak());
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .button("Change…")
                .on_hover_text("Put another plugin in this place")
                .clicked()
            {
                edit.choosing = Some(true);
                filter.clear();
            }
            // The plugin's own editor, in a window of its own beside GuitarScore's.
            let open = matches!(panel.editor, Ok(true));
            let label = if open { "Close editor" } else { "Open editor" };
            if ui
                .button(label)
                .on_hover_text(
                    "The plugin's own window, with everything it offers (models, impulse \
                     responses, presets). What you set there is kept with the tone.",
                )
                .clicked()
            {
                edit.editor = Some(!open);
            }
            if !plugin.values.is_empty()
                && ui
                    .button("Reset")
                    .on_hover_text(
                        "Parameters set with this block's sliders (in an earlier version) \
                         back to the plugin's own settings",
                    )
                    .clicked()
            {
                let mut new_chain = chain.clone();
                if let Some(slot) = new_chain.blocks.get_mut(panel.place)
                    && let Some(plugin) = &mut slot.plugin
                {
                    plugin.values.clear();
                }
                edit.chain = Some(new_chain);
            }
        });
    });
    if !panel.instrument
        && let Some(changed) = mix_knob(ui, chain, panel.place)
    {
        edit.chain = Some(changed);
    }
    if let Err(why) = &panel.editor {
        ui.label(RichText::new(format!("Its editor could not open: {why}")).color(tokens.mute));
    }
    if let Some(problem) = &panel.problem {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(problem).color(tokens.mute));
            if ui
                .button("Restart")
                .on_hover_text("Start the plugin again (its settings as saved)")
                .clicked()
            {
                edit.restart = true;
            }
        });
    }
    if panel.latency > 0 {
        ui.label(
            RichText::new(format!("Latency {} samples", panel.latency))
                .small()
                .weak(),
        );
    }
    edit
}

/// The block's Mix knob: how much of the plugin is heard against the dry sound (1, only
/// the plugin, as a plugin plays by default). The chain with the new mix, if it moved.
fn mix_knob(ui: &mut egui::Ui, chain: &ChainSetting, place: usize) -> Option<ChainSetting> {
    let block = chain.blocks.get(place)?;
    let mut mix = block.mix;
    let moved = ui
        .horizontal(|ui| {
            super::string_sound::round_knob(
                ui,
                &mut mix,
                gscore_guitar::knob_ranges::MIX,
                "Mix",
                "",
                1.0,
                false,
                "How much of the plugin is heard: 1 only the plugin, 0.5 the dry sound \
                 blended back in, 0 only the dry sound. The dry sound waits as long as the \
                 plugin's latency, so the two stay together.",
            )
            .changed
        })
        .inner;
    if !moved {
        return None;
    }
    let mut changed = chain.clone();
    let slot = changed.blocks.get_mut(place)?;
    slot.mix = mix.clamp(
        gscore_guitar::knob_ranges::MIX.0,
        gscore_guitar::knob_ranges::MIX.1,
    );
    Some(changed)
}

/// A one-line filter with a clear button.
fn filter_field(ui: &mut egui::Ui, filter: &mut String, label: &str) {
    ui.horizontal(|ui| {
        let edit = ui.add(
            egui::TextEdit::singleline(filter)
                .hint_text("Filter")
                .desired_width(200.0),
        );
        ui.ctx()
            .accesskit_node_builder(edit.id, |node| node.set_label(label));
        if !filter.is_empty() && ui.small_button("×").clicked() {
            filter.clear();
        }
    });
}

/// The installed effects as a list; the one clicked.
fn plugin_list(
    ui: &mut egui::Ui,
    installed: &Installed,
    filter: &str,
    hidden: &[String],
    instruments: bool,
) -> Option<crate::plugins::Listed> {
    let mode = super::plugin_list::TableMode::Choose { instruments };
    let any = installed.plugins.iter().any(|listed| {
        (if instruments {
            listed.is_instrument()
        } else {
            listed.is_effect()
        }) && !hidden.contains(&listed.key())
    });
    if !any {
        let blocked = if installed.blocked.is_empty() {
            String::new()
        } else {
            format!(
                " {} plugin {} blocked after crashing while scanned (Found plugins…).",
                installed.blocked.len(),
                if installed.blocked.len() == 1 {
                    "library is"
                } else {
                    "libraries are"
                },
            )
        };
        let kind = if instruments {
            "instruments"
        } else {
            "effects"
        };
        ui.label(
            RichText::new(format!(
                "No {kind} are installed (or all are hidden): put .clap or .vst3 plugins \
                 in a plugin folder from Settings › Audio I/O, then Look again.{blocked}"
            ))
            .weak(),
        );
    }
    let chosen = if any {
        super::plugin_list::plugin_table(ui, installed, hidden, filter, mode).chosen
    } else {
        None
    };
    for problem in &installed.problems {
        ui.label(RichText::new(problem).small().weak());
    }
    chosen
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugins_stream_of_settings_is_one_undo_step() {
        use crate::chain_settings::PluginBlock;
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            crate::Keymap::default(),
            None,
            crate::Settings::default(),
            None,
        );
        let song = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 2).unwrap();
        app.push_tab(crate::document::Document::new(
            std::path::PathBuf::from("/tmp/pad.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        let steps =
            |app: &GuitarScoreApp| app.tabs[app.active].document.editor().undo_ids().count();
        let instrument = Owner::instrument(0);
        app.set_track_instrument(
            0,
            Some(PluginBlock {
                name: "Pad".into(),
                ..PluginBlock::default()
            }),
        );
        assert_eq!(steps(&app), 1, "the instrument chosen");
        // A plugin reporting new settings every second (Padshop with its editor open).
        for second in 1..=5_u8 {
            app.apply_plugin_states(vec![(instrument, vec![second])]);
        }
        assert_eq!(steps(&app), 2, "its reports are one step");
        let kept = |app: &GuitarScoreApp| {
            app.track_player(0)
                .and_then(|player| player.instrument)
                .map(|plugin| plugin.state)
        };
        assert_eq!(
            kept(&app),
            Some(crate::base64::encode(&[5])),
            "the latest kept"
        );
        // Another edit in between: the next report is a step of its own.
        app.set_track_instrument(
            0,
            Some(PluginBlock {
                name: "Pad 2".into(),
                state: crate::base64::encode(&[5]),
                ..PluginBlock::default()
            }),
        );
        app.apply_plugin_states(vec![(instrument, vec![6])]);
        assert_eq!(steps(&app), 4);
        // Undo takes the whole stream back at once.
        app.apply_command(gscore_edit::Command::Undo, false);
        app.apply_command(gscore_edit::Command::Undo, false);
        app.apply_command(gscore_edit::Command::Undo, false);
        assert_eq!(
            kept(&app),
            Some(String::new()),
            "back to before the reports"
        );
    }

    #[test]
    fn a_chosen_plugin_offers_its_editor_not_its_parameters() {
        use crate::chain_settings::{BlockSetting, PluginBlock};
        use egui_kittest::kittest::Queryable as _;

        let mut chain = ChainSetting::default();
        let mut block = BlockSetting::of(BlockChoice::Plugin);
        block.plugin = Some(Box::new(PluginBlock {
            name: "Hall".into(),
            ..PluginBlock::default()
        }));
        if let Some(slot) = chain.blocks.get_mut(1) {
            *slot = block;
        }
        let panel = PluginPanel {
            place: 1,
            problem: None,
            latency: 0,
            installed: None,
            hidden: Vec::new(),
            off: false,
            editor: Ok(false),
            instrument: false,
        };
        // Nothing to wait for: the settings are the plugin's own editor's.
        assert!(!panel.waiting());
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 300.0))
            .build_ui_state(
                move |ui, edited: &mut Option<bool>| {
                    let mut filter = String::new();
                    if let Some(open) = show(ui, &chain, &panel, &mut filter).editor {
                        *edited = Some(open);
                    }
                },
                None,
            );
        harness.run();
        assert!(
            harness
                .query_by_label_contains("Asking the plugin")
                .is_none()
        );
        harness.get_by_label("Open editor").click();
        harness.run();
        assert_eq!(*harness.state(), Some(true), "the editor is asked to open");
    }

    #[test]
    fn the_mix_knob_blends_a_plugin_with_the_dry_sound() {
        use crate::chain_settings::{BlockSetting, PluginBlock};
        use egui_kittest::kittest::Queryable as _;

        let mut chain = ChainSetting::default();
        let mut block = BlockSetting::of(BlockChoice::Plugin);
        block.plugin = Some(Box::new(PluginBlock {
            name: "Hall".into(),
            ..PluginBlock::default()
        }));
        if let Some(slot) = chain.blocks.get_mut(1) {
            *slot = block;
        }
        // A plugin plays alone (as before there was a Mix knob) until it is turned.
        assert!(
            chain
                .blocks
                .get(1)
                .is_some_and(|b| (b.mix - 1.0).abs() < 1e-6)
        );
        let panel = PluginPanel {
            place: 1,
            problem: None,
            latency: 0,
            installed: None,
            hidden: Vec::new(),
            off: false,
            editor: Ok(false),
            instrument: false,
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(700.0, 300.0))
            .build_ui_state(
                move |ui, edited: &mut Option<ChainSetting>| {
                    let base = edited.clone().unwrap_or_else(|| chain.clone());
                    let mut filter = String::new();
                    if let Some(changed) = show(ui, &base, &panel, &mut filter).chain {
                        *edited = Some(changed);
                    }
                },
                None,
            );
        harness.run();
        harness.get_by_label("Mix value").click();
        harness.run();
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        harness.get_by_label("Mix value").type_text("0.4");
        harness.run();
        harness.key_press(egui::Key::Enter);
        harness.run();
        let mix = harness
            .state()
            .as_ref()
            .and_then(|chain| chain.blocks.get(1))
            .map(|block| block.mix);
        assert!(mix.is_some_and(|mix| (mix - 0.4).abs() < 1e-6), "{mix:?}");
    }
}
