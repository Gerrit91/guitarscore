//! Differences in GuitarScore's own sound block: per paired track, the song's mixer buses
//! and the master chain.

use gscore_guitar::BLOCKS;
use gscore_model::{FieldChange, Song, TrackIndex, TrackPairing};

use crate::chain_settings::{
    BlockChoice, BlockSetting, ChainSetting, DrumPart, PluginBlock, default_drum_room,
};
use crate::describe::{
    Unit, added_block_fields, block_change_fields, block_label, block_summary, chain_summary, flag,
    removed_block_fields, string_sound_changes, with_unit,
};
use crate::labels;
use crate::playback::MidiOutRoute;
use crate::settings::{PresetTone, kind_from_id};
use crate::state::{Buses, SongState, TrackSound};

/// A block that was added, removed, replaced or had knobs changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockChange {
    /// One-based slot in the chain, when it belongs to a chain.
    pub slot: Option<usize>,
    /// Block label ("Delay", "Amp", ...), or the plugin name.
    pub label: String,
    /// What happened to the block.
    pub kind: BlockChangeKind,
    /// Knob changes, with the names the Sound chain window shows.
    pub changes: Vec<FieldChange>,
}

/// How a block changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockChangeKind {
    /// A block was added to an empty slot.
    Added,
    /// A block was removed from its slot.
    Removed,
    /// One kind of block replaced another.
    Replaced,
    /// The same block with changed knobs or settings.
    Changed,
}

/// One track's sound differences.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackSoundDiff {
    /// Zero-based old track, when it existed before.
    pub old: Option<usize>,
    /// Zero-based new track, when it exists now.
    pub new: Option<usize>,
    /// Track name (the new name when matched).
    pub name: String,
    /// The track's tone name, for an added or removed track.
    pub tone_name: Option<String>,
    /// True when the track was added.
    pub added: bool,
    /// True when the track was removed.
    pub removed: bool,
    /// True when one side's sound block did not decode.
    pub unreadable: bool,
    /// Non-chain fields (engine, MIDI route, plugin instrument, tone, string model,
    /// output level, compressor send, transpose, drum parts, sounds).
    pub fields: Vec<FieldChange>,
    /// Main chain block changes.
    pub blocks: Vec<BlockChange>,
}

/// What a bus follows when the song says nothing about it.
pub const PROGRAM_DEFAULT: &str = "program default";

/// One of the song's mixer buses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerBus {
    Reverb,
    Compressor,
    Chorus,
}

impl MixerBus {
    /// Every bus, in the mixer's order.
    pub const ALL: [MixerBus; 3] = [MixerBus::Reverb, MixerBus::Compressor, MixerBus::Chorus];

    /// What the diff and the merge call it.
    pub fn label(self) -> &'static str {
        match self {
            MixerBus::Reverb => "Reverb bus",
            MixerBus::Compressor => "Compressor bus",
            MixerBus::Chorus => "Chorus bus",
        }
    }

    /// Its level (0-127), whether it is muted and its effect, if the song has its own.
    pub fn of(self, buses: &Buses) -> Option<(u8, bool, &BlockSetting)> {
        match self {
            MixerBus::Reverb => {
                let bus = buses.reverb.as_ref()?;
                Some((bus.level, bus.muted, &bus.block))
            }
            MixerBus::Compressor => {
                let bus = buses.compressor.as_ref()?;
                Some((bus.level, bus.muted, &bus.block))
            }
            MixerBus::Chorus => {
                let bus = buses.chorus.as_ref()?;
                Some((bus.level, bus.muted, &bus.block))
            }
        }
    }
}

/// One mixer bus's differences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BusChange {
    pub bus: MixerBus,
    pub fields: Vec<FieldChange>,
}

/// All sound-block differences between two songs.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SoundDiff {
    /// Per paired track.
    pub tracks: Vec<TrackSoundDiff>,
    /// The song's mixer buses that differ.
    pub buses: Vec<BusChange>,
    /// The master chain's block changes.
    pub master: Vec<BlockChange>,
}

struct Decoded {
    state: Option<SongState>,
    unreadable: bool,
}

fn decode(song: &Song) -> Decoded {
    match SongState::of_song(song) {
        Ok(state) => Decoded {
            state,
            unreadable: false,
        },
        Err(_) => Decoded {
            state: None,
            unreadable: true,
        },
    }
}

fn sound_of(decoded: &Decoded, track: usize) -> TrackSound {
    decoded
        .state
        .as_ref()
        .and_then(|state| state.track(track))
        .map(|entry| entry.sound.clone())
        .unwrap_or_default()
}

fn track_name(song: &Song, track: usize) -> Option<String> {
    song.track(TrackIndex::new(track))
        .map(|view| view.name().to_owned())
}

fn is_kit(song: &Song, track: usize) -> bool {
    song.track(TrackIndex::new(track))
        .is_some_and(|view| view.is_percussion())
}

fn tone_label(tone: &PresetTone) -> String {
    match kind_from_id(&tone.kind) {
        Some(kind) => labels::kind_name(kind).to_owned(),
        None if !tone.kind.is_empty() => tone.kind.clone(),
        None => "unknown".to_owned(),
    }
}

fn tone_value_label(sound: &TrackSound) -> String {
    match &sound.tone {
        Some(tone) => tone_label(tone),
        None => "default".to_owned(),
    }
}

