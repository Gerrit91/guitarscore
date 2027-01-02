//! The master's sound chain: the effects after the sum of the tracks and buses and before
//! the master fader, laid out like the Sound chain window's pedal board. It is kept with
//! the song (or follows this machine's empty default) and heard at once. Opened from the
//! master strip's stomp box. The recording played along has the same window for its own
//! effects, opened from the Audio row's stomp box.

use egui::{Margin, Pos2, RichText, vec2};

use super::GuitarScoreApp;
use super::sound_chain::{MASTER_BOARD, RECORDING_BOARD, SoundClip, board, editor, move_block};
use super::style;
use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting};
use crate::plugins::Owner;
use gscore_guitar::BLOCKS;

/// Width of the window's content (the same as the Sound chain window, whose board it
/// shows).
const WIDTH: f32 = 700.0;

/// Whose chain such a window shows: one that belongs to no track.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MixChain {
    /// The whole mix.
    Master,
    /// The recording played along.
    Recording,
}

impl MixChain {
    /// The window's [`egui::Area`] id.
    fn window_id(self) -> &'static str {
        match self {
            MixChain::Master => "gscore_master_chain",
            MixChain::Recording => "gscore_recording_chain",
        }
    }

    fn title(self) -> &'static str {
        match self {
            MixChain::Master => "Master chain",
            MixChain::Recording => "Audio chain",
        }
    }

    /// What the sound comes from, as the board's first box says it.
    fn source(self) -> super::sound_chain::BoardSource<'static> {
        let (title, detail) = match self {
            MixChain::Master => ("Master", "After the tracks and buses"),
            MixChain::Recording => ("Audio", "The recording"),
        };
        super::sound_chain::BoardSource {
            symbol: None,
            title,
            detail,
        }
    }

    fn about(self) -> &'static str {
        match self {
            MixChain::Master => {
                "The effects on the whole mix: after every track and bus and before the master \
                 fader. The metronome's click is added after it, so a compressor or limiter \
                 here never pumps with the click. This chain is kept with the song."
            }
            MixChain::Recording => {
                "The effects on the recording alone, before its volume: an EQ to make room for \
                 your guitar, for example. The file itself is not changed. This chain is kept \
                 with the song."
            }
        }
    }

    /// Said below the board while its first box is selected.
    fn hint(self) -> &'static str {
        match self {
            MixChain::Master => {
                "The master sum: choose a place on the board to add an effect after it."
            }
            MixChain::Recording => {
                "The recording: choose a place on the board to add an effect after it."
            }
        }
    }

    fn board(self) -> usize {
        match self {
            MixChain::Master => MASTER_BOARD,
            MixChain::Recording => RECORDING_BOARD,
        }
    }

    fn owner(self, place: usize) -> Owner {
        match self {
            MixChain::Master => Owner::master(place),
            MixChain::Recording => Owner::Recording { place },
        }
    }

    /// Why a Send has no place in it.
    fn no_send(self) -> &'static str {
        match self {
            MixChain::Master => {
                "A Send belongs in a track's sound chain. The master already includes the bus returns."
            }
            MixChain::Recording => {
                "A Send belongs in a track's sound chain. The recording goes straight to the mix."
            }
        }
    }
}

/// The window while it is open.
#[derive(Debug)]
pub(super) struct MasterChainWindow {
    /// The selected box: 0 the master, 1 to 5 the places after it.
    selected: usize,
    pos: Option<Pos2>,
    /// The plugin chooser's filter and whether a plugin is being chosen.
    plugin_filter: String,
    plugin_choosing: bool,
}

impl MasterChainWindow {
    fn new() -> Self {
        MasterChainWindow {
            selected: 0,
            pos: None,
            plugin_filter: String::new(),
            plugin_choosing: false,
        }
    }
}

impl GuitarScoreApp {
    /// Opens the master's sound chain window (from the master strip).
    pub(super) fn open_master_chain_window(&mut self) {
        if self.master_chain_window.is_none() {
            self.master_chain_window = Some(MasterChainWindow::new());
        }
    }

    /// Opens the window of the recording's effects, when the song has a recording.
    pub(super) fn open_recording_chain_window(&mut self) {
        if self.recording_chain_window.is_none() && self.links_recording() {
            self.recording_chain_window = Some(MasterChainWindow::new());
        }
    }

