//! The Sound chain window's Plugin block (M24, experimental): choosing one of the CLAP
//! effects installed on this computer, then its parameters as sliders in GuitarScore's
//! own style (with a filter for plugins with many). What the plugin thread knows is read
//! before the window is drawn ([`PluginPanel`]), so drawing never waits for it.

use egui::{RichText, vec2};

use crate::chain_settings::{BlockChoice, ChainSetting, DrumPart};
use crate::plugins::{Found, Installed, Owner, PluginView};

use super::GuitarScoreApp;
use super::style;

/// Above this many parameters, the view offers a filter.
const FILTER_FROM: usize = 8;
/// The height of the plugin list and of the parameters, scrolled beyond.
const LIST_HEIGHT: f32 = 260.0;
/// A parameter slider's width.
const SLIDER_WIDTH: f32 = 260.0;
/// The space between two parameters' rows.
const ROW_GAP: f32 = 4.0;

/// What the window shows of the Plugin block in its selected place.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct PluginPanel {
    pub(super) place: usize,
    /// Why it does not play, if it does not.
    problem: Option<String>,
    /// Its parameters (when a plugin is chosen and the list is not asked for).
    view: Option<Found<PluginView>>,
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
        matches!(self.view, Some(Found::Waiting))
            || matches!(self.installed, Some(Found::Waiting))
            // An editor asked for: its answer comes from the host.
            || self.editor == Ok(true)
    }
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
    /// Settings changed in the plugins' own editors: each goes into its track's tone (one
    /// undo step), the running plugin kept as it is.
    pub(super) fn take_plugin_states(&mut self) {
        for (owner, state) in self.playback.plugins().take_states() {
            if let Owner::Master { place } = owner {
                let mut chain = self.song_master_chain();
                let Some(plugin) = chain
                    .blocks
                    .get_mut(place)
                    .and_then(|block| block.plugin.as_mut())
                else {
                    continue;
                };
                let encoded = crate::base64::encode(&state);
                if plugin.state == encoded {
                    continue;
                }
                plugin.state.clone_from(&encoded);
                plugin.values.clear();
                self.playback.accept_master_plugin_state(place, &encoded);
                self.set_song_master_chain(chain);
                continue;
            }
            if let Owner::DrumPart { track, part, place } = owner {
                let Some(part) = DrumPart::at(part) else {
                    continue;
                };
                let mut own = self.track_drum_part(track, part);
                let Some(plugin) = own
                    .chain
                    .blocks
                    .get_mut(place)
                    .and_then(|block| block.plugin.as_mut())
                else {
                    continue;
                };
                let encoded = crate::base64::encode(&state);
                if plugin.state == encoded {
                    continue;
                }
                plugin.state.clone_from(&encoded);
                plugin.values.clear();
                self.playback
                    .accept_drum_part_plugin_state(track, part.index(), place, &encoded);
                self.set_track_drum_part(track, part, Some(own), true);
                continue;
            }
            if let Owner::Instrument { track } = owner {
                let Some(mut plugin) = self.track_player(track).and_then(|p| p.instrument) else {
                    continue;
                };
                let encoded = crate::base64::encode(&state);
                if plugin.state == encoded {
                    continue;
                }
                plugin.state.clone_from(&encoded);
                plugin.values.clear();
                self.playback.accept_instrument_state(track, &encoded);
                self.set_track_instrument(track, Some(plugin));
                continue;
            }
            let Owner::Track { track, place } = owner else {
                continue;
            };
            let Some(player) = self.track_player(track) else {
                continue;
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
                continue;
            };
            let encoded = crate::base64::encode(&state);
            if plugin.state == encoded {
                continue;
            }
            // The settings hold every parameter: none is set apart any more.
            plugin.state.clone_from(&encoded);
            plugin.values.clear();
            self.playback.accept_plugin_state(track, place, &encoded);
            self.set_track_tone(track, tone);
        }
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
        let view = match (&block.plugin, choosing || off) {
            (Some(plugin), false) => Some(plugins.view(plugin).cloned_found()),
            _ => None,
        };
        let problem = (!off).then(|| plugins.problem(owner)).flatten();
        let editor = plugins.editor(owner);
        let hidden = self.settings.hidden_plugins.clone();
        Some(PluginPanel {
            place,
            problem,
            view,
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

/// The Plugin block's view: the list to choose from, or the chosen plugin's parameters.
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
                    .on_hover_text("Every parameter back to the plugin's saved settings")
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
    match &panel.view {
        None | Some(Found::Waiting) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new("Asking the plugin for its parameters…").weak());
            });
        }
        Some(Found::Failed(error)) => {
            ui.label(RichText::new(error).color(tokens.mute));
        }
        Some(Found::Ready(view)) => {
            if view.latency > 0 {
                ui.label(
                    RichText::new(format!("Latency {} samples", view.latency))
                        .small()
                        .weak(),
                );
            }
            if view.params.is_empty() {
                ui.label(RichText::new("This plugin has no parameters to set here.").weak());
                return edit;
            }
            if view.params.len() > FILTER_FROM {
                filter_field(ui, filter, "Filter parameters");
            }
            let mut values = plugin.clone();
            if params(ui, view, &mut values, filter) {
                let mut new_chain = chain.clone();
                if let Some(slot) = new_chain.blocks.get_mut(panel.place) {
                    slot.plugin = Some(values);
                }
                edit.chain = Some(new_chain);
            }
        }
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