fn tone_name_of_song(song: &Song, track: usize, sound: &TrackSound) -> String {
    if let Some(tone) = &sound.tone {
        return tone_label(tone);
    }
    match song.track_sound(TrackIndex::new(track)) {
        Some(sound) if sound.percussion => "Drum kit".to_owned(),
        Some(sound) => gscore_model::program_name(sound.program).to_owned(),
        None => "none".to_owned(),
    }
}

fn route_label(route: Option<&MidiOutRoute>) -> String {
    route.map_or_else(|| "automatic".to_owned(), MidiOutRoute::label)
}

fn plugin_name(plugin: &PluginBlock) -> String {
    let name = plugin.name.trim();
    if name.is_empty() {
        labels::PLUGIN.to_owned()
    } else {
        name.to_owned()
    }
}

fn plugin_identity_differs(old: &PluginBlock, new: &PluginBlock) -> bool {
    old.library != new.library
        || old.id != new.id
        || old.name != new.name
        || old.vendor != new.vendor
}

fn plugin_setting_changed(old: &PluginBlock, new: &PluginBlock) -> bool {
    old.state != new.state || old.values != new.values
}

fn plugin_instrument_changes(
    old: Option<&PluginBlock>,
    new: Option<&PluginBlock>,
) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    match (old, new) {
        (None, None) => {}
        (None, Some(plugin)) => {
            changes.push(FieldChange {
                what: "plugin instrument",
                before: "none".to_owned(),
                after: plugin_name(plugin),
            });
            if plugin_setting_changed(&PluginBlock::default(), plugin) {
                changes.push(FieldChange {
                    what: "plugin settings",
                    before: "none".to_owned(),
                    after: "changed".to_owned(),
                });
            }
        }
        (Some(plugin), None) => {
            changes.push(FieldChange {
                what: "plugin instrument",
                before: plugin_name(plugin),
                after: "none".to_owned(),
            });
        }
        (Some(old), Some(new)) => {
            if plugin_identity_differs(old, new) {
                changes.push(FieldChange {
                    what: "plugin instrument",
                    before: plugin_name(old),
                    after: plugin_name(new),
                });
            }
            if plugin_setting_changed(old, new) {
                changes.push(FieldChange {
                    what: "plugin settings",
                    before: "previous".to_owned(),
                    after: "changed".to_owned(),
                });
            }
        }
    }
    changes
}

fn plugin_block_changes(old: Option<&PluginBlock>, new: Option<&PluginBlock>) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    match (old, new) {
        (None, None) => {}
        (None, Some(plugin)) => changes.push(FieldChange {
            what: labels::PLUGIN,
            before: "none".to_owned(),
            after: plugin_name(plugin),
        }),
        (Some(plugin), None) => changes.push(FieldChange {
            what: labels::PLUGIN,
            before: plugin_name(plugin),
            after: "none".to_owned(),
        }),
        (Some(old), Some(new)) => {
            if plugin_identity_differs(old, new) {
                changes.push(FieldChange {
                    what: labels::PLUGIN,
                    before: plugin_name(old),
                    after: plugin_name(new),
                });
            }
            if plugin_setting_changed(old, new) {
                changes.push(FieldChange {
                    what: "Plugin settings",
                    before: "previous".to_owned(),
                    after: "changed".to_owned(),
                });
            }
        }
    }
    changes
}

/// How the block `old` differs from `new`, at `slot` of a chain (1 = first) or on its own.
pub fn compare_block(
    slot: Option<usize>,
    old: &BlockSetting,
    new: &BlockSetting,
) -> Option<BlockChange> {
    let old_empty = old.choice == BlockChoice::Empty;
    let new_empty = new.choice == BlockChoice::Empty;
    match (old_empty, new_empty) {
        (true, true) => None,
        (true, false) => Some(BlockChange {
            slot,
            label: block_label(new),
            kind: BlockChangeKind::Added,
            changes: added_block_fields(new),
        }),
        (false, true) => Some(BlockChange {
            slot,
            label: block_label(old),
            kind: BlockChangeKind::Removed,
            changes: removed_block_fields(old),
        }),
        (false, false) if old.choice != new.choice => {
            let old_label = block_label(old);
            let new_label = block_label(new);
            Some(BlockChange {
                slot,
                label: new_label.clone(),
                kind: BlockChangeKind::Replaced,
                changes: vec![FieldChange {
                    what: "Block",
                    before: old_label,
                    after: new_label,
                }],
            })
        }
        (false, false) if old.choice == BlockChoice::Plugin => {
            let mut changes = plugin_block_changes(old.plugin.as_deref(), new.plugin.as_deref());
            if old.bypass != new.bypass {
                changes.push(FieldChange {
                    what: labels::BYPASS,
                    before: flag(old.bypass),
                    after: flag(new.bypass),
                });
            }
            (!changes.is_empty()).then(|| BlockChange {
                slot,
                label: block_label(new),
                kind: BlockChangeKind::Changed,
                changes,
            })
        }
        (false, false) => {
            let changes = block_change_fields(old, new);
            (!changes.is_empty()).then(|| BlockChange {
                slot,
                label: block_label(new),
                kind: BlockChangeKind::Changed,
                changes,
            })
        }
    }
}

