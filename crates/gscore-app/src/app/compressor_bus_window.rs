//! The compressor bus's window: what the mixer's second bus runs - a compressor (any of
//! its types), or nothing - with its knobs and its gain-reduction meter. The bus is parallel ("New York")
//! compression: each track's Comp send feeds it, and its fader blends the compressed sum
//! back in under the dry tracks. Opened from the bus strip's "Edit…" button.

use egui::{Margin, Pos2, RichText, vec2};

use super::GuitarScoreApp;
use super::sound_chain::block_knobs;
use super::style;
use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
use crate::plugins::Owner;

/// Width of the window's content.
const WIDTH: f32 = 620.0;
/// The window's [`egui::Area`] id.
const WINDOW_ID: &str = "gscore_compressor_bus";

/// The window while it is open.
#[derive(Debug)]
pub(super) struct CompressorBusWindow {
    pos: Option<Pos2>,
    plugin_filter: String,
    plugin_choosing: bool,
}

impl GuitarScoreApp {
    /// Opens the compressor bus's window (from the mixer's bus strip).
    pub(super) fn open_compressor_bus_window(&mut self) {
        if self.compressor_bus_window.is_none() {
            self.compressor_bus_window = Some(CompressorBusWindow {
                pos: None,
                plugin_filter: String::new(),
                plugin_choosing: false,
            });
        }
    }

    /// A click on its stomp box: opens the window, or closes it.
    pub(super) fn toggle_compressor_bus_window(&mut self) {
        if self.compressor_bus_window.take().is_none() {
            self.open_compressor_bus_window();
        }
    }

    /// The compressor bus's window, while it is open.
    pub(super) fn show_compressor_bus_window(&mut self, ctx: &egui::Context) {
        let Some(mut window) = self.compressor_bus_window.take() else {
            return;
        };
        let title = "Compressor bus";
        let size = vec2(WIDTH + 32.0, 420.0);
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let bus = self.song_buses().compressor.unwrap_or_default();
        let mut block = bus.block.clone();
        let plugin_offer = self.plugin_offer();
        let mut bus_chain = ChainSetting::default();
        if let Some(slot) = bus_chain.blocks.first_mut() {
            *slot = block.clone();
        }
        let plugin_panel = (block.choice == BlockChoice::Plugin)
            .then(|| {
                self.plugin_panel(
                    Owner::bus(gscore_audio::Bus::Compressor, 0),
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
        // How far the bus turns its sum down, for the meter (and a repaint while it moves).
        let meters = self.playback.meters();
        let reduction = meters.as_ref().map_or(0.0, |meters| meters.bus_reduction());
        if meters.as_ref().is_some_and(|meters| meters.moving()) {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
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
                                "Parallel (\"New York\") compression: the tracks send into \
                                 this bus with their Comp knob in the mixer, it compresses \
                                 the sum, and its fader blends the result in under the dry \
                                 tracks. Its meter shows how far it works.",
                            )
                            .weak(),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Compressor").strong());
                            for (choice, label, tip) in [
                                (
                                    BlockChoice::Compressor,
                                    "On",
                                    "A compressor: the FET (CA-76), the optical leveller \
                                     (OC-3) or the console's bus compressor (GB-4), chosen \
                                     below",
                                ),
                                (
                                    BlockChoice::Empty,
                                    "None",
                                    "No compressor bus: the tracks' Comp knobs do nothing",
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
                            // Back to the built-in setting (a saved bus keeps its own knobs
                            // when the built-in one changes).
                            let default = crate::settings::CompressorBus::default().block;
                            if ui
                                .add_enabled(block != default, egui::Button::new("Default"))
                                .on_hover_text(
                                    "The built-in setting: 4:1, made for a whole drum kit and \
                                     a few instruments",
                                )
                                .clicked()
                            {
                                block = default;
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
                            let moved = block_knobs(ui, &mut block, false, reduction, None, false);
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
        let edited = crate::settings::CompressorBus {
            level: bus.level,
            muted: bus.muted,
            block,
        };
        if rebuilt || edited != bus {
            self.set_song_compressor_bus(edited);
        }
        if let Some(open) = plugin_editor {
            let owner = Owner::bus(gscore_audio::Bus::Compressor, 0);
            if open {
                self.open_plugin_editor(owner, "Plugin", "Compressor bus", ctx);
            } else {
                self.playback.plugins().close_editor(owner);
            }
        }
        if plugin_restart {
            self.playback.restart_bus(gscore_audio::Bus::Compressor);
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
            self.compressor_bus_window = None;
        } else {
            self.compressor_bus_window = Some(window);
        }
    }
}