    /// The chain of the open song that `of` names.
    fn mix_chain(&self, of: MixChain) -> ChainSetting {
        match of {
            MixChain::Master => self.song_master_chain(),
            MixChain::Recording => self.recording_chain(),
        }
    }

    fn set_mix_chain(&mut self, of: MixChain, chain: ChainSetting) {
        match of {
            MixChain::Master => self.set_song_master_chain(chain),
            MixChain::Recording => self.set_recording_chain(chain),
        }
    }

    /// The impulse response chosen for place `place` of the chain `of`: read (an error is
    /// shown) and heard at once.
    pub(super) fn use_mix_impulse(&mut self, of: MixChain, place: usize, path: std::path::PathBuf) {
        if let Err(error) = self.playback.impulse(&path) {
            self.notice = Some(error);
            return;
        }
        let mut chain = self.mix_chain(of);
        if let Some(block) = chain.blocks.get_mut(place) {
            block.file = Some(path);
        }
        self.set_mix_chain(of, chain);
    }

    /// A click on its stomp box: opens the window, or closes it.
    pub(super) fn toggle_master_chain_window(&mut self) {
        if self.master_chain_window.take().is_none() {
            self.open_master_chain_window();
        }
    }

    /// The same for the recording's effects, from the Audio row and strip.
    pub(super) fn toggle_recording_chain_window(&mut self) {
        if self.recording_chain_window.take().is_none() {
            self.open_recording_chain_window();
        }
    }

    /// The windows of the master's and the recording's chains, while they are open.
    pub(super) fn show_mix_chain_windows(&mut self, ctx: &egui::Context) {
        if let Some(window) = self.master_chain_window.take() {
            self.master_chain_window = self.show_mix_chain(ctx, MixChain::Master, window);
        }
        if let Some(window) = self.recording_chain_window.take()
            && self.links_recording()
        {
            self.recording_chain_window = self.show_mix_chain(ctx, MixChain::Recording, window);
        }
    }