/// How the blocks of the chain `old` differ from those of `new`, place by place.
pub fn compare_chain(old: &ChainSetting, new: &ChainSetting) -> Vec<BlockChange> {
    let mut changes = Vec::new();
    for index in 0..BLOCKS {
        let (Some(old_block), Some(new_block)) = (old.blocks.get(index), new.blocks.get(index))
        else {
            continue;
        };
        if let Some(change) = compare_block(Some(index.saturating_add(1)), old_block, new_block) {
            changes.push(change);
        }
    }
    changes
}

fn optional_db(value: Option<f32>) -> String {
    value.map_or_else(|| "default".to_owned(), |value| with_unit(value, Unit::Db))
}

/// The part `id` of a kit as it plays when the song stores nothing for it: at unity, in
/// the middle, dry and without effects.
fn unset_part(id: &str) -> crate::state::DrumPartSound {
    crate::state::DrumPartSound {
        part: id.to_owned(),
        chain: ChainSetting::default(),
        level: 127,
        pan: 64,
        muted: false,
        room: 0,
        soloed: false,
    }
}

/// The part `id` in `parts`, or as it plays when it is not there.
pub fn drum_part(
    parts: &[crate::state::DrumPartSound],
    id: DrumPart,
) -> crate::state::DrumPartSound {
    let stored = parts.iter().find(|part| part.part == id.id());
    stored.cloned().unwrap_or_else(|| unset_part(id.id()))
}

fn drum_part_changes(
    old: &[crate::state::DrumPartSound],
    new: &[crate::state::DrumPartSound],
) -> Vec<FieldChange> {
    let mut ids: Vec<String> = Vec::new();
    for part in old.iter().chain(new.iter()) {
        if !ids.contains(&part.part) {
            ids.push(part.part.clone());
        }
    }
    ids.sort_by(|a, b| {
        let rank = |id: &str| {
            DrumPart::from_id(id)
                .map(DrumPart::index)
                .unwrap_or(usize::MAX)
        };
        rank(a).cmp(&rank(b)).then_with(|| a.cmp(b))
    });
    let mut changes = Vec::new();
    for id in ids {
        let part = |list: &[crate::state::DrumPartSound]| {
            let stored = list.iter().find(|part| part.part == id);
            stored.cloned().unwrap_or_else(|| unset_part(&id))
        };
        let (old_part, new_part) = (part(old), part(new));
        if old_part.level != new_part.level {
            changes.push(FieldChange {
                what: labels::drum_part_field(&id, "level"),
                before: old_part.level.to_string(),
                after: new_part.level.to_string(),
            });
        }
        if old_part.pan != new_part.pan {
            changes.push(FieldChange {
                what: labels::drum_part_field(&id, "pan"),
                before: old_part.pan.to_string(),
                after: new_part.pan.to_string(),
            });
        }
        if old_part.muted != new_part.muted {
            changes.push(FieldChange {
                what: labels::drum_part_field(&id, "muted"),
                before: flag(old_part.muted),
                after: flag(new_part.muted),
            });
        }
        if old_part.soloed != new_part.soloed {
            changes.push(FieldChange {
                what: labels::drum_part_field(&id, "soloed"),
                before: flag(old_part.soloed),
                after: flag(new_part.soloed),
            });
        }
        if old_part.room != new_part.room {
            changes.push(FieldChange {
                what: labels::drum_part_field(&id, "room"),
                before: old_part.room.to_string(),
                after: new_part.room.to_string(),
            });
        }
        if old_part.chain != new_part.chain {
            changes.push(FieldChange {
                what: labels::drum_part_field(&id, "chain"),
                before: chain_summary(&old_part.chain),
                after: chain_summary(&new_part.chain),
            });
        }
    }
    changes
}

/// The messages a sound sends, in words.
fn messages_label(messages: &[gscore_model::MidiMessage]) -> String {
    if messages.is_empty() {
        return "none".to_owned();
    }
    gscore_model::MidiMessage::list_text(messages)
}

fn sound_settings_summary(sound: &crate::state::SoundSettings) -> String {
    let mut parts = Vec::new();
    if let Some(engine) = sound.engine {
        parts.push(format!("engine {}", engine.label()));
    }
    if let Some(route) = &sound.midi_out {
        parts.push(format!("MIDI out {}", route.label()));
    }
    if let Some(plugin) = &sound.instrument {
        let mut detail = format!("plugin {}", plugin_name(plugin));
        if plugin_setting_changed(&PluginBlock::default(), plugin) {
            detail.push_str(", settings changed");
        }
        parts.push(detail);
    }
    if sound.comp_send != 0 {
        parts.push(format!("compressor send {}", sound.comp_send));
    }
    if let Some(tone) = &sound.tone {
        parts.push(format!("tone {}", tone_label(tone)));
    }
    if !sound.drum_parts.is_empty() {
        parts.push(format!("drum parts {}", sound.drum_parts.len()));
    }
    if sound.trim_db.is_some() {
        parts.push(format!("input trim {}", optional_db(sound.trim_db)));
    }
    if !crate::state::is_as_written(&sound.humanize) {
        let humanize = crate::state::humanize_label(sound.humanize);
        parts.push(format!("humanize {humanize}"));
    }
    if sound.drum_kit.is_some() {
        let kit = crate::state::drum_kit_label(sound.drum_kit.as_deref());
        parts.push(format!("drums {kit}"));
    }
    if let Some(room) = &sound.drum_room {
        parts.push(format!("drum room {}", block_summary(room)));
    }
    if sound.drum_room_send != 0 {
        parts.push(format!("drum room send {}", sound.drum_room_send));
    }
    if !sound.midi.is_empty() {
        parts.push(format!("MIDI messages {}", messages_label(&sound.midi)));
    }
    if parts.is_empty() {
        "defaults".to_owned()
    } else {
        parts.join(", ")
    }
}