/// Whether `text` matches what was typed into the filter (every word, any case).
fn matches(filter: &str, text: &str) -> bool {
    let text = text.to_lowercase();
    filter
        .split_whitespace()
        .all(|word| text.contains(&word.to_lowercase()))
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

/// The parameters as sliders, each over its own range. True if one moved.
fn params(
    ui: &mut egui::Ui,
    view: &PluginView,
    plugin: &mut crate::chain_settings::PluginBlock,
    filter: &str,
) -> bool {
    let mut moved = false;
    // Plugins use the module (a group, "Filter/Low") inconsistently, some for an internal
    // name: it is in the tooltip and the filter.
    let shown: Vec<&crate::plugins::ParamView> = view
        .params
        .iter()
        .filter(|param| matches(filter, &format!("{} {}", param.name, param.module)))
        .collect();
    // Only the rows in sight are laid out: a synthesizer has hundreds of parameters
    // (Surge XT 775), all of them every frame made the whole app slow. The names' column
    // is as wide as the widest of all, so it does not change while scrolling.
    let font = egui::TextStyle::Body.resolve(ui.style());
    let color = ui.visuals().text_color();
    let name_width = ui.fonts_mut(|fonts| {
        shown
            .iter()
            .map(|param| {
                fonts
                    .layout_no_wrap(param.name.clone(), font.clone(), color)
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max)
    });
    let row_height = ui.spacing().interact_size.y;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = ROW_GAP;
        egui::ScrollArea::vertical()
            .id_salt("plugin parameters")
            .max_height(LIST_HEIGHT)
            .auto_shrink([false, true])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .show_rows(ui, row_height, shown.len(), |ui, rows| {
                egui::Grid::new("plugin parameter grid")
                    .num_columns(2)
                    .spacing(vec2(12.0, ROW_GAP))
                    .min_col_width(name_width)
                    .min_row_height(row_height)
                    .show(ui, |ui| {
                        ui.spacing_mut().slider_width = SLIDER_WIDTH;
                        for param in shown.get(rows).unwrap_or_default() {
                            let label = ui.label(&param.name);
                            if !param.module.is_empty() {
                                label.on_hover_text(&param.module);
                            }
                            let mut value = plugin.value(param.id).unwrap_or(param.value);
                            // The plugin's own text for the value it was described at ("250
                            // Hz"); while a slider is moved it shows the number instead, until
                            // the view is described again (a changed saved state).
                            let text = param.text.clone();
                            let described = param.value;
                            let stepped = param.stepped;
                            let tolerance = (param.max - param.min).abs().max(1.0) * 1e-6;
                            let slider = egui::Slider::new(&mut value, param.min..=param.max)
                                .clamping(egui::SliderClamping::Always)
                                .custom_formatter(move |shown, _| {
                                    shown_value(shown, described, tolerance, stepped, &text)
                                });
                            let slider = if param.stepped {
                                slider.step_by(1.0).fixed_decimals(0)
                            } else {
                                slider
                            };
                            let response = ui
                                .add(slider)
                                .on_hover_text("Double-click: back to the plugin's default");
                            if response.double_clicked() {
                                plugin.set_value(param.id, param.default);
                                moved = true;
                            } else if response.changed() {
                                plugin.set_value(param.id, value);
                                moved = true;
                            }
                            ui.end_row();
                        }
                    });
            });
    });
    moved
}

/// What a parameter slider shows: the plugin's own text while the value is the one it was
/// described at, and the number once it is moved.
fn shown_value(shown: f64, described: f64, tolerance: f64, stepped: bool, text: &str) -> String {
    if !text.is_empty() && (shown - described).abs() <= tolerance {
        text.to_owned()
    } else if stepped {
        format!("{shown:.0}")
    } else {
        format!("{shown:.2}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            // Not waiting (a spinner would keep the test drawing).
            view: Some(Found::Failed("no host in this test".into())),
            installed: None,
            hidden: Vec::new(),
            off: false,
            editor: Ok(false),
            instrument: false,
        };
        let mut harness = egui_kittest::Harness::builder()
            .with_size(vec2(700.0, 300.0))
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

    #[test]
    fn a_slider_shows_the_plugins_text_until_it_is_moved() {
        assert_eq!(shown_value(0.5, 0.5, 1e-6, false, "-6.0 dB"), "-6.0 dB");
        assert_eq!(shown_value(0.4, 0.5, 1e-6, false, "-6.0 dB"), "0.40");
        assert_eq!(shown_value(2.0, 0.5, 1e-6, true, ""), "2");
        assert_eq!(shown_value(0.5, 0.5, 1e-6, true, ""), "0");
    }

    #[test]
    fn the_filter_matches_every_word_in_any_case() {
        assert!(matches("", "Room Reverb"));
        assert!(matches("room rev", "Dragonfly Room Reverb"));
        assert!(!matches("hall", "Dragonfly Room Reverb"));
    }
}
