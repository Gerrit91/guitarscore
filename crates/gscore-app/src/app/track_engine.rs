//! What plays a track: the SoundFont, or modelled strings of a kind. By default a guitar
//! or bass track's preset decides (with the Settings' switch for modelled guitars); the
//! user can choose for each track in the Sound chain window. The choice belongs to the
//! song: it lives on the track in the document (GuitarScore's own sound state) and is
//! written into the song's notes on save, so a song keeps its sound when it is shared. A
//! track's tone (the sound of its strings and its chain) belongs to its preset unless the
//! song brought one: then it is kept with the song too.
//!
//! Every change goes through [`gscore_edit::Command::SetTrackSound`], so it can be undone
//! and replayed from the recovery journal like any other edit.

use gscore_edit::Command;
use gscore_model::{InstrumentKind, TrackIndex};
use gscore_play::{StringKind, TrackEngine};

use super::GuitarScoreApp;
use super::song_state::{Buses, DrumPartSound, SoundEngine, TrackSound};
use super::tab::Tab;
use super::tone_picker::{
    PickerChoice, SoundSource, current_drum_choice, current_tone_choice, drum_preset_of,
};
use crate::chain_settings::{BlockChoice, ChainSetting, DrumPart, Tone};
use crate::playback::{Heard, MidiOutRoute, TrackDrumPart};
use crate::settings::{ChainPreset, CompressorBus, ReverbBus};
use gscore_play::{DrumPlaying, Humanize, RecordedKit};
use gscore_sound_state::drum_preset::{DrumPreset, plain_part};

/// Egui's double-click window: two presses by then are one double click (the faders use
/// the same window).
const DOUBLE_CLICK_SECONDS: f64 = 0.3;

/// The first Plugin block of `chain`, if any: its place and the plugin's name.
pub(super) fn first_plugin_block(chain: &ChainSetting) -> Option<(usize, String)> {
    chain.blocks.iter().enumerate().find_map(|(place, block)| {
        (block.choice == BlockChoice::Plugin)
            .then_some(block.plugin.as_ref())
            .flatten()
            .map(|plugin| (place, plugin.name.clone()))
    })
}

/// What plays a track, and why.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TrackPlayer {
    /// Why this sound has no audio of its own in the mixer for a Send (`None`: it has).
    pub(super) no_send: Option<&'static str>,
    /// What plays it now.
    pub(super) engine: TrackEngine,
    /// What would without the user's choice.
    pub(super) default: TrackEngine,
    /// Whether modelled strings may play it (a string instrument that is not a drum kit).
    pub(super) strings: bool,
    /// Whether it is a drum kit (its sound is split into the kit's parts).
    pub(super) drums: bool,
    /// The recorded kit its drums are played with (`None`: the SoundFont's).
    pub(super) kit: Option<RecordedKit>,
    /// How a drum track's hits differ from the written ones.
    pub(super) humanize: Humanize,
    /// The kind of string its preset stands for, if it is a guitar or bass preset.
    pub(super) preset_kind: Option<StringKind>,
    /// Its General MIDI program and name, for the SoundFont line.
    pub(super) program: u8,
    /// The port and channel its hardware synthesizer plays, when it is a MIDI-out track.
    pub(super) midi_out: MidiOutRoute,
    /// The plugin instrument chosen for it (played when the engine is `Plugin`).
    pub(super) instrument: Option<crate::chain_settings::PluginBlock>,
}

/// Every part of a kit as `mix` has it, with the mutes and solos of `sound`.
fn mixed_parts(mix: &DrumPreset, sound: &TrackSound) -> Vec<TrackDrumPart> {
    let parts = DrumPart::ALL.into_iter().map(|part| {
        let own = sound.drum_parts.iter().find(|own| own.part() == Some(part));
        TrackDrumPart {
            muted: own.is_some_and(|own| own.muted),
            soloed: own.is_some_and(|own| own.soloed),
            ..mix.part(part)
        }
    });
    parts.collect()
}

impl TrackPlayer {
    /// Whether its hits can stray from the written ones: drums played here.
    pub(super) fn can_humanize(&self) -> bool {
        self.drums && self.engine == TrackEngine::SoundFont
    }
}

/// What the track panel's Sound section shows: what plays the track, the chain its sound
/// passes through, the tone it plays now, and the choices its picker offers.
#[derive(Debug, Clone)]
pub(super) struct SoundPanel {
    pub(super) player: TrackPlayer,
    /// The chain the track's sound passes through, as the Sound chain window shows it
    /// (empty for a MIDI-synth track with no tone of its own, which has none yet).
    pub(super) chain: ChainSetting,
    /// The built-in or saved tone that matches `tone` exactly, when one does.
    pub(super) current: Option<PickerChoice>,
    /// The name the tone shows under: a built-in or saved tone's, or the one it was
    /// dialed in from with "(changed)".
    pub(super) tone_name: String,
    /// The built-in tone the track's program starts on, if it has one.
    pub(super) default_tone: Option<String>,
    /// The user's saved tones, for the picker's own group.
    pub(super) saved: Vec<ChainPreset>,
    /// The user's saved drum presets.
    pub(super) saved_drums: Vec<DrumPreset>,
    /// The MIDI output ports this machine has (for the external source).
    pub(super) ports: Vec<String>,
}

impl GuitarScoreApp {
    /// What plays `track` of the open document, if there is one.
    pub(super) fn track_player(&self, track: usize) -> Option<TrackPlayer> {
        self.track_player_in(self.tabs.get(self.active)?, track)
    }

    /// What plays `track` of `tab`'s document (which need not be the open one: a save may
    /// run for another tab).
    pub(super) fn track_player_in(&self, tab: &Tab, track: usize) -> Option<TrackPlayer> {
        let selected = tab.selected_sound(track);
        self.track_player_for(tab, track, selected)
    }

    /// What plays sound `sound` of `track` in `tab`'s document.
    pub(super) fn track_player_for(
        &self,
        tab: &Tab,
        track: usize,
        index: usize,
    ) -> Option<TrackPlayer> {
        let song = tab.sound_song();
        let view = song.track(TrackIndex::new(track))?;
        let sound = song.track_sound_at(TrackIndex::new(track), index)?;
        let own = tab.track_sounds(track).sound(index)?;
        let strings = view.instrument_kind() == InstrumentKind::Strings && !sound.percussion;
        // The kind of string its program stands for.
        let preset_kind = StringKind::for_program(sound.program).filter(|_| strings);
        let default = match preset_kind {
            Some(kind) if self.playback.modelled_guitars() => TrackEngine::Modelled(kind),
            _ => TrackEngine::SoundFont,
        };
        let engine = own
            .engine
            .map(SoundEngine::engine)
            .filter(|engine| match engine {
                TrackEngine::Modelled(_) => strings,
                TrackEngine::SoundFont => true,
                // A browser has no MIDI ports and no plugins; such a track falls back to
                // the SoundFont.
                TrackEngine::MidiOut | TrackEngine::Plugin => !cfg!(target_arch = "wasm32"),
            })
            .unwrap_or(default);
        Some(TrackPlayer {
            no_send: match engine {
                TrackEngine::Modelled(_) | TrackEngine::Plugin => None,
                // Each sound of a drum track has a chain of its own.
                TrackEngine::SoundFont => {
                    let alone = sound.percussion || song.sound_count(TrackIndex::new(track)) == 1;
                    (!alone).then_some(
                        "The track's sounds share one stream. Choose modelled strings or a plugin \
                         instrument for them.",
                    )
                }
                TrackEngine::MidiOut => {
                    Some("A MIDI device plays this track, and its sound is not heard here.")
                }
            },
            engine,
            default,
            strings,
            drums: sound.percussion,
            kit: (sound.percussion && engine == TrackEngine::SoundFont)
                .then(|| own.recorded_kit(sound.program))
                .flatten(),
            humanize: own.humanize,
            preset_kind,
            program: sound.program,
            midi_out: own.midi_out.unwrap_or_default(),
            instrument: own.instrument.as_deref().cloned(),
        })
    }