    /// The window of the chain `of`; `None` once it is closed.
    fn show_mix_chain(
        &mut self,
        ctx: &egui::Context,
        of: MixChain,
        mut window: MasterChainWindow,
    ) -> Option<MasterChainWindow> {
        let title = of.title();
        let size = vec2(WIDTH + 32.0, 320.0);
        let pos = *window
            .pos
            .get_or_insert_with(|| style::centered_window_pos(ctx, size));
        let mut chain = self.mix_chain(of);
        let mut changed = false;
        let mut load = None;
        let mut close = false;
        // The plugin block of the selected place, if it holds one (the same panel the
        // Sound chain window shows for a track).
        let mut editors_open = [false; BLOCKS];
        for (place, block) in chain.blocks.iter().enumerate() {
            if block.choice == BlockChoice::Plugin
                && let Some(open) = editors_open.get_mut(place)
            {
                *open = self
                    .playback
                    .plugins()
                    .editor(of.owner(place))
                    .unwrap_or(false);
            }
        }
        let plugin_offer = self.plugin_offer();
        let plugin_panel = window.selected.checked_sub(1).and_then(|place| {
            self.plugin_panel(of.owner(place), &chain, place, window.plugin_choosing)
        });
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
        let mut plugin_editor: Option<(usize, bool)> = None;
        let clipboard = self.sound_clipboard.clone();
        let mut copied: Option<SoundClip> = None;
        egui::Window::new(title)
            .id(egui::Id::unique(of.window_id()))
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
                        ui.label(RichText::new(of.about()).weak());
                        ui.add_space(6.0);
                        let shown = board(
                            ui,
                            of.source(),
                            &chain,
                            window.selected,
                            of.board(),
                            clipboard.as_ref(),
                            // No trim or output boxes; a plugin block is offered like on
                            // a track's board.
                            super::sound_chain::BoardExtras {
                                no_send: Some(of.no_send()),
                                ends: None,
                                plugins: Some(plugin_offer.clone()),
                                editors_open,
                            },
                        );
                        if let Some(index) = shown.select {
                            window.selected = index;
                        }
                        if let Some(clip) = shown.copy {
                            copied = Some(clip);
                        }
                        if let Some(place) = shown.paste_block
                            && let Some(SoundClip::Block(block)) = &clipboard
                            && let Some(slot) = chain.blocks.get_mut(place)
                        {
                            *slot = (**block).clone();
                            changed = true;
                            window.selected = place.saturating_add(1);
                        }
                        if shown.paste_chain
                            && let Some(SoundClip::Chain(copied_chain)) = &clipboard
                        {
                            chain = copied_chain.as_ref().clone();
                            changed = true;
                        }
                        if let Some((place, block)) = shown.dropped
                            && let Some(slot) = chain.blocks.get_mut(place)
                        {
                            *slot = block;
                            changed = true;
                            window.selected = place.saturating_add(1);
                        }
                        if let Some(place) = shown.remove
                            && let Some(slot) = chain.blocks.get_mut(place)
                        {
                            *slot = BlockSetting::default();
                            changed = true;
                            window.selected = place.saturating_add(1);
                        }
                        if let Some((place, choice)) = shown.fill {
                            if let Some(slot) = chain.blocks.get_mut(place) {
                                *slot = BlockSetting::of(choice);
                                changed = true;
                            }
                            window.selected = place.saturating_add(1);
                        }
                        if let Some(place) = shown.bypass
                            && let Some(block) = chain.blocks.get(place)
                        {
                            let bypass = !block.bypass;
                            if let Some(slot) = chain.blocks.get_mut(place) {
                                slot.bypass = bypass;
                                changed = true;
                            }
                        }
                        if let Some((from, to)) = shown.moved
                            && move_block(&mut chain.blocks, from, to)
                        {
                            changed = true;
                            window.selected = to.saturating_add(1);
                        }
                        ui.separator();
                        match window.selected.checked_sub(1) {
                            None => {
                                ui.label(RichText::new(of.hint()).weak());
                            }
                            Some(place)
                                if plugin_panel
                                    .as_ref()
                                    .is_some_and(|panel| panel.place == place) =>
                            {
                                if let Some(panel) = &plugin_panel {
                                    let edit = super::plugin_view::show(
                                        ui,
                                        &chain,
                                        panel,
                                        &mut window.plugin_filter,
                                    );
                                    if let Some(changed_chain) = edit.chain {
                                        chain = changed_chain;
                                        changed = true;
                                    }
                                    plugin_rescan |= edit.rescan;
                                    plugin_manage |= edit.manage;
                                    plugin_restart |= edit.restart;
                                    plugin_editor = edit.editor.map(|open| (place, open));
                                    if let Some(choosing) = edit.choosing {
                                        window.plugin_choosing = choosing;
                                    }
                                }
                            }
                            Some(place) => {
                                let edited = editor(
                                    ui,
                                    &chain,
                                    place,
                                    0.0,
                                    None,
                                    super::send_block::SendContext {
                                        track: [0; 3],
                                        interface: &super::send_block::InterfaceView::NotChosen,
                                        channels: None,
                                        view: &crate::LoopView::default(),
                                        taken_by: "",
                                        wah_signs: false,
                                    },
                                );
                                if let Some(edited_chain) = edited.chain {
                                    chain = edited_chain;
                                    changed = true;
                                }
                                if edited.load {
                                    load = Some(place);
                                }
                            }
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
        if let Some(clip) = copied {
            self.sound_clipboard = Some(clip);
        }
        if changed && chain.blocks.iter().any(|b| b.choice == BlockChoice::Sends) {
            self.notice = Some(of.no_send().to_owned());
        } else if changed {
            self.set_mix_chain(of, chain.clone());
        }
        if let Some((place, open)) = plugin_editor {
            if open {
                let name = chain
                    .blocks
                    .get(place)
                    .and_then(|block| block.plugin.as_ref())
                    .map_or_else(|| "Plugin".to_owned(), |plugin| plugin.name.clone());
                self.open_plugin_editor(of.owner(place), &name, of.source().title, ctx);
            } else {
                self.playback.plugins().close_editor(of.owner(place));
            }
        }
        if plugin_restart {
            match of {
                MixChain::Master => self.playback.restart_master_chain(),
                MixChain::Recording => self.playback.restart_recording_chain(),
            }
        }
        if plugin_rescan {
            self.playback.plugins().rescan();
        }
        if plugin_manage {
            self.plugin_list = true;
        }
        if let Some(place) = load
            && let Err(error) = self.tasks.pick_mix_impulse(of, place, ctx)
        {
            self.notice = Some(error);
        }
        // Escape closes the window the user is looking at (a popup or a text field gets it
        // first).
        close |= style::escape_closes(ctx, egui::Id::unique(of.window_id()));
        (!close).then_some(window)
    }
}
