//! Drum presets: a kit and its whole mix under a name - every part's chain, level, pan and
//! room, the chain of the kit itself and the room behind it. The built-in ones of the
//! recorded kits live in `data/drum_presets.json`; the user's own in the settings. Choosing
//! one writes its mix into the track ([`TrackSound::play_drum_preset`]), so a song sounds
//! the same where the preset is unknown.

use std::sync::LazyLock;

use gscore_play::RecordedKit;
use serde::{Deserialize, Serialize};

use crate::chain_settings::{
    BlockSetting, ChainSetting, DrumPart, default_drum_bus_chain, default_drum_part_chain,
    default_drum_room,
};
use crate::playback::TrackDrumPart;
use crate::settings::PresetTone;
use crate::state::{DrumPartSound, SOUNDFONT_KIT, TrackSound};

/// The kind of a saved drum preset, where a saved tone has its kind of string.
pub const DRUMS_KIND: &str = "drums";

/// A kit and its mix under a name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DrumPreset {
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// What is struck: a recorded kit's id, or `soundfont`.
    pub kit: String,
    /// The General MIDI kit, when the SoundFont plays it.
    #[serde(default)]
    pub program: u8,
    /// The parts' mixes (one left out has no effects and is at unity).
    #[serde(default)]
    pub parts: Vec<DrumPartSound>,
    /// The kit's own chain, after the parts.
    #[serde(default)]
    pub bus: ChainSetting,
    /// The room behind the kit, and how much of the whole kit goes into it.
    #[serde(default = "default_drum_room")]
    pub room: BlockSetting,
    #[serde(default)]
    pub room_send: u8,
}

/// The built-in presets, each kit's default first.
static BUILT_IN: LazyLock<Vec<DrumPreset>> = LazyLock::new(|| {
    let mut presets: Vec<DrumPreset> =
        serde_json::from_str(include_str!("../data/drum_presets.json")).unwrap_or_default();
    for preset in &mut presets {
        preset.sanitize();
    }
    presets
});

impl DrumPreset {
    /// Every built-in preset.
    pub fn built_in() -> &'static [DrumPreset] {
        &BUILT_IN
    }

    /// The preset a track played by `kit` starts on.
    pub fn default_of(kit: RecordedKit) -> Option<&'static DrumPreset> {
        BUILT_IN
            .iter()
            .find(|preset| preset.recorded() == Some(kit))
    }

    /// The recorded kit it is for; `None`: the SoundFont's.
    pub fn recorded(&self) -> Option<RecordedKit> {
        RecordedKit::from_id(&self.kit)
    }

    /// Whether the kit is one this version plays: a recorded kit or the SoundFont's.
    pub fn kit_known(&self) -> bool {
        self.recorded().is_some() || self.kit == SOUNDFONT_KIT
    }

    /// The kit's id when this version does not know it, else `None`.
    pub fn unknown_kit(&self) -> Option<&str> {
        (!self.kit_known()).then_some(self.kit.as_str())
    }

    /// Its mix of `part`.
    pub fn part(&self, part: DrumPart) -> TrackDrumPart {
        self.parts
            .iter()
            .find(|own| own.part() == Some(part))
            .and_then(DrumPartSound::track_part)
            .unwrap_or_else(|| plain_part(part, default_drum_part_chain(part)))
    }

    /// Whether `other` plays the same kit with the same mix, whatever it is called. A
    /// part's mute and solo are the song's, no part of a preset.
    pub fn same_mix(&self, other: &DrumPreset) -> bool {
        self.kit == other.kit
            && (self.recorded().is_some() || self.program == other.program)
            && self.bus == other.bus
            && self.room == other.room
            && self.room_send == other.room_send
            && DrumPart::ALL
                .into_iter()
                .all(|part| self.part(part) == other.part(part))
    }

    /// Brings what a hand-edited file may hold into range.
    pub fn sanitize(&mut self) {
        self.bus.sanitize();
        self.room_send = self.room_send.min(127);
        self.parts.retain(|part| part.part().is_some());
        for part in &mut self.parts {
            part.chain.sanitize();
            part.level = part.level.min(127);
            part.pan = part.pan.min(127);
            part.room = part.room.min(127);
            part.muted = false;
            part.soloed = false;
        }
    }
}