    /// The Sound section's data for `track` of the open document, if there is one.
    pub(super) fn sound_panel(&self, track: usize) -> Option<SoundPanel> {
        let player = self.track_player(track)?;
        let kind = match player.engine {
            TrackEngine::Modelled(kind) => kind,
            TrackEngine::SoundFont | TrackEngine::MidiOut | TrackEngine::Plugin => {
                player.preset_kind.unwrap_or(StringKind::Steel)
            }
        };
        let tone = self.track_chain_tone(track, &player, kind);
        let default_tone = self
            .playback
            .track_default_tone_name(track, player.program, kind);
        let chosen = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.tone_choice.get(&track));
        let current = current_tone_choice(
            &tone,
            chosen,
            default_tone.as_deref(),
            &self.settings.string_presets,
        );
        let current = if player.drums {
            self.drum_choice(track)
        } else {
            current
        };
        let tone_name = self.track_tone_name(track, current.as_ref());
        Some(SoundPanel {
            player,
            chain: tone.chain.clone(),
            current,
            tone_name,
            default_tone,
            saved: self.settings.string_presets.clone(),
            saved_drums: self.settings.drum_presets.clone(),
            ports: self.playback.ports().to_vec(),
        })
    }

    /// Gives `track` `tone` as its own sound (kept with the song, part A), played by
    /// modelled strings, and plays the short Listen phrase unless the song is playing.
    /// This is the picker's choice: it belongs to this track alone.
    pub(super) fn choose_track_tone(&mut self, track: usize, choice: PickerChoice, tone: Tone) {
        let Some(player) = self.track_player(track) else {
            return;
        };
        self.remember_tone_choice(track, choice);
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        sound.tone = Some(crate::settings::PresetTone::of(player.program, &tone));
        let engine = TrackEngine::Modelled(tone.kind);
        sound.engine = (engine != player.default).then(|| SoundEngine::of(engine));
        self.set_track_sound(track, sound, false);
        // An acoustic tone is also a General MIDI program, so a GP7 file keeps the
        // acoustic guitar (nylon 24 or steel 25) instead of the program the track had.
        self.set_acoustic_program(track, tone.kind);
        // The preview plays through the tone's whole chain: give playback the new tone
        // before it starts, not on the next frame.
        self.sync_track_tones();
        if player.strings {
            let sound = self
                .tabs
                .get(self.active)
                .map_or(0, |tab| tab.selected_sound(track));
            match self.playback.play_string_demo(track, sound, tone.kind) {
                Ok(Heard::Skipped(why)) if why == "the song is playing" => {}
                Ok(Heard::Skipped(why)) => self.notice = Some(format!("Not played: {why}")),
                Ok(_) => {}
                Err(error) => self.notice = Some(error),
            }
        }
    }

    /// Notes that `choice` was the row chosen for `track`, so it is the one marked while the
    /// track plays its tone.
    pub(super) fn remember_tone_choice(&mut self, track: usize, choice: PickerChoice) {
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.tone_choice.insert(track, choice);
        }
    }

    /// Notes whether the primary pointer button is held, and ends the undo step a sound
    /// drag was merging into when a new press begins (the Sound chain and bus windows'
    /// knobs and sliders do not mark their drags themselves). Called once per frame,
    /// before the windows run.
    pub(super) fn track_pointer(&mut self, ctx: &egui::Context) {
        let (pressed, held, now) = ctx.input(|input| {
            (
                input.pointer.any_pressed(),
                input.pointer.primary_down(),
                input.time,
            )
        });
        if pressed {
            let last = self
                .tabs
                .get(self.active)
                .and_then(|tab| tab.document.editor().last_undo_id());
            // A double click's reset completes the entry its first click began, but only
            // when this press is that double click's second and the first changed something.
            let double = self
                .press_time
                .is_some_and(|at| now - at <= DOUBLE_CLICK_SECONDS);
            self.join_target = (double && last != self.press_entry_before)
                .then_some(last)
                .flatten();
            self.press_entry_before = last;
            self.press_time = Some(now);
            if let Some(tab) = self.tabs.get_mut(self.active) {
                tab.document.editor_mut().break_merge();
            }
        }
        self.pointer_held = held;
    }

    /// Whether a sound change asked to `merge` may continue the undo step before it: only
    /// within one drag, never across two drags or a typed value; and a plugin's settings
    /// report that follows its last one (see [`Self::take_plugin_states`]).
    pub(super) fn sound_merge(&mut self, merge: bool) -> bool {
        let join = std::mem::take(&mut self.join_next);
        join || (merge && self.pointer_held) || self.plugin_state_merge
    }

    /// The sound state of `track` of the open document (`None` without one).
    fn open_track_sound(&self, track: usize) -> Option<TrackSound> {
        self.tabs.get(self.active).map(|tab| tab.track_sound(track))
    }

    /// Replaces the selected sound of the track with `sound`, through the undoable
    /// command.
    fn set_track_sound(&mut self, track: usize, sound: TrackSound, merge: bool) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let index = tab.selected_sound(track);
        let mut all = tab.track_sounds(track);
        all.set_sound(index, &sound);
        let state = all.json();
        let merge = self.sound_merge(merge);
        let before = self.drum_choice(track);
        self.apply_command(
            Command::SetTrackSound {
                track: TrackIndex::new(track),
                state,
            },
            merge,
        );
        self.note_drum_basis(track, before);
    }

    /// After an edit of drum track `track`: the preset it played `before` is the one its mix
    /// was dialed in from.
    fn note_drum_basis(&mut self, track: usize, before: Option<PickerChoice>) {
        if let Some(before) = before
            && self.drum_choice(track).is_none()
            && let Some(tab) = self.tabs.get_mut(self.active)
        {
            let name = super::tone_picker::tone_display_name(Some(&before), None);
            tab.tone_basis.insert(track, name);
        }
    }

    /// Lets `engine` play `track` (back to the default when it is the default).
    pub(super) fn set_track_engine(&mut self, track: usize, engine: TrackEngine) {
        let Some(player) = self.track_player(track) else {
            return;
        };
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        sound.engine = (engine != player.default).then(|| SoundEngine::of(engine));
        // A MIDI-out track needs a route; automatic until the user picks a port.
        if engine == TrackEngine::MidiOut {
            sound.midi_out.get_or_insert_with(MidiOutRoute::default);
            // The Sound chain window offers the ports by name, so list them if that has
            // not happened yet.
            if self.playback.ports().is_empty() {
                let _ = self.playback.refresh_ports();
            }
        }
        self.set_track_sound(track, sound, false);
        if let TrackEngine::Modelled(kind) = engine {
            self.set_acoustic_program(track, kind);
        }
    }

    /// Sets the General MIDI program of the selected sound of `track`.
    pub(super) fn set_selected_sound_program(&mut self, track: usize, program: u8) {
        let sound = self
            .tabs
            .get(self.active)
            .map_or(0, |tab| tab.selected_sound(track));
        let command = if sound == 0 {
            Command::SetTrackProgram {
                track: TrackIndex::new(track),
                program,
            }
        } else {
            Command::SetTrackSoundProgram {
                track: TrackIndex::new(track),
                sound: sound.saturating_add(1),
                program,
            }
        };
        self.apply_command(command, false);
    }

    /// Sets the track's program to the acoustic guitar its modelled kind stands for, so a
    /// GP7 export has the same acoustic guitar as GuitarScore. An electric, bass or other
    /// kind has no single program and is left alone.
    fn set_acoustic_program(&mut self, track: usize, kind: StringKind) {
        let program = match kind {
            StringKind::Nylon => 24,
            StringKind::Steel => 25,
            StringKind::Electric | StringKind::Bass => return,
        };
        let selected = self
            .tabs
            .get(self.active)
            .map_or(0, |tab| tab.selected_sound(track));
        let current = self
            .document()
            .and_then(|document| {
                document
                    .song()
                    .track_sound_at(TrackIndex::new(track), selected)
            })
            .map(|sound| sound.program);
        if current != Some(program) {
            self.set_selected_sound_program(track, program);
        }
    }

    /// Gives `track` the plugin instrument `plugin` (`None`: none), one undo step. It plays
    /// while the track's engine is `Plugin`.
    pub(super) fn set_track_instrument(
        &mut self,
        track: usize,
        plugin: Option<crate::chain_settings::PluginBlock>,
    ) {
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        let plugin = plugin.map(Box::new);
        if sound.instrument == plugin {
            return;
        }
        sound.instrument = plugin;
        self.set_track_sound(track, sound, false);
    }

    /// Hands the open document's plugin instruments to playback: each track the engine
    /// `Plugin` plays with an instrument chosen.
    pub(super) fn sync_track_instruments(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let mut instruments = std::collections::BTreeMap::new();
        for track in 0..song.track_count() {
            let count = tab.track_sounds(track).sound_count();
            for sound in 0..count {
                let Some(player) = self.track_player_for(tab, track, sound) else {
                    continue;
                };
                if player.engine != TrackEngine::Plugin {
                    continue;
                }
                let Some(plugin) = player.instrument else {
                    continue;
                };
                let Some(lane) = self.playback.lane_id(track, sound) else {
                    continue;
                };
                instruments.insert(lane, plugin);
            }
        }
        self.playback.set_track_instruments(instruments);
    }

    /// Gives the hardware synthesizer of `track` a port and channel, heard at once.
    pub(super) fn set_midi_out(&mut self, track: usize, route: MidiOutRoute) {
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        sound.midi_out = Some(route);
        self.set_track_sound(track, sound, false);
    }

    /// The name of `track` of the open document (empty without one).
    pub(super) fn track_name(&self, track: usize) -> String {
        self.tabs
            .get(self.active)
            .and_then(|tab| tab.document.song().track(TrackIndex::new(track)))
            .map(|view| view.name().to_owned())
            .unwrap_or_default()
    }

    /// The tone `track` of the open document plays as `kind`: the one that came with the
    /// song, else its program's default.
    pub(super) fn track_tone(&self, track: usize, kind: StringKind) -> Tone {
        match self.tabs.get(self.active) {
            Some(tab) => self.track_tone_in(tab, track, kind),
            None => self.playback.default_tone_for(0, kind),
        }
    }

    /// The first Plugin block of `track`'s chain, if it has one: its place and name. The
    /// mixer's strip shows a window icon for it (the same editor the Sound chain window and
    /// the track panel open).
    pub(super) fn track_plugin_editor(&self, track: usize) -> Option<(usize, String)> {
        let player = self.track_player(track)?;
        let kind = match player.engine {
            TrackEngine::Modelled(kind) => kind,
            _ => player.preset_kind.unwrap_or(StringKind::Steel),
        };
        let tone = self.track_chain_tone(track, &player, kind);
        first_plugin_block(&tone.chain)
    }

    /// [`Self::track_tone`] with the chain `track` really runs, which is what the chain's
    /// editors show and change. Only a modelled track (or a track whose song carries a
    /// tone) has effects: on the MIDI synth the program's default tone is the modelled
    /// strings', so its chain is empty until the song gives the track one. (A drum track's
    /// own chain is its bus.)
    pub(super) fn track_chain_tone(
        &self,
        track: usize,
        player: &TrackPlayer,
        kind: StringKind,
    ) -> Tone {
        let mut tone = self.track_tone(track, kind);
        let modelled = matches!(player.engine, TrackEngine::Modelled(_));
        let song_tone = self
            .tabs
            .get(self.active)
            .is_some_and(|tab| tab.track_sound(track).tone.is_some());
        // A track the SoundFont plays runs its program's built-in chain, as playback does.
        if !modelled && !player.drums && !song_tone {
            tone.chain = crate::chain_settings::default_soundfont_chain(player.program);
        }
        tone
    }

    /// The chain sound `index` of `track` runs, played by `player`, for its card in the
    /// Sounds section: its own tone's chain, else the one playback gives it (its program's
    /// default tone, the drum bus for a kit, the SoundFont's built-in chain for a track the
    /// synth plays).
    pub(super) fn sound_chain_in(
        &self,
        tab: &Tab,
        track: usize,
        index: usize,
        player: &TrackPlayer,
    ) -> ChainSetting {
        let kind = match player.engine {
            TrackEngine::Modelled(kind) => kind,
            _ => player.preset_kind.unwrap_or(StringKind::Steel),
        };
        let own = tab
            .track_sounds(track)
            .sound(index)
            .and_then(|sound| sound.tone)
            .and_then(|preset| preset.tone())
            .filter(|tone| tone.kind == kind);
        if let Some(tone) = own {
            return tone.chain;
        }
        if player.drums {
            let own = tab.track_sounds(track).sound(index).unwrap_or_default();
            return self.drum_mix_of(&own, player).bus;
        }
        if !matches!(player.engine, TrackEngine::Modelled(_)) {
            return crate::chain_settings::default_soundfont_chain(player.program);
        }
        self.shown_tone(track, player.program, kind).chain
    }

    /// What a track without a tone of its own plays, for showing it: playback's, but not one
    /// that is only heard because the pointer rests on it. (Marked as the current one, its
    /// row would scroll away under the pointer.)
    fn shown_tone(&self, track: usize, program: u8, kind: StringKind) -> Tone {
        if self.tone_hover.is_heard() {
            self.playback.track_default_tone(track, program, kind)
        } else {
            self.playback.tone(track, program, kind)
        }
    }

    /// [`Self::track_tone`] for `track` of `tab`'s document.
    pub(super) fn track_tone_in(&self, tab: &Tab, track: usize, kind: StringKind) -> Tone {
        let own = tab
            .track_sound(track)
            .tone
            .and_then(|preset| preset.tone())
            .filter(|tone| tone.kind == kind);
        let player = self.track_player_in(tab, track);
        let has_own = own.is_some();
        let mut tone = own.unwrap_or_else(|| match &player {
            Some(player) => self.shown_tone(track, player.program, kind),
            None => self.playback.default_tone_for(0, kind),
        });
        // A drum track with no tone of its own runs the drum bus, as playback does; one the
        // song gives a chain runs that (a tone picked on the kit).
        if !has_own && let Some(player) = player.filter(|player| player.drums) {
            tone.chain = self.drum_mix_of(&tab.track_sound(track), &player).bus;
        }
        tone
    }

    /// Gives `track` `tone` as its own, kept with the song: chosen from the tone picker,
    /// or edited in the Sound chain window. An edit with
    /// undo, so the change marks the song modified and is replayed after a crash.
    pub(super) fn set_track_tone(&mut self, track: usize, tone: Tone) {
        self.set_track_tone_merged(track, tone, true);
    }

    /// [`Self::set_track_tone`]; `merge` continues the previous undo step (one knob drag).
    fn set_track_tone_merged(&mut self, track: usize, tone: Tone, merge: bool) {
        if tone
            .chain
            .blocks
            .iter()
            .filter(|b| b.choice == BlockChoice::Sends)
            .count()
            > 1
        {
            self.notice = Some(
                "This sound already has a Send block. Move it or change what it sends to."
                    .to_owned(),
            );
            return;
        }
        let Some(player) = self.track_player(track) else {
            return;
        };
        if !player.drums {
            self.note_tone_basis(track, &player, &tone);
        }
        let Some(mut sound) = self.open_drum_sound(track) else {
            return;
        };
        // The song keeps what this track now plays, undoable at once.
        sound.tone = Some(crate::settings::PresetTone::of(player.program, &tone));
        self.set_track_sound(track, sound, merge);
    }

    /// Before `track`'s tone becomes `tone`: when the tone it plays now is a built-in or
    /// saved one, that is the tone the new one was dialed in from (a choice from a list
    /// becomes the basis of the next change). A tone that is itself named needs none.
    fn note_tone_basis(&mut self, track: usize, player: &TrackPlayer, tone: &Tone) {
        let old = self.track_chain_tone(track, player, tone.kind);
        let default_tone = self
            .playback
            .track_default_tone_name(track, player.program, tone.kind);
        let presets = &self.settings.string_presets;
        let chosen = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.tone_choice.get(&track));
        let named =
            |tone: &Tone| match current_tone_choice(tone, chosen, default_tone.as_deref(), presets)
            {
                Some(PickerChoice::BuiltIn(name) | PickerChoice::Saved { name, .. }) => Some(name),
                _ => None,
            };
        let new_name = named(tone);
        let old_name = named(&old);
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if let Some(name) = new_name.or(old_name) {
            tab.tone_basis.insert(track, name);
        }
    }

    /// The name `track`'s tone shows under (see [`tone_display_name`]).
    pub(super) fn track_tone_name(&self, track: usize, current: Option<&PickerChoice>) -> String {
        let basis = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.tone_basis.get(&track));
        super::tone_picker::tone_display_name(current, basis.map(String::as_str))
    }

    /// Puts `block` into the first empty place of `track`'s chain: a block dropped on the
    /// track's mixer strip or copied onto its board. Hears it at once, undoable, and opens
    /// that chain window so the block is seen.
    pub(super) fn paste_block_into_track(
        &mut self,
        track: usize,
        block: crate::chain_settings::BlockSetting,
    ) {
        let Some(player) = self.track_player(track) else {
            return;
        };
        if player.drums {
            self.notice = Some(
                "A drum kit's own chain is its parts: drop the block on a part's strip (Kick, \
                 Snare, …) or open its sound chain and choose a part."
                    .to_owned(),
            );
            return;
        }
        let kind = match player.engine {
            TrackEngine::Modelled(kind) => kind,
            TrackEngine::SoundFont | TrackEngine::MidiOut | TrackEngine::Plugin => {
                player.preset_kind.unwrap_or(StringKind::Steel)
            }
        };
        let mut tone = self.track_chain_tone(track, &player, kind);
        if let Some(place) = super::sound_chain::first_empty(&tone.chain) {
            if let Some(slot) = tone.chain.blocks.get_mut(place) {
                *slot = block;
            }
            self.set_track_tone_merged(track, tone, false);
            self.open_sound_chain(track);
        } else {
            self.notice = Some(format!(
                "{}'s chain has no empty place: open it and paste the block into a place.",
                self.track_name(track)
            ));
        }
    }

    /// [`Self::paste_block_into_track`] for a drum part's chain (also what a drop on the
    /// part's strip or its button does).
    pub(super) fn paste_block_into_part(
        &mut self,
        track: usize,
        part: DrumPart,
        block: crate::chain_settings::BlockSetting,
    ) {
        let mut own = self.track_drum_part(track, part);
        if let Some(place) = super::sound_chain::first_empty(&own.chain) {
            if let Some(slot) = own.chain.blocks.get_mut(place) {
                *slot = block;
            }
            self.set_track_drum_part(track, part, Some(own), false);
            self.open_sound_chain_part(track, part);
        } else {
            self.notice = Some(format!(
                "The {}'s chain has no empty place: open it and paste the block into a \
                 place.",
                part.label()
            ));
        }
    }

    /// The kit's room as the song has it (its own, or the built-in short one).
    pub(super) fn drum_room(&self, track: usize) -> crate::chain_settings::BlockSetting {
        self.drum_mix(track)
            .map_or_else(crate::chain_settings::default_drum_room, |mix| mix.room)
    }

    /// The room the kit of `track` starts with.
    pub(super) fn built_in_drum_room(&self, track: usize) -> crate::chain_settings::BlockSetting {
        self.track_player(track)
            .and_then(|player| player.kit)
            .and_then(DrumPreset::default_of)
            .map_or_else(crate::chain_settings::default_drum_room, |start| {
                start.room.clone()
            })
    }

    /// Gives the kit `track` its room (a reverb, always all wet), heard at once and kept
    /// with the song.
    pub(super) fn set_track_drum_room(
        &mut self,
        track: usize,
        room: crate::chain_settings::BlockSetting,
        merge: bool,
    ) {
        let Some(mut sound) = self.open_drum_sound(track) else {
            return;
        };
        sound.drum_room = Some(room);
        self.set_track_sound(track, sound, merge);
    }

    /// Sets the kit `track`'s own send into its room (0-127), heard at once.
    pub(super) fn set_track_drum_room_send(&mut self, track: usize, value: u8) {
        let Some(mut sound) = self.open_drum_sound(track) else {
            return;
        };
        sound.drum_room_send = value.min(127);
        // One slider drag is one undo step.
        self.set_track_sound(track, sound, true);
    }

    /// Lets `source` play `track`.
    pub(super) fn choose_sound_source(&mut self, track: usize, source: SoundSource) {
        let Some(player) = self.track_player(track) else {
            return;
        };
        match source {
            SoundSource::Samples => {
                let kit = RecordedKit::for_program(player.program).unwrap_or(RecordedKit::Muldjord);
                if player.kit.is_none()
                    && let Some(preset) = DrumPreset::default_of(kit)
                {
                    self.play_drum_preset(track, preset);
                }
            }
            // From the samples to the SoundFont: the samples' mix is not for its drums.
            SoundSource::Engine(TrackEngine::SoundFont)
                if player.drums && player.engine == TrackEngine::SoundFont =>
            {
                if player.kit.is_some() {
                    self.play_soundfont_drums(track);
                }
            }
            SoundSource::Engine(TrackEngine::SoundFont) if player.drums => {
                self.play_soundfont_drums(track);
            }
            SoundSource::Engine(engine) => self.set_track_engine(track, engine),
        }
    }

    /// Plays drum track `track` with the preset or General MIDI kit a sound list's row
    /// chose. False when the row is neither, or the track no drum track.
    pub(super) fn choose_drum_preset(&mut self, track: usize, choice: &PickerChoice) -> bool {
        let Some(player) = self.track_player(track).filter(|player| player.drums) else {
            return false;
        };
        if let PickerChoice::DrumKit(program) = choice {
            // A saved mix of the SoundFont's kit is left for the plain kit.
            let saved = matches!(self.drum_choice(track), Some(PickerChoice::Saved { .. }));
            if player.kit.is_some() || (saved && player.engine == TrackEngine::SoundFont) {
                self.play_soundfont_drums(track);
            }
            if *program != player.program {
                self.set_selected_sound_program(track, *program);
            }
            return true;
        }
        let Some(preset) = drum_preset_of(choice, &self.settings.drum_presets).cloned() else {
            return false;
        };
        self.remember_tone_choice(track, choice.clone());
        self.play_drum_preset(track, &preset);
        true
    }

    fn play_drum_preset(&mut self, track: usize, preset: &DrumPreset) {
        let (Some(player), Some(mut sound)) =
            (self.track_player(track), self.open_track_sound(track))
        else {
            return;
        };
        sound.engine = None;
        sound.play_drum_preset(preset, self.drum_tone(track, &player));
        self.set_track_sound(track, sound, false);
        if preset.recorded().is_none() && preset.program != player.program {
            self.set_selected_sound_program(track, preset.program);
        }
    }

    fn play_soundfont_drums(&mut self, track: usize) {
        if let Some(mut sound) = self.open_track_sound(track) {
            sound.engine = None;
            sound.play_soundfont_drums();
            self.set_track_sound(track, sound, false);
        }
    }

    /// A tone to carry the chain of the drum track `track`.
    fn drum_tone(&self, track: usize, player: &TrackPlayer) -> crate::settings::PresetTone {
        let kind = player.preset_kind.unwrap_or(StringKind::Steel);
        let tone = self.shown_tone(track, player.program, kind);
        crate::settings::PresetTone::of(player.program, &tone)
    }

    /// The kit and the mix that `sound` of a drum track plays.
    fn drum_mix_of(&self, sound: &TrackSound, player: &TrackPlayer) -> DrumPreset {
        sound.drum_mix(player.kit, player.program, |part| {
            self.playback.kit_drum_part_chain(part)
        })
    }

    /// Every sound of the drum tracks of `tab`'s song, by its track and place there.
    fn drum_sounds(&self, tab: &Tab) -> Vec<((usize, usize), TrackPlayer, TrackSound)> {
        let song = tab.sound_song();
        let drums = (0..song.track_count()).filter(|&track| {
            let view = song.track(TrackIndex::new(track));
            view.is_some_and(|view| view.is_percussion())
        });
        let mut sounds = Vec::new();
        for track in drums {
            let all = tab.track_sounds(track);
            for sound in 0..song.sound_count(TrackIndex::new(track)).max(1) {
                if let Some(player) = self.track_player_for(tab, track, sound) {
                    let own = all.sound(sound).unwrap_or_default();
                    sounds.push(((track, sound), player, own));
                }
            }
        }
        sounds
    }

    /// The preset or General MIDI kit the first sound of drum track `track` plays, if its mix is
    /// just that.
    pub(super) fn first_drum_choice(&self, track: usize) -> Option<PickerChoice> {
        let tab = self.tabs.get(self.active)?;
        let player = self.track_player_for(tab, track, 0)?;
        let sound = tab.track_sounds(track).sound(0)?;
        if !player.drums {
            return None;
        }
        if player.kit.is_none() && !sound.has_drum_mix() {
            return Some(PickerChoice::DrumKit(player.program));
        }
        let mix = self.drum_mix_of(&sound, &player);
        current_drum_choice(
            &mix,
            tab.tone_choice.get(&track),
            &self.settings.drum_presets,
        )
    }

    /// The kit and the mix drum track `track` of the open document plays.
    pub(super) fn drum_mix(&self, track: usize) -> Option<DrumPreset> {
        let player = self.track_player(track).filter(|player| player.drums)?;
        Some(self.drum_mix_of(&self.open_track_sound(track)?, &player))
    }

    /// Every part of drum track `track` as it is mixed, and the kit's send into its room.
    pub(super) fn track_drum_parts(&self, track: usize) -> Option<(Vec<TrackDrumPart>, u8)> {
        let mix = self.drum_mix(track)?;
        let sound = self.open_track_sound(track)?;
        Some((mixed_parts(&mix, &sound), mix.room_send))
    }

    /// The preset drum track `track` plays, while its mix is just that.
    pub(super) fn drum_choice(&self, track: usize) -> Option<PickerChoice> {
        let chosen = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.tone_choice.get(&track));
        let player = self.track_player(track).filter(|player| player.drums)?;
        if player.kit.is_none() && !self.open_track_sound(track)?.has_drum_mix() {
            return Some(PickerChoice::DrumKit(player.program));
        }
        current_drum_choice(&self.drum_mix(track)?, chosen, &self.settings.drum_presets)
    }

    /// The parts of drum track `track` that differ from where its kit starts.
    pub(super) fn dialed_in_parts(&self, track: usize) -> Vec<DrumPart> {
        let kit = self.track_player(track).and_then(|player| player.kit);
        if let (Some(start), Some(mix)) =
            (kit.and_then(DrumPreset::default_of), self.drum_mix(track))
        {
            return DrumPart::ALL
                .into_iter()
                .filter(|&part| mix.part(part) != start.part(part))
                .collect();
        }
        let sound = self.open_track_sound(track).unwrap_or_default();
        sound
            .drum_parts
            .iter()
            .filter_map(DrumPartSound::part)
            .collect()
    }

    /// The sound of `track` to change its drum mix in: a recorded kit still on its built-in
    /// mix gets the whole of it as the song's own, so the rest stays as it is.
    fn open_drum_sound(&self, track: usize) -> Option<TrackSound> {
        let mut sound = self.open_track_sound(track)?;
        if let Some(player) = self.track_player(track)
            && let Some(start) = player.kit.and_then(DrumPreset::default_of)
            && !sound.has_drum_mix()
        {
            sound.play_drum_preset(start, self.drum_tone(track, &player));
        }
        Some(sound)
    }

    /// Sets how the hits of the drum track `track` differ from the written ones,
    /// heard at once.
    pub(super) fn set_humanize(&mut self, track: usize, humanize: Humanize) {
        if let Some(mut sound) = self.open_track_sound(track) {
            sound.humanize = humanize.sanitized();
            // One knob's drag is one undo step.
            self.set_track_sound(track, sound, true);
        }
    }

    /// Hands how the open document's drum tracks are played to playback.
    fn sync_drum_kits(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let kits = self
            .drum_sounds(tab)
            .into_iter()
            .filter_map(|(sound, player, _)| {
                let drums = DrumPlaying {
                    kit: player.kit,
                    humanize: player.humanize,
                };
                // Else the SoundFont plays them as they are written.
                let own = drums.kit.is_some() || drums.humanize != Humanize::default();
                (player.can_humanize() && own).then_some((sound, drums))
            })
            .collect();
        self.playback.set_drum_kits(kits);
    }

    /// Hands the open document's kits' rooms and own sends to playback.
    pub(super) fn sync_drum_rooms(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let rooms = self
            .drum_sounds(tab)
            .into_iter()
            .map(|(sound, player, own)| {
                let mix = self.drum_mix_of(&own, &player);
                let room = crate::playback::DrumRoomChoice {
                    room: mix.room,
                    send: mix.room_send,
                };
                (sound, room)
            })
            .collect();
        self.playback.set_drum_rooms(rooms);
    }

    /// Forgets the tone that came with the song for `track`, so it plays its program's
    /// default again.
    pub(super) fn reset_track_tone(&mut self, track: usize) {
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        // Back on the built-in tone: a saved one with the same settings is not the one.
        if let Some(tab) = self.tabs.get_mut(self.active) {
            tab.tone_choice.remove(&track);
        }
        let kit = self.track_player(track).and_then(|player| player.kit);
        if let Some(start) = kit.and_then(DrumPreset::default_of) {
            self.play_drum_preset(track, start);
            return;
        }
        if sound.tone.take().is_some() {
            self.set_track_sound(track, sound, false);
        }
    }

    /// Sets `track`'s send into the mixer's compressor bus (0-127), heard at once. It is
    /// kept with the song (in its notes), not with the settings.
    pub(super) fn set_comp_send(&mut self, track: usize, value: u8) {
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        sound.comp_send = value.min(127);
        // One slider drag is one undo step.
        self.set_track_sound(track, sound, true);
    }

    /// Sets `track`'s input trim before its chain, in dB, heard at once. It is kept with
    /// the song, not with the settings.
    pub(super) fn set_track_trim(&mut self, track: usize, db: f32) {
        let Some(mut sound) = self.open_track_sound(track) else {
            return;
        };
        sound.trim_db = Some(if db.is_finite() {
            db.clamp(-24.0, 24.0)
        } else {
            self.default_trim_db(track)
        });
        // One slider drag is one undo step.
        self.set_track_sound(track, sound, true);
    }

    /// Hands the open document's input trims to playback, so they are heard.
    pub(super) fn sync_trims(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let mut trims: Vec<((usize, usize), f32)> = Vec::new();
        for track in 0..song.track_count() {
            let count = tab.track_sounds(track).sound_count();
            for sound in 0..count {
                let own = tab
                    .track_sounds(track)
                    .sound(sound)
                    .and_then(|sound| sound.trim_db);
                let default = self
                    .track_player_for(tab, track, sound)
                    .map_or(0.0, |player| {
                        crate::chain_settings::default_trim_db(player.engine)
                    });
                trims.push(((track, sound), own.unwrap_or(default)));
            }
        }
        self.playback.set_trims(trims);
    }

    /// The input trim `track` of `tab`'s document plays with: the song's own, else where
    /// its player starts (the modelled strings lower than a SoundFont or MIDI-out track).
    pub(super) fn track_trim_db_in(&self, tab: &Tab, track: usize) -> f32 {
        tab.track_sound(track)
            .trim_db
            .unwrap_or_else(|| self.default_trim_db_in(tab, track))
    }

    /// Where `track` of the open document's input trim starts, for what plays it now.
    pub(super) fn default_trim_db(&self, track: usize) -> f32 {
        self.tabs
            .get(self.active)
            .map_or(0.0, |tab| self.default_trim_db_in(tab, track))
    }

    /// The same for `tab`'s document.
    fn default_trim_db_in(&self, tab: &Tab, track: usize) -> f32 {
        self.track_player_in(tab, track).map_or(0.0, |player| {
            crate::chain_settings::default_trim_db(player.engine)
        })
    }

    /// Hands the open document's comp sends to playback, so they are heard.
    pub(super) fn sync_comp_sends(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let sends: Vec<(usize, u8)> = tab
            .sound()
            .tracks
            .iter()
            .enumerate()
            .map(|(track, sound)| (track, sound.comp_send))
            .filter(|&(_, value)| value != 0)
            .collect();
        self.playback.set_comp_sends(sends);
    }

    /// Hands the open document's own tones to playback, so a song's sound is heard.
    pub(super) fn sync_track_tones(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let mut tones: std::collections::BTreeMap<usize, Tone> = tab
            .sound()
            .tracks
            .iter()
            .enumerate()
            .filter_map(|(track, sound)| Some((track, sound.tone.as_ref()?.tone()?)))
            .collect();
        // Every further sound's own tone, by its sound index.
        let mut lane_tones: std::collections::BTreeMap<(usize, usize), Tone> =
            std::collections::BTreeMap::new();
        for track in 0..song.track_count() {
            let count = tab.track_sounds(track).sound_count();
            for sound in 1..count {
                let own = tab
                    .track_sounds(track)
                    .sound(sound)
                    .and_then(|sound| sound.tone)
                    .and_then(|preset| preset.tone());
                if let Some(tone) = own {
                    lane_tones.insert((track, sound), tone);
                }
            }
        }
        // A recorded kit on its built-in mix: the chain of its own that belongs to it.
        for ((track, sound), player, own) in self.drum_sounds(tab) {
            if player.kit.is_none() || own.tone.is_some() {
                continue;
            }
            if let Some(mut tone) = self.drum_tone(track, &player).tone() {
                tone.chain = self.drum_mix_of(&own, &player).bus;
                if sound == 0 {
                    tones.insert(track, tone);
                } else {
                    lane_tones.insert((track, sound), tone);
                }
            }
        }
        // A/B on: the track plays the tone it is compared with (its built-in one when it had
        // no tone of its own, through playback's own default, levelled as it was heard).
        if let Some((track, compared)) = &self.compare_tone {
            let sound = tab.selected_sound(*track);
            match compared.clone() {
                Some(tone) if sound == 0 => tones.insert(*track, tone),
                Some(tone) => lane_tones.insert((*track, sound), tone),
                None if sound == 0 => tones.remove(track),
                None => lane_tones.remove(&(*track, sound)),
            };
        }
        self.playback.set_lane_tones(lane_tones);
        // A track made with a Guitar Pro sound the tone library maps to a tone starts on
        // that tone instead of its program's.
        // These name the lists' default row, so they stay the document's while a tone under the
        // pointer is heard (which has its own).
        let document = if tab.trying {
            tab.document.song()
        } else {
            song
        };
        let rse_tones: std::collections::BTreeMap<usize, String> = (0..document.track_count())
            .filter_map(|track| {
                let key = crate::rse_sound::of_track(document, track)?;
                Some((track, crate::tone_library::for_rse(&key)?.name.clone()))
            })
            .collect();
        self.playback.set_track_tones(&tones);
        self.playback.set_track_rse_tones(rse_tones);
    }

    /// Hands the open document's MIDI-out port and channel choices to playback. A track
    /// played by MIDI out always has a route, automatic until the user picks a port, so
    /// its notes are never routed to an output nobody opened.
    pub(super) fn sync_midi_routes(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let sound = tab.sound();
        let routes: Vec<(usize, MidiOutRoute)> = (0..song.track_count())
            .filter_map(|track| {
                if let Some(route) = sound.tracks.get(track).and_then(|own| own.midi_out.clone()) {
                    return Some((track, route));
                }
                let player = self.track_player_in(tab, track)?;
                (player.engine == TrackEngine::MidiOut).then_some((track, player.midi_out))
            })
            .collect();
        if let Err(error) = self.playback.set_midi_routes(song, routes) {
            self.notice = Some(error);
        }
    }

    /// Hands the open document's engine choices to playback (a change rebuilds the
    /// sequence; nothing happens when they are the same).
    pub(super) fn sync_track_engines(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let mut engines = Vec::new();
        for track in 0..song.track_count() {
            let count = tab.track_sounds(track).sound_count();
            for sound in 0..count {
                if let Some(player) = self.track_player_for(tab, track, sound) {
                    engines.push((track, sound, player.engine));
                }
            }
        }
        if let Err(error) = self.playback.set_lane_engines(song, engines) {
            self.notice = Some(error);
        }
    }

    /// Pins `track` to its sound `sound` (it plays only that one, whatever the switches
    /// say), or unpins it when it is pinned to that sound already.
    pub(super) fn toggle_sound_pin(&mut self, track: usize, sound: usize) {
        let Some(tab) = self.tabs.get_mut(self.active) else {
            return;
        };
        if tab.sound_pins.get(&track) == Some(&sound) {
            let _ = tab.sound_pins.remove(&track);
        } else {
            let _ = tab.sound_pins.insert(track, sound);
        }
        self.sync_sound_pins();
        // What each sound's trim is keyed by follows the lanes the pin leaves.
        self.sync_trims();
        self.sync_track_tones();
    }

    /// Hands the open document's pinned sounds to playback.
    pub(super) fn sync_sound_pins(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let pins: Vec<(usize, usize)> = (0..song.track_count())
            .filter_map(|track| Some((track, tab.pinned_sound(track)?)))
            .collect();
        if let Err(error) = self.playback.set_pinned_sounds(song, pins) {
            self.notice = Some(error);
        }
    }

    /// Hands everything the song says about its sound to playback: what plays each track,
    /// its MIDI route, its tone, its compressor send, its input trim, the drum parts it
    /// gives its own tones, and the mixer's buses. Called after every edit; the player drops what did not
    /// change.
    pub(super) fn sync_song_sound(&mut self) {
        self.with_heard_song(Self::give_song_sound);
    }

    fn give_song_sound(&mut self) {
        // First: the lanes the pins leave are what the trims and tones are keyed by.
        self.sync_sound_pins();
        self.sync_track_engines();
        self.sync_midi_routes();
        self.sync_midi_device();
        self.sync_track_instruments();
        self.sync_track_tones();
        self.sync_comp_sends();
        self.sync_trims();
        self.sync_track_drum_parts();
        self.sync_drum_rooms();
        self.sync_drum_kits();
        self.sync_song_buses();
        self.sync_song_media();
        self.sound_synced = self.sound_key();
    }

    /// Hands the open song's media sync points to playback (none when it links no media or
    /// the link is off); a change retimes the sequence in place. The browser needs them as
    /// much as the desktop: without them the score plays at its written tempo and drifts
    /// from a video synced to it.
    pub(super) fn sync_song_media(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let song = tab.sound_song();
        let state = super::media::MediaState::of_song(song);
        let points = state
            .as_ref()
            .map(super::media::MediaState::sync_points)
            .unwrap_or_default();
        let lead = state
            .as_ref()
            .filter(|state| state.enabled)
            .map_or(0, super::media::MediaState::lead);
        self.playback.set_recording_lead(lead);
        if let Err(error) = self.playback.set_media_points(song, points) {
            self.notice = Some(error);
        }
        self.sync_media_follow();
        let Some(song) = self.tabs.get(self.active).map(Tab::sound_song) else {
            return;
        };
        // The Master row's mute leaves the score out of the sequence itself, so it silences
        // MIDI output too; a change rebuilds at the same position.
        if let Err(error) = self.playback.score_mute_changed(song) {
            self.notice = Some(error);
        }
    }

    /// Hands the open song's sound to playback when it is another song or the song changed
    /// since the last time (each frame: another tab may be open now). The buses are always
    /// compared, because a song without its own follows this machine's settings.
    pub(super) fn sync_song_sound_if_changed(&mut self) {
        self.with_heard_song(|app| {
            if app.sound_key() == app.sound_synced {
                app.sync_song_buses();
            } else {
                app.give_song_sound();
            }
        });
    }

    /// Which song's state playback was last given: the open tab, its revision and (in a
    /// diff) whether the old side's sound was given.
    fn sound_key(&self) -> Option<(super::tab::TabId, u64, u8)> {
        self.tabs
            .get(self.active)
            .map(|tab| (tab.id, tab.document.editor().revision(), tab.sound_side()))
    }

    /// The chain, mixing level, mute and solo `part` of `track` plays: the song's own,
    /// else this machine's kit setting (or the built-in tone) at unity.
    pub(super) fn track_drum_part(&self, track: usize, part: DrumPart) -> TrackDrumPart {
        let own = self.open_track_sound(track).and_then(|sound| {
            sound
                .drum_parts
                .into_iter()
                .find(|own| own.part() == Some(part))
                .and_then(|own| own.track_part())
        });
        match own {
            Some(own) => own,
            None => self.drum_mix(track).map_or_else(
                || plain_part(part, self.playback.kit_drum_part_chain(part)),
                |mix| mix.part(part),
            ),
        }
    }

    /// Gives `part` of `track` settings of the song's own (a chain, level, pan, mute and
    /// solo),
    /// or `None` to follow this machine's kit again. An edit, with undo, heard at once.
    pub(super) fn set_track_drum_part(
        &mut self,
        track: usize,
        part: DrumPart,
        own: Option<TrackDrumPart>,
        merge: bool,
    ) {
        if own.as_ref().is_some_and(|part| {
            part.chain
                .blocks
                .iter()
                .any(|b| b.choice == BlockChoice::Sends)
        }) {
            self.notice = Some(
                "A drum part uses the kit's buses. Use its Room control for individual ambience."
                    .to_owned(),
            );
            return;
        }
        let Some(mut sound) = self.open_drum_sound(track) else {
            return;
        };
        let was_soloed = sound
            .drum_parts
            .iter()
            .find(|entry| entry.part() == Some(part))
            .is_some_and(|entry| entry.soloed);
        let now_soloed = own.as_ref().is_some_and(|own| own.soloed);
        sound.drum_parts.retain(|entry| entry.part() != Some(part));
        if let Some(own) = own {
            sound
                .drum_parts
                .push(DrumPartSound::of(&TrackDrumPart { part, ..own }));
        }
        // The kit's order, so the payload does not depend on the order parts were edited.
        sound
            .drum_parts
            .sort_by_key(|entry| entry.part().map_or(usize::MAX, DrumPart::index));
        // Soloing a part of a kit means hearing that kit: the track is soloed with it, so
        // the rest of the song falls silent. Un-soloing the last part un-soloes the track
        // again. One step with the part's own change.
        let any_soloed = sound
            .drum_parts
            .iter()
            .any(|entry| entry.soloed && entry.part().is_some());
        let track_soloed = self
            .tabs
            .get(self.active)
            .and_then(|tab| tab.document.song().track(TrackIndex::new(track)))
            .is_some_and(|view| view.is_soloed());
        if now_soloed != was_soloed && any_soloed != track_soloed {
            let state = sound.json();
            let merge = self.sound_merge(merge);
            self.apply_command(
                Command::Batch {
                    commands: vec![
                        Command::SetTrackSound {
                            track: TrackIndex::new(track),
                            state,
                        },
                        Command::SetTrackSolo {
                            track: TrackIndex::new(track),
                            solo: any_soloed,
                        },
                    ],
                },
                merge,
            );
        } else {
            self.set_track_sound(track, sound, merge);
        }
    }

    /// Hands the drum parts the open document gives its tracks to playback.
    pub(super) fn sync_track_drum_parts(&mut self) {
        let Some(tab) = self.tabs.get(self.active) else {
            return;
        };
        let parts = self
            .drum_sounds(tab)
            .into_iter()
            .filter_map(|(sound, player, own)| {
                let parts: Vec<TrackDrumPart> = if player.kit.is_some() {
                    // This machine's tones are for the SoundFont's drums, not for these.
                    mixed_parts(&self.drum_mix_of(&own, &player), &own)
                } else {
                    let own = own.drum_parts.iter();
                    own.filter_map(DrumPartSound::track_part).collect()
                };
                (!parts.is_empty()).then_some((sound, parts))
            })
            .collect();
        self.playback.set_track_drum_parts(parts);
    }

    /// The song's own buses, each falling back to this machine's settings when the song
    /// does not set it.
    pub(super) fn song_buses(&self) -> Buses {
        let own = self
            .tabs
            .get(self.active)
            .map(|tab| tab.sound().buses.clone())
            .unwrap_or_default();
        Buses {
            reverb: own
                .reverb
                .or_else(|| Some(self.settings.reverb_bus.clone())),
            compressor: own
                .compressor
                .or_else(|| Some(self.settings.compressor_bus.clone())),
            chorus: own
                .chorus
                .or_else(|| Some(self.settings.chorus_bus.clone())),
            master: own
                .master
                .or_else(|| Some(self.settings.master_chain.clone())),
        }
    }

    /// The chain on the master: the song's own, else this machine's (empty by default).
    pub(super) fn song_master_chain(&self) -> ChainSetting {
        self.song_buses()
            .master
            .unwrap_or_else(|| self.settings.master_chain.clone())
    }

    /// Gives the open song its own reverb bus (an edit, with undo), heard at once.
    pub(super) fn set_song_reverb_bus(&mut self, bus: ReverbBus) {
        let Some(mut buses) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.sound().buses.clone())
        else {
            return;
        };
        buses.reverb = Some(bus);
        let merge = self.sound_merge(true);
        self.apply_command(
            Command::SetSongSound {
                state: buses.json(),
            },
            merge,
        );
    }

    /// Gives the open song its own compressor bus (an edit, with undo), heard at once.
    pub(super) fn set_song_compressor_bus(&mut self, bus: CompressorBus) {
        let Some(mut buses) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.sound().buses.clone())
        else {
            return;
        };
        buses.compressor = Some(bus);
        let merge = self.sound_merge(true);
        self.apply_command(
            Command::SetSongSound {
                state: buses.json(),
            },
            merge,
        );
    }

    /// Gives the open song its own chorus bus (an edit, with undo), heard at once.
    pub(super) fn set_song_chorus_bus(&mut self, bus: crate::settings::ChorusBus) {
        let Some(mut buses) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.sound().buses.clone())
        else {
            return;
        };
        buses.chorus = Some(bus);
        let merge = self.sound_merge(true);
        self.apply_command(
            Command::SetSongSound {
                state: buses.json(),
            },
            merge,
        );
    }

    /// Gives the open song its own master chain (an edit, with undo), heard at once.
    pub(super) fn set_song_master_chain(&mut self, chain: ChainSetting) {
        let Some(mut buses) = self
            .tabs
            .get(self.active)
            .map(|tab| tab.sound().buses.clone())
        else {
            return;
        };
        buses.master = Some(chain);
        let merge = self.sound_merge(true);
        self.apply_command(
            Command::SetSongSound {
                state: buses.json(),
            },
            merge,
        );
    }

    /// Hands the open document's buses and master chain to playback, so a song's own
    /// reverb, compressor and chorus are heard (a song without them follows the
    /// settings). The player is sent a bus only when it differs from the one it runs.
    pub(super) fn sync_song_buses(&mut self) {
        let buses = self.song_buses();
        let reverb = buses.reverb.unwrap_or_default();
        if self.playback.reverb_bus() != reverb {
            self.playback.set_reverb_bus(reverb);
        }
        let compressor = buses.compressor.unwrap_or_default();
        if self.playback.compressor_bus() != compressor {
            self.playback.set_compressor_bus(compressor);
        }
        let chorus = buses.chorus.unwrap_or_default();
        if self.playback.chorus_bus() != chorus {
            self.playback.set_chorus_bus(chorus);
        }
        let master = buses.master.unwrap_or_default();
        if self.playback.master_chain() != master {
            self.playback.set_master_chain(master);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain_settings::{BlockSetting, PluginBlock};
    use crate::document::Document;
    use crate::settings::Settings;
    use gscore_edit::Keymap;

    #[test]
    fn choosing_an_acoustic_engine_sets_the_general_midi_program() {
        let ctx = egui::Context::default();
        let mut app = GuitarScoreApp::with_settings(
            &ctx,
            None,
            Keymap::default(),
            None,
            Settings::default(),
            None,
        );
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        app.push_tab(Document::new(
            std::path::PathBuf::from("song.gp"),
            song,
            gscore_session::FileFormat::Gp,
        ));
        let program = |app: &GuitarScoreApp| {
            app.document()
                .and_then(|document| document.song().track_sound(TrackIndex::new(0)))
                .map(|sound| sound.program)
        };
        app.set_track_engine(0, TrackEngine::Modelled(StringKind::Nylon));
        assert_eq!(program(&app), Some(24), "nylon");
        app.set_track_engine(0, TrackEngine::Modelled(StringKind::Steel));
        assert_eq!(program(&app), Some(25), "steel");
        // An electric engine names no single program and leaves it alone.
        app.set_track_engine(0, TrackEngine::Modelled(StringKind::Electric));
        assert_eq!(program(&app), Some(25));
    }

    #[test]
    fn the_mixer_finds_the_first_plugin_block() {
        let mut chain = ChainSetting::default();
        assert_eq!(first_plugin_block(&chain), None);
        if let Some(slot) = chain.blocks.get_mut(3) {
            *slot = BlockSetting::of(BlockChoice::Plugin);
            slot.plugin = Some(Box::new(PluginBlock {
                name: "Hall Reverb".into(),
                ..PluginBlock::default()
            }));
        }
        assert_eq!(
            first_plugin_block(&chain),
            Some((3, "Hall Reverb".to_owned()))
        );
        // A Plugin choice without a plugin (a place being chosen) is not an editor.
        if let Some(slot) = chain.blocks.get_mut(1) {
            *slot = BlockSetting::of(BlockChoice::Plugin);
        }
        assert_eq!(
            first_plugin_block(&chain),
            Some((3, "Hall Reverb".to_owned()))
        );
    }
}