fn further_sound_changes(
    old: &[crate::state::SoundSettings],
    new: &[crate::state::SoundSettings],
) -> Vec<FieldChange> {
    let mut changes = Vec::new();
    let count = old.len().max(new.len());
    for index in 0..count {
        let old_sound = old.get(index);
        let new_sound = new.get(index);
        if old_sound == new_sound {
            continue;
        }
        let sound_number = index.saturating_add(2);
        let before = old_sound.map_or_else(
            || "none".to_owned(),
            |sound| format!("sound {sound_number}: {}", sound_settings_summary(sound)),
        );
        let after = new_sound.map_or_else(
            || "none".to_owned(),
            |sound| format!("sound {sound_number}: {}", sound_settings_summary(sound)),
        );
        changes.push(FieldChange {
            what: "further sound",
            before,
            after,
        });
    }
    changes
}

/// What differs between two tracks' sound settings outside their tone (its chain and
/// strings).
pub fn compare_settings(old: &TrackSound, new: &TrackSound) -> Vec<FieldChange> {
    let without_tone = |sound: &TrackSound| TrackSound {
        tone: None,
        ..sound.clone()
    };
    compare_track_fields(&without_tone(old), &without_tone(new))
}

pub(crate) fn compare_track_fields(old: &TrackSound, new: &TrackSound) -> Vec<FieldChange> {
    let mut fields = Vec::new();
    // None is what the instrument plays by itself, which is no fixed engine.
    let engine = |sound: &TrackSound| {
        let own = || "default".to_owned();
        sound
            .engine
            .map_or_else(own, |engine| engine.label().to_owned())
    };
    if old.engine != new.engine {
        fields.push(FieldChange {
            what: "engine",
            before: engine(old),
            after: engine(new),
        });
    }
    if old.midi_out != new.midi_out {
        fields.push(FieldChange {
            what: "MIDI out",
            before: route_label(old.midi_out.as_ref()),
            after: route_label(new.midi_out.as_ref()),
        });
    }
    fields.extend(plugin_instrument_changes(
        old.instrument.as_deref(),
        new.instrument.as_deref(),
    ));
    let old_tone_label = tone_value_label(old);
    let new_tone_label = tone_value_label(new);
    if old_tone_label != new_tone_label {
        fields.push(FieldChange {
            what: "tone",
            before: old_tone_label,
            after: new_tone_label,
        });
    }
    if let (Some(old_tone), Some(new_tone)) = (&old.tone, &new.tone) {
        let old_sound = match kind_from_id(&old_tone.kind) {
            Some(kind) => old_tone.sound.for_kind(kind),
            None => old_tone.sound,
        };
        let new_sound = match kind_from_id(&new_tone.kind) {
            Some(kind) => new_tone.sound.for_kind(kind),
            None => new_tone.sound,
        };
        fields.extend(string_sound_changes(&old_sound, &new_sound));
    }
    if old.trim_db != new.trim_db {
        fields.push(FieldChange {
            what: labels::INPUT_TRIM,
            before: optional_db(old.trim_db),
            after: optional_db(new.trim_db),
        });
    }
    if old.humanize != new.humanize {
        fields.push(FieldChange {
            what: "humanize",
            before: crate::state::humanize_label(old.humanize),
            after: crate::state::humanize_label(new.humanize),
        });
    }
    if old.drum_kit != new.drum_kit {
        fields.push(FieldChange {
            what: "recorded drums",
            before: crate::state::drum_kit_label(old.drum_kit.as_deref()),
            after: crate::state::drum_kit_label(new.drum_kit.as_deref()),
        });
    }
    let room = |sound: &TrackSound| sound.drum_room.clone().unwrap_or_else(default_drum_room);
    if room(old) != room(new) {
        let summary = |room: &Option<BlockSetting>| {
            room.as_ref()
                .map_or_else(|| "built-in".to_owned(), block_summary)
        };
        fields.push(FieldChange {
            what: "drum room",
            before: summary(&old.drum_room),
            after: summary(&new.drum_room),
        });
    }
    if old.drum_room_send != new.drum_room_send {
        fields.push(FieldChange {
            what: "drum room send",
            before: old.drum_room_send.to_string(),
            after: new.drum_room_send.to_string(),
        });
    }
    if old.midi != new.midi {
        fields.push(FieldChange {
            what: "MIDI messages",
            before: messages_label(&old.midi),
            after: messages_label(&new.midi),
        });
    }
    if old.comp_send != new.comp_send {
        fields.push(FieldChange {
            what: "compressor send",
            before: old.comp_send.to_string(),
            after: new.comp_send.to_string(),
        });
    }
    if old.performer != new.performer {
        fields.push(FieldChange {
            what: "played by",
            before: old.performer.clone(),
            after: new.performer.clone(),
        });
    }
    if old.transpose != new.transpose {
        fields.push(FieldChange {
            what: "playback transpose",
            before: old.transpose.to_string(),
            after: new.transpose.to_string(),
        });
    }
    fields.extend(drum_part_changes(&old.drum_parts, &new.drum_parts));
    fields.extend(further_sound_changes(&old.sounds, &new.sounds));
    fields
}