/// `part` with `chain`, at unity in the middle and dry.
pub fn plain_part(part: DrumPart, chain: ChainSetting) -> TrackDrumPart {
    TrackDrumPart {
        part,
        chain,
        level: 127,
        pan: 64,
        muted: false,
        soloed: false,
        room: 0,
    }
}

impl TrackSound {
    /// The mix a drum track with this sound plays, `kit` being what
    /// [`TrackSound::recorded_kit`] says: its own, and what it does not set from the kit's
    /// default preset or, on the SoundFont, from `machine` (this machine's tone of a part).
    pub fn drum_mix(
        &self,
        kit: Option<RecordedKit>,
        program: u8,
        machine: impl Fn(DrumPart) -> ChainSetting,
    ) -> DrumPreset {
        let start = kit.and_then(DrumPreset::default_of);
        let parts = DrumPart::ALL.into_iter().map(|part| {
            let own = self.drum_parts.iter().find(|own| own.part() == Some(part));
            let mixed =
                own.and_then(DrumPartSound::track_part)
                    .unwrap_or_else(|| match (start, kit) {
                        (Some(start), _) => start.part(part),
                        (None, Some(_)) => plain_part(part, default_drum_part_chain(part)),
                        (None, None) => plain_part(part, machine(part)),
                    });
            DrumPartSound::of(&TrackDrumPart {
                muted: false,
                soloed: false,
                ..mixed
            })
        });
        DrumPreset {
            name: String::new(),
            description: String::new(),
            kit: kit.map_or(SOUNDFONT_KIT, RecordedKit::id).to_owned(),
            program,
            parts: parts.collect(),
            bus: self.tone.as_ref().map_or_else(
                || start.map_or_else(default_drum_bus_chain, |start| start.bus.clone()),
                |tone| tone.chain.clone(),
            ),
            room: self
                .drum_room
                .clone()
                .or_else(|| start.map(|start| start.room.clone()))
                .unwrap_or_else(default_drum_room),
            room_send: match (self.drum_room_send, start) {
                (0, Some(start)) if !self.has_drum_mix() => start.room_send,
                (own, _) => own,
            },
        }
    }

    /// Whether the song gives this drum track anything of a mix.
    pub fn has_drum_mix(&self) -> bool {
        !self.drum_parts.is_empty()
            || self.tone.is_some()
            || self.drum_room.is_some()
            || self.drum_room_send != 0
    }

    /// Plays `preset`: its kit and its whole mix; the parts keep their mute and solo. `tone`
    /// is the track's tone, which carries the kit's own chain.
    pub fn play_drum_preset(&mut self, preset: &DrumPreset, mut tone: PresetTone) {
        let states: Vec<(DrumPart, bool, bool)> = self
            .drum_parts
            .iter()
            .filter_map(|own| Some((own.part()?, own.muted, own.soloed)))
            .collect();
        let of = |part| {
            states
                .iter()
                .find(|(own, ..)| *own == part)
                .map_or((false, false), |&(_, muted, soloed)| (muted, soloed))
        };
        self.drum_kit = Some(preset.kit.clone());
        self.drum_parts = DrumPart::ALL
            .into_iter()
            .map(|part| {
                let (muted, soloed) = of(part);
                DrumPartSound::of(&TrackDrumPart {
                    muted,
                    soloed,
                    ..preset.part(part)
                })
            })
            .collect();
        tone.chain = preset.bus.clone();
        self.tone = Some(tone);
        self.drum_room = Some(preset.room.clone());
        self.drum_room_send = preset.room_send;
    }

