//! The chorus bus's window: what the mixer's third bus runs - a chorus, or nothing - with
//! its knobs. In General MIDI a track's Chorus value is a send into one shared chorus, so
//! every track's Chorus knob feeds it after the fader; it runs all wet and returns only the
//! chorused signal, widening the dry tracks. Opened from the bus strip's stomp box.

use egui::{Margin, Pos2, RichText, vec2};

use super::GuitarScoreApp;
use super::sound_chain::block_knobs;
use super::style;
use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
use crate::plugins::Owner;

/// Width of the window's content.
const WIDTH: f32 = 620.0;
/// The window's [`egui::Area`] id.
const WINDOW_ID: &str = "gscore_chorus_bus";

/// The window while it is open.
#[derive(Debug)]
pub(super) struct ChorusBusWindow {
    pos: Option<Pos2>,
    plugin_filter: String,
    plugin_choosing: bool,
}

impl GuitarScoreApp {
    /// Opens the chorus bus's window (from the mixer's bus strip).
    pub(super) fn open_chorus_bus_window(&mut self) {
        if self.chorus_bus_window.is_none() {
            self.chorus_bus_window = Some(ChorusBusWindow {
                pos: None,
                plugin_filter: String::new(),
                plugin_choosing: false,
            });
        }
    }

    /// A click on its stomp box: opens the window, or closes it.
    pub(super) fn toggle_chorus_bus_window(&mut self) {
        if self.chorus_bus_window.take().is_none() {
            self.open_chorus_bus_window();
        }
    }

    /// The chorus bus's window, while it is open.
    pub(super) fn show_chorus_bus_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.chorus_bus_window.take() else {
            return;
        };
        let title = "Chorus bus";
        let size = vec2(WIDTH + 32.0, 360.0);
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let bus = self.song_buses().chorus.unwrap_or_default();
        let mut block = bus.block.clone();
        let plugin_offer = self.plugin_offer();
        let mut bus_chain = ChainSetting::default();
        if let Some(slot) = bus_chain.blocks.first_mut() {
            *slot = block.clone();
        }
        let plugin_panel = (block.choice == BlockChoice::Plugin)
            .then(|| {
                self.plugin_panel(
                    Owner::bus(gscore_audio::Bus::Chorus, 0),
                    &bus_chain,
                    0,
                    window.plugin_choosing,
                )
            })
            .flatten();
        if plugin_panel.is_none() {
            window.plugin_choosing = false;
        }
        if plugin_panel
            .as_ref()
            .is_some_and(super::plugin_view::PluginPanel::waiting)
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        let mut plugin_restart = false;
        let mut plugin_rescan = false;
        let mut plugin_manage = false;
        let mut plugin_editor: Option<bool> = None;
        // What the window asked for: another kind of block (the bus is prepared again) or
        // just knobs (sent to the running one).
        let mut rebuilt = false;
        let mut close = false;
        egui::Window::new(title)
            .id(egui::Id::unique(WINDOW_ID))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .current_pos(pos)
            .frame(style::window_frame(ctx))
            .show(ctx, |ui| {
                if style::window_title_bar(ui, title, &mut window.pos) {
                    close = true;
                }
                egui::Frame::new()
                    .inner_margin(Margin::symmetric(16, 12))
                    .show(ui, |ui| {
                        ui.set_width(WIDTH);
                        ui.label(
                            RichText::new(
                                "Every track sends into this chorus with its Chorus knob in \
                                 the mixer (Guitar Pro's per-track Chorus), whether the MIDI \
                                 synth, PM synthesis or a drum kit plays it. It runs all wet: \
                                 only the chorused signal comes back, so the dry tracks stay \
                                 as they are in the middle and the bus widens them.",
                            )
                            .weak(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Chorus").strong());
                            for (choice, label, tip) in [
                                (
                                    BlockChoice::Chorus,
                                    "Stereo chorus",
                                    "Two short delays swinging slowly, one side a quarter \
                                     cycle ahead of the other",
                                ),
                                (
                                    BlockChoice::Empty,
                                    "None",
                                    "No chorus bus: the tracks' Chorus knobs do nothing",
                                ),
                            ] {
                                let selected = block.choice == choice;
                                if ui
                                    .add(egui::Button::selectable(selected, label))
                                    .on_hover_text(tip)
                                    .clicked()
                                    && !selected
                                {
                                    block = BlockSetting::of(choice);
                                    rebuilt = true;
                                }
                            }
                            let plugin = ui
                                .add_enabled(
                                    plugin_offer.usable || plugin_offer.scanning,
                                    egui::Button::selectable(
                                        block.choice == BlockChoice::Plugin,
                                        "Plugin",
                                    ),
                                )
                                .on_hover_text(plugin_offer.tip());
                            if plugin.clicked() && block.choice != BlockChoice::Plugin {
                                block = BlockSetting::of(BlockChoice::Plugin);
                                rebuilt = true;
                            }
                        });
                        ui.add_space(4.0);
                        if block.choice == BlockChoice::Plugin {
                            if let Some(panel) = &plugin_panel {
                                let edit = super::plugin_view::show(
                                    ui,
                                    &bus_chain,
                                    panel,
                                    &mut window.plugin_filter,
                                );
                                if let Some(changed_chain) = edit.chain
                                    && let Some(slot) = changed_chain.blocks.first()
                                {
                                    block = slot.clone();
                                }
                                plugin_rescan |= edit.rescan;
                                plugin_manage |= edit.manage;
                                plugin_restart |= edit.restart;
                                plugin_editor = edit.editor;
                                if let Some(choosing) = edit.choosing {
                                    window.plugin_choosing = choosing;
                                }
                            }
                        } else {
                            let moved = block_knobs(ui, &mut block, true, 0.0, None, false);
                            rebuilt |= moved.rebuild;
                        }
                        ui.add_space(6.0);
                        ui.separator();
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(
                                    "Changes are heard at once; another block is built when \
                                     it is chosen.",
                                )
                                .weak(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if ui.button("Close").clicked() {
                                        close = true;
                                    }
                                },
                            );
                        });
                    });
            });
        let edited = crate::settings::ChorusBus {
            level: bus.level,
            muted: bus.muted,
            block,
        };
        if rebuilt || edited != bus {
            self.set_song_chorus_bus(edited);
        }
        if let Some(open) = plugin_editor {
            let owner = Owner::bus(gscore_audio::Bus::Chorus, 0);
            if open {
                self.open_plugin_editor(owner, "Plugin", "Chorus bus", ctx);
            } else {
                self.playback.plugins().close_editor(owner);
            }
        }
        if plugin_restart {
            self.playback.restart_bus(gscore_audio::Bus::Chorus);
        }
        if plugin_rescan {
            self.playback.plugins().rescan();
        }
        if plugin_manage {
            self.plugin_list = true;
        }
        // Escape closes the window the user is looking at (a popup or a text field gets it
        // first).
        close |= style::escape_closes(ctx, egui::Id::unique(WINDOW_ID));
        if close {
            self.chorus_bus_window = None;
        } else {
            self.chorus_bus_window = Some(window);
        }
    }
}