fn bus_block_changes(
    old: &BlockSetting,
    new: &BlockSetting,
    block_what: &'static str,
) -> Vec<FieldChange> {
    if old.choice != new.choice {
        return vec![FieldChange {
            what: block_what,
            before: block_summary(old),
            after: block_summary(new),
        }];
    }
    if old.choice == BlockChoice::Plugin {
        let mut changes = plugin_block_changes(old.plugin.as_deref(), new.plugin.as_deref());
        if old.bypass != new.bypass {
            changes.push(FieldChange {
                what: labels::BYPASS,
                before: flag(old.bypass),
                after: flag(new.bypass),
            });
        }
        changes
    } else {
        block_change_fields(old, new)
    }
}

/// What changed of one bus: its level, whether it is muted and its effect, or the whole bus
/// where only one song has settings of its own for it.
fn compare_bus(bus: MixerBus, old: &Buses, new: &Buses) -> Vec<FieldChange> {
    let whole = |side: Option<(u8, bool, &BlockSetting)>| {
        side.map_or_else(
            || PROGRAM_DEFAULT.to_owned(),
            |(level, muted, block)| {
                let muted = flag(muted);
                format!("level {level}, muted {muted}, {}", block_summary(block))
            },
        )
    };
    let field = |what, before, after| FieldChange {
        what,
        before,
        after,
    };
    match (bus.of(old), bus.of(new)) {
        (None, None) => Vec::new(),
        (Some((old_level, old_muted, old)), Some((new_level, new_muted, new))) => {
            let mut fields = Vec::new();
            if old_level != new_level {
                fields.push(field("level", old_level.to_string(), new_level.to_string()));
            }
            if old_muted != new_muted {
                fields.push(field("muted", flag(old_muted), flag(new_muted)));
            }
            fields.extend(bus_block_changes(old, new, "effect"));
            fields
        }
        (old, new) => vec![field("settings", whole(old), whole(new))],
    }
}

/// The buses that differ, each with what does.
pub(crate) fn compare_buses(old: &Buses, new: &Buses) -> Vec<BusChange> {
    let changes = MixerBus::ALL.map(|bus| BusChange {
        bus,
        fields: compare_bus(bus, old, new),
    });
    let changed = changes.into_iter().filter(|bus| !bus.fields.is_empty());
    changed.collect()
}

fn compare_master(old: Option<&ChainSetting>, new: Option<&ChainSetting>) -> Vec<BlockChange> {
    let empty = ChainSetting::default();
    let old_chain = old.unwrap_or(&empty);
    let new_chain = new.unwrap_or(&empty);
    let mut changes = compare_chain(old_chain, new_chain);
    if old_chain.output_db != new_chain.output_db {
        changes.push(BlockChange {
            slot: None,
            label: "Output".to_owned(),
            kind: BlockChangeKind::Changed,
            changes: vec![FieldChange {
                what: labels::CHAIN_OUTPUT,
                before: with_unit(old_chain.output_db, Unit::Db),
                after: with_unit(new_chain.output_db, Unit::Db),
            }],
        });
    }
    changes
}