    /// Lets the SoundFont play the drums as this machine mixes them, without a mix of the
    /// song's own.
    pub fn play_soundfont_drums(&mut self) {
        self.drum_kit = Some(SOUNDFONT_KIT.to_owned());
        self.drum_parts.clear();
        self.tone = None;
        self.drum_room = None;
        self.drum_room_send = 0;
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use crate::chain_settings::{BlockChoice, BlockSetting};
    use crate::settings::StringSound;

    fn tone() -> PresetTone {
        PresetTone {
            program: 0,
            kind: "steel".to_owned(),
            sound: StringSound::default(),
            chain: ChainSetting::default(),
        }
    }

    fn loud() -> ChainSetting {
        ChainSetting {
            output_db: 9.0,
            ..ChainSetting::default()
        }
    }

    fn no_machine_tones(_: DrumPart) -> ChainSetting {
        ChainSetting::default()
    }

    #[test]
    fn every_kit_has_presets_under_names_of_their_own() {
        // The file is read leniently at run time: a mistake in it must fail here.
        let read: Vec<DrumPreset> =
            serde_json::from_str(include_str!("../data/drum_presets.json")).unwrap();
        assert_eq!(read.len(), DrumPreset::built_in().len());
        for kit in RecordedKit::ALL {
            let start = DrumPreset::default_of(kit).unwrap();
            assert_eq!(start.recorded(), Some(kit));
        }
        for (index, preset) in read.iter().enumerate() {
            assert!(preset.recorded().is_some(), "{}", preset.name);
            assert!(!preset.description.is_empty(), "{}", preset.name);
            for other in read.iter().skip(index + 1) {
                assert_ne!(preset.name, other.name);
                assert!(!preset.same_mix(other), "{} is {}", preset.name, other.name);
            }
        }
    }

    #[test]
    fn a_new_drum_track_plays_its_kits_default_and_not_this_machines_soundfont_tones() {
        let sound = TrackSound::default();
        let kit = sound.recorded_kit(0);
        assert_eq!(kit, Some(RecordedKit::Muldjord));
        let mix = sound.drum_mix(kit, 0, |_| loud());
        assert!(mix.same_mix(DrumPreset::default_of(RecordedKit::Muldjord).unwrap()));
        // The SoundFont's kit does play them.
        let mix = sound.drum_mix(None, 25, |_| loud());
        assert_eq!(mix.part(DrumPart::Kick).chain.output_db, 9.0);
    }

    #[test]
    fn a_song_mixed_before_the_recorded_kits_stays_on_the_soundfont() {
        let mut sound = TrackSound::default();
        sound.drum_parts.push(DrumPartSound::of(&plain_part(
            DrumPart::Kick,
            ChainSetting::default(),
        )));
        assert_eq!(sound.recorded_kit(0), None);
        let room = TrackSound {
            drum_room_send: 20,
            ..TrackSound::default()
        };
        assert_eq!(room.recorded_kit(0), None);
    }

    #[test]
    fn choosing_a_preset_writes_its_mix_and_keeps_the_mutes() {
        let mut sound = TrackSound::default();
        sound.drum_parts.push(DrumPartSound::of(&TrackDrumPart {
            muted: true,
            ..plain_part(DrumPart::Snare, ChainSetting::default())
        }));
        for preset in DrumPreset::built_in() {
            sound.play_drum_preset(preset, tone());
            let kit = sound.recorded_kit(25);
            assert_eq!(kit, preset.recorded(), "whatever the program is");
            assert!(sound.drum_mix(kit, 25, no_machine_tones).same_mix(preset));
            let muted = sound.drum_parts.iter().filter(|part| part.muted);
            assert_eq!(muted.count(), 1, "{}", preset.name);
            // It survives the song's file.
            let read: TrackSound = serde_json::from_str(&sound.json().unwrap()).unwrap();
            assert!(read.drum_mix(kit, 25, no_machine_tones).same_mix(preset));
        }
        sound.play_soundfont_drums();
        assert_eq!(sound.recorded_kit(0), None);
        assert!(!sound.has_drum_mix());
    }

    #[test]
    fn a_changed_mix_is_no_longer_the_preset() {
        let preset = DrumPreset::default_of(RecordedKit::Virtuosity).unwrap();
        let mut changed = preset.clone();
        changed.room_send = changed.room_send.saturating_add(1);
        assert!(!changed.same_mix(preset));
        let mut changed = preset.clone();
        changed
            .parts
            .retain(|part| part.part() != Some(DrumPart::Toms));
        assert!(!changed.same_mix(preset));
        let mut changed = preset.clone();
        if let Some(slot) = changed.bus.blocks.last_mut() {
            *slot = BlockSetting::of(BlockChoice::Eq);
        }
        assert!(!changed.same_mix(preset));
    }
}