/// Compares the decoded sound blocks of two songs.
pub fn sound_diff(before: &Song, after: &Song, tracks: &[TrackPairing]) -> SoundDiff {
    let before_decoded = decode(before);
    let after_decoded = decode(after);
    let mut diff = SoundDiff::default();
    if !before_decoded.unreadable && !after_decoded.unreadable {
        let empty_buses = Buses::default();
        let old_buses = before_decoded
            .state
            .as_ref()
            .map_or(&empty_buses, |state| &state.buses);
        let new_buses = after_decoded
            .state
            .as_ref()
            .map_or(&empty_buses, |state| &state.buses);
        diff.buses = compare_buses(old_buses, new_buses);
        diff.master = compare_master(old_buses.master.as_ref(), new_buses.master.as_ref());
    }
    for pair in tracks {
        match (pair.old, pair.new) {
            (None, None) => {}
            (None, Some(new)) => {
                let unreadable = after_decoded.unreadable;
                let tone_name = (!unreadable).then(|| {
                    let sound = sound_of(&after_decoded, new);
                    tone_name_of_song(after, new, &sound)
                });
                diff.tracks.push(TrackSoundDiff {
                    old: None,
                    new: Some(new),
                    name: track_name(after, new).unwrap_or_default(),
                    tone_name,
                    added: true,
                    removed: false,
                    unreadable,
                    fields: Vec::new(),
                    blocks: Vec::new(),
                });
            }
            (Some(old), None) => {
                let unreadable = before_decoded.unreadable;
                let tone_name = (!unreadable).then(|| {
                    let sound = sound_of(&before_decoded, old);
                    tone_name_of_song(before, old, &sound)
                });
                diff.tracks.push(TrackSoundDiff {
                    old: Some(old),
                    new: None,
                    name: track_name(before, old).unwrap_or_default(),
                    tone_name,
                    added: false,
                    removed: true,
                    unreadable,
                    fields: Vec::new(),
                    blocks: Vec::new(),
                });
            }
            (Some(old), Some(new)) => {
                let unreadable = before_decoded.unreadable || after_decoded.unreadable;
                let name = track_name(after, new)
                    .or_else(|| track_name(before, old))
                    .unwrap_or_default();
                if unreadable {
                    diff.tracks.push(TrackSoundDiff {
                        old: Some(old),
                        new: Some(new),
                        name,
                        tone_name: None,
                        added: false,
                        removed: false,
                        unreadable: true,
                        fields: Vec::new(),
                        blocks: Vec::new(),
                    });
                    continue;
                }
                let old_sound = sound_of(&before_decoded, old);
                let new_sound = sound_of(&after_decoded, new);
                // A drum kit has no strings: the kind stored with its chain says nothing.
                let kit = is_kit(before, old) && is_kit(after, new);
                let mut fields = if kit {
                    compare_settings(&old_sound, &new_sound)
                } else {
                    compare_track_fields(&old_sound, &new_sound)
                };
                let empty_chain = ChainSetting::default();
                let old_chain = old_sound
                    .tone
                    .as_ref()
                    .map_or(&empty_chain, |tone| &tone.chain);
                let new_chain = new_sound
                    .tone
                    .as_ref()
                    .map_or(&empty_chain, |tone| &tone.chain);
                let blocks = compare_chain(old_chain, new_chain);
                if old_chain.output_db != new_chain.output_db {
                    fields.push(FieldChange {
                        what: labels::CHAIN_OUTPUT,
                        before: with_unit(old_chain.output_db, Unit::Db),
                        after: with_unit(new_chain.output_db, Unit::Db),
                    });
                }
                if fields.is_empty() && blocks.is_empty() {
                    continue;
                }
                diff.tracks.push(TrackSoundDiff {
                    old: Some(old),
                    new: Some(new),
                    name,
                    tone_name: None,
                    added: false,
                    removed: false,
                    unreadable: false,
                    fields,
                    blocks,
                });
            }
        }
    }
    diff
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use std::path::PathBuf;

    use super::*;
    use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting, DelayNoteSetting};
    use crate::settings::{ReverbBus, StringSound, default_string_model};
    use crate::state::{
        SongState, SoundEngine, TrackSound, TrackState, UNREADABLE_MESSAGE, encode, sound_text,
    };
    use gscore_play::{StringKind, TrackEngine};

    #[test]
    fn a_drum_part_lists_only_what_differs_from_how_it_played() {
        let mut kick = drum_part(&[], DrumPart::Kick);
        assert!(drum_part_changes(&[], std::slice::from_ref(&kick)).is_empty());
        kick.room = 34;
        let changes = drum_part_changes(&[], std::slice::from_ref(&kick));
        let texts: Vec<_> = changes
            .iter()
            .map(|change| (change.what, change.before.as_str(), change.after.as_str()))
            .collect();
        assert_eq!(texts, [("kick room", "0", "34")]);
        // The built-in room, stored or not, is the same room.
        let stored = TrackSound {
            drum_room: Some(default_drum_room()),
            ..TrackSound::default()
        };
        assert!(compare_track_fields(&TrackSound::default(), &stored).is_empty());
    }

    fn song_with_sounds(tracks: &[TrackSound]) -> Song {
        let tunings = vec![gscore_model::testing::GUITAR_6; tracks.len()];
        let song = gscore_model::testing::song(&tunings, 1).expect("a song");
        let states: Vec<TrackState> = tracks
            .iter()
            .enumerate()
            .filter(|(_, sound)| !sound.is_default())
            .map(|(index, sound)| TrackState {
                track: index,
                identity: crate::state::TrackIdentity::of(&song, index),
                sound: sound.clone(),
            })
            .collect();
        let Some(state) = SongState::new(states, Buses::default(), Vec::new(), None) else {
            return song;
        };
        song.with_notes(encode(Vec::new(), Some(&state)))
    }

    fn song_with_buses(buses: Buses) -> Song {
        let song =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        let Some(state) = SongState::new(Vec::new(), buses, Vec::new(), None) else {
            return song;
        };
        song.with_notes(encode(Vec::new(), Some(&state)))
    }

    fn pair() -> Vec<TrackPairing> {
        vec![TrackPairing {
            old: Some(0),
            new: Some(0),
        }]
    }

    fn tone_with_chain(chain: ChainSetting) -> PresetTone {
        PresetTone {
            program: 27,
            kind: "steel".to_owned(),
            sound: StringSound::from(default_string_model(StringKind::Steel)),
            chain,
        }
    }

    fn amp_chain(drive: f32) -> ChainSetting {
        let mut chain = ChainSetting::default();
        if let Some(first) = chain.blocks.first_mut() {
            let mut amp = BlockSetting::of(BlockChoice::Amp);
            amp.drive = drive;
            *first = amp;
        }
        chain
    }

    #[test]
    fn one_amp_knob_changed_reports_the_window_label_and_readable_values() {
        let before_sound = TrackSound {
            tone: Some(tone_with_chain(amp_chain(0.4))),
            ..TrackSound::default()
        };
        let after_sound = TrackSound {
            tone: Some(tone_with_chain(amp_chain(0.6))),
            ..TrackSound::default()
        };
        let diff = sound_diff(
            &song_with_sounds(&[before_sound]),
            &song_with_sounds(&[after_sound]),
            &pair(),
        );
        assert_eq!(diff.tracks.len(), 1);
        let track = &diff.tracks[0];
        assert_eq!(track.blocks.len(), 1);
        let block = &track.blocks[0];
        assert_eq!(block.slot, Some(1));
        assert_eq!(block.label, "Amp");
        assert_eq!(block.kind, BlockChangeKind::Changed);
        let gain = block
            .changes
            .iter()
            .find(|change| change.what == labels::GAIN)
            .expect("the Gain knob changed");
        assert_eq!(gain.before, "0.4");
        assert_eq!(gain.after, "0.6");
    }

    #[test]
    fn a_string_model_knob_changed_uses_the_strings_tab_label() {
        let mut before_sound = StringSound::from(default_string_model(StringKind::Steel));
        let mut after_sound = before_sound;
        before_sound.sustain = 8.0;
        after_sound.sustain = 10.5;
        let before = TrackSound {
            tone: Some(PresetTone {
                program: 27,
                kind: "steel".to_owned(),
                sound: before_sound,
                chain: ChainSetting::default(),
            }),
            ..TrackSound::default()
        };
        let after = TrackSound {
            tone: Some(PresetTone {
                program: 27,
                kind: "steel".to_owned(),
                sound: after_sound,
                chain: ChainSetting::default(),
            }),
            ..TrackSound::default()
        };
        let diff = sound_diff(
            &song_with_sounds(&[before]),
            &song_with_sounds(&[after]),
            &pair(),
        );
        let change = diff.tracks[0]
            .fields
            .iter()
            .find(|change| change.what == labels::SUSTAIN)
            .expect("the Sustain knob changed");
        assert_eq!(change.before, "8.0 s");
        assert_eq!(change.after, "10.5 s");
    }

    #[test]
    fn blocks_added_removed_and_swapped_by_slot() {
        let empty = TrackSound::default();
        let delay = {
            let mut chain = ChainSetting::default();
            if let Some(slot) = chain.blocks.get_mut(2) {
                let mut block = BlockSetting::of(BlockChoice::Delay);
                block.delay_sync = false;
                block.delay_ms = 380.0;
                block.mix = 0.25;
                *slot = block;
            }
            TrackSound {
                tone: Some(tone_with_chain(chain)),
                ..TrackSound::default()
            }
        };
        let added = sound_diff(
            &song_with_sounds(std::slice::from_ref(&empty)),
            &song_with_sounds(std::slice::from_ref(&delay)),
            &pair(),
        );
        assert_eq!(added.tracks[0].blocks.len(), 1);
        assert_eq!(added.tracks[0].blocks[0].slot, Some(3));
        assert_eq!(added.tracks[0].blocks[0].label, "Delay");
        assert_eq!(added.tracks[0].blocks[0].kind, BlockChangeKind::Added);
        assert!(
            added.tracks[0].blocks[0]
                .changes
                .iter()
                .any(|change| change.what == labels::TIME && change.after == "380 ms"),
            "{:?}",
            added.tracks[0].blocks[0]
        );
        assert!(
            added.tracks[0].blocks[0]
                .changes
                .iter()
                .any(|change| change.what == labels::LEVEL && change.after == "25 %")
        );

        let removed = sound_diff(
            &song_with_sounds(std::slice::from_ref(&delay)),
            &song_with_sounds(std::slice::from_ref(&empty)),
            &pair(),
        );
        assert_eq!(removed.tracks[0].blocks[0].kind, BlockChangeKind::Removed);
        assert_eq!(removed.tracks[0].blocks[0].slot, Some(3));
        assert_eq!(removed.tracks[0].blocks[0].label, "Delay");

        let amp = TrackSound {
            tone: Some(tone_with_chain(amp_chain(0.5))),
            ..TrackSound::default()
        };
        let delay_at_first = {
            let mut chain = ChainSetting::default();
            if let Some(slot) = chain.blocks.first_mut() {
                *slot = BlockSetting::of(BlockChoice::Delay);
            }
            TrackSound {
                tone: Some(tone_with_chain(chain)),
                ..TrackSound::default()
            }
        };
        let swapped = sound_diff(
            &song_with_sounds(&[amp]),
            &song_with_sounds(&[delay_at_first]),
            &pair(),
        );
        assert_eq!(swapped.tracks[0].blocks.len(), 1);
        assert_eq!(swapped.tracks[0].blocks[0].kind, BlockChangeKind::Replaced);
        assert_eq!(swapped.tracks[0].blocks[0].slot, Some(1));
        assert_eq!(swapped.tracks[0].blocks[0].label, "Delay");
        let block = swapped.tracks[0].blocks[0]
            .changes
            .iter()
            .find(|change| change.what == "Block")
            .expect("the replaced block is named");
        assert_eq!(block.before, "Amp");
        assert_eq!(block.after, "Delay");
    }

    #[test]
    fn the_engine_switched_reports_both_engine_names() {
        let before = TrackSound {
            engine: Some(SoundEngine::Nylon),
            ..TrackSound::default()
        };
        let after = TrackSound {
            engine: Some(SoundEngine::Electric),
            ..TrackSound::default()
        };
        let diff = sound_diff(
            &song_with_sounds(&[before]),
            &song_with_sounds(&[after]),
            &pair(),
        );
        assert_eq!(diff.tracks.len(), 1);
        let field = diff.tracks[0]
            .fields
            .iter()
            .find(|change| change.what == "engine")
            .expect("engine changed");
        assert_eq!(field.before, "Nylon");
        assert_eq!(field.after, "Electric");
        assert_eq!(
            SoundEngine::Electric.engine(),
            TrackEngine::Modelled(StringKind::Electric)
        );
    }

    #[test]
    fn a_plugin_settings_change_is_opaque() {
        let plugin = |state: &str| {
            Box::new(PluginBlock {
                library: PathBuf::from("/plugins/Synth.clap"),
                id: "com.example.synth".to_owned(),
                name: "Synth".to_owned(),
                vendor: "Example".to_owned(),
                state: state.to_owned(),
                values: vec![(3, 0.25)],
            })
        };
        let before = TrackSound {
            engine: Some(SoundEngine::Plugin),
            instrument: Some(plugin("AAEC")),
            ..TrackSound::default()
        };
        let mut after = before.clone();
        after.instrument = Some(plugin("AAED"));
        let diff = sound_diff(
            &song_with_sounds(&[before]),
            &song_with_sounds(&[after]),
            &pair(),
        );
        let field = diff.tracks[0]
            .fields
            .iter()
            .find(|change| change.what == "plugin settings")
            .expect("plugin settings changed");
        assert_eq!(field.before, "previous");
        assert_eq!(field.after, "changed");
        assert!(!field.before.contains("AAE"));
        assert!(!field.after.contains("AAE"));
    }

    #[test]
    fn song_buses_and_master_chain_changes_are_reported() {
        let old_reverb = ReverbBus {
            level: 100,
            ..ReverbBus::default()
        };
        let mut new_reverb = old_reverb.clone();
        new_reverb.level = 110;
        let before_buses = Buses {
            reverb: Some(old_reverb),
            ..Buses::default()
        };
        let after_buses = Buses {
            reverb: Some(new_reverb),
            ..Buses::default()
        };
        let diff = sound_diff(
            &song_with_buses(before_buses),
            &song_with_buses(after_buses),
            &pair(),
        );
        assert_eq!(diff.buses.len(), 1);
        assert_eq!(diff.buses[0].bus, MixerBus::Reverb);
        let field = &diff.buses[0].fields[0];
        assert_eq!((field.what, field.before.as_str()), ("level", "100"));
        assert_eq!(field.after, "110");

        let mut master = ChainSetting::default();
        if let Some(first) = master.blocks.first_mut() {
            *first = BlockSetting::of(BlockChoice::Delay);
            first.delay_note = DelayNoteSetting::DottedEighth;
        }
        let before_master = song_with_buses(Buses::default());
        let after_master = song_with_buses(Buses {
            master: Some(master),
            ..Buses::default()
        });
        let diff = sound_diff(&before_master, &after_master, &pair());
        assert_eq!(diff.master.len(), 1);
        assert_eq!(diff.master[0].slot, Some(1));
        assert_eq!(diff.master[0].label, "Delay");
        assert_eq!(diff.master[0].kind, BlockChangeKind::Added);
    }

    #[test]
    fn no_block_on_either_side_is_never_a_change() {
        let before =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        let after =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        assert_eq!(sound_diff(&before, &after, &pair()), SoundDiff::default());
        // Same non-default state on both sides: still no changes.
        let sound = TrackSound {
            comp_send: 40,
            ..TrackSound::default()
        };
        let a = song_with_sounds(std::slice::from_ref(&sound));
        let b = song_with_sounds(std::slice::from_ref(&sound));
        assert_eq!(sound_diff(&a, &b, &pair()), SoundDiff::default());
    }

    #[test]
    fn an_unreadable_block_marks_the_track_unreadable_not_a_diff() {
        let good = song_with_sounds(&[TrackSound {
            comp_send: 64,
            ..TrackSound::default()
        }]);
        let bad = gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1)
            .expect("a song")
            .with_notes(vec!["::GS1:1/1:00000000:AAAA".to_owned()]);
        assert_eq!(sound_text(&bad), vec![UNREADABLE_MESSAGE.to_owned()]);
        let diff = sound_diff(&good, &bad, &pair());
        assert_eq!(diff.tracks.len(), 1);
        assert!(diff.tracks[0].unreadable);
        assert!(diff.tracks[0].fields.is_empty());
        assert!(diff.tracks[0].blocks.is_empty());
        assert!(diff.buses.is_empty());
        assert!(diff.master.is_empty());
    }

    #[test]
    fn an_added_or_removed_track_carries_its_name_and_tone_name() {
        let plain =
            gscore_model::testing::song(&[gscore_model::testing::GUITAR_6], 1).expect("a song");
        let with_tone = song_with_sounds(&[TrackSound {
            tone: Some(tone_with_chain(amp_chain(0.5))),
            ..TrackSound::default()
        }]);
        let added = sound_diff(
            &plain,
            &with_tone,
            &[TrackPairing {
                old: None,
                new: Some(0),
            }],
        );
        assert_eq!(added.tracks.len(), 1);
        assert!(added.tracks[0].added);
        assert!(!added.tracks[0].removed);
        assert_eq!(added.tracks[0].tone_name.as_deref(), Some("Steel guitar"));
        assert!(!added.tracks[0].name.is_empty());

        let removed = sound_diff(
            &with_tone,
            &plain,
            &[TrackPairing {
                old: Some(0),
                new: None,
            }],
        );
        assert_eq!(removed.tracks.len(), 1);
        assert!(removed.tracks[0].removed);
        assert_eq!(removed.tracks[0].tone_name.as_deref(), Some("Steel guitar"));

        // A plain added track still names its General MIDI tone.
        let added_plain = sound_diff(
            &plain,
            &song_with_sounds(&[TrackSound::default()]),
            &[TrackPairing {
                old: None,
                new: Some(0),
            }],
        );
        assert!(added_plain.tracks[0].tone_name.is_some());
    }
}
