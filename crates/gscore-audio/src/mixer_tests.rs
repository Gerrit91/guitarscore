//! The mixer's own bookkeeping: which strip a channel's controllers reach.

#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use std::sync::Arc;

use gscore_model::testing;
use gscore_play::{Channel, MidiEvent, Sequence, controller};

use super::{Bus, Mixer};
use crate::mixer::{DrumParts, Strings};
use crate::spectrum::{SPECTRUM_BANDS, SPECTRUM_FLOOR_DB};
use crate::synth::BLOCK;
use crate::transport::{Command, Sink, Transport};

/// Solo keeps the buses: the soloed track is the only one in the sequence, and its strip
/// still carries its reverb and compressor sends, which the mixer takes after every strip
/// (the buses themselves know nothing of solo), so they keep playing its sends.
#[test]
fn a_soloed_track_keeps_its_sends_in_the_buses() {
    use gscore_model::TrackIndex;

    let mut song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 1).unwrap();
    let soloed = TrackIndex::new(0);
    let _ = song.set_track_reverb(soloed, 100).unwrap();
    let _ = song.set_track_solo(soloed, true).unwrap();
    // The sound the mixer takes the sends from, as the engine is given it.
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    assert_eq!(sequence.tracks.len(), 1, "only the soloed track plays");
    assert_eq!(sequence.tracks[0].sound.reverb, 100);

    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);
    mixer.set_comp_send(0, 100);
    // The strip the engine plays the soloed track's channel on still has its reverb send
    // (the compressor send is the mixer's own, above), and the buses are separate strips
    // of their own:
    assert_eq!(mixer.strips[0].song_track, 0);
    assert_eq!(mixer.strips[0].reverb, 100);
    assert_eq!(mixer.comp_sends[0], 100);
    // A busy board is no reason to silence a bus: none of the three is muted by solo.
    assert!(Bus::ALL.iter().all(|bus| !mixer.buses[bus.index()].mix.1));
}

/// Review A-2: muting a track rebuilds the sequence without it, and with more tracks than
/// channels the later ones get other channels; a kept strip went on looking for its old one (a drum kit then fell
/// silent, or played through another track's strip).
#[test]
fn a_kept_strip_follows_its_track_to_a_new_channel() {
    use gscore_model::TrackIndex;

    let mut song = testing::song(&[testing::GUITAR_6; 17], 1).unwrap();
    let all = Arc::new(Sequence::new(&song, None).unwrap());
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&all);
    let _ = song.set_track_mute(TrackIndex::new(0), true).unwrap();
    let muted = Arc::new(Sequence::new(&song, None).unwrap());
    assert_eq!(muted.tracks.len(), 16);
    let moved = muted
        .tracks
        .iter()
        .zip(all.tracks.iter().skip(1))
        .any(|(now, before)| now.channel != before.channel);
    assert!(
        moved,
        "muting the first track renumbers the others' channels"
    );
    mixer.follow(&muted);
    for (position, track) in muted.tracks.iter().enumerate() {
        let strip = &mixer.strips[position];
        assert_eq!(strip.song_track, track.track.get());
        assert_eq!(
            strip.channel,
            usize::from(track.channel.get()),
            "{position}"
        );
        assert_eq!(strip.drums, track.sound.percussion);
    }
}

#[test]
fn a_borrowed_channels_setup_never_moves_another_strip() {
    // Two tracks; a bent note of the first borrows channel 6, and the second's next bend
    // gets the same channel. That borrower's setup (its pan) comes before its note: it
    // used to land on the first track's strip, which then sat hard on the other side.
    let song = testing::song_with_notes_on_tracks(2, &[(1, &[])]).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);
    let borrowed = Channel::new(6).unwrap();
    let before = (mixer.strips[0].pan, mixer.strips[1].pan);
    assert!(mixer.take(
        &MidiEvent::NoteOn {
            channel: borrowed,
            key: 60,
            velocity: 100
        },
        Some(0)
    ));
    let pan = |value| MidiEvent::Control {
        channel: borrowed,
        controller: controller::PAN,
        value,
    };
    assert!(
        !mixer.take(&pan(0), Some(1)),
        "a strip's controller, not the synth's"
    );
    assert_eq!((mixer.strips[0].pan, mixer.strips[1].pan), before);
    // A track's own channel still sets its strip.
    let home = sequence.tracks[1].channel;
    let _ = mixer.take(
        &MidiEvent::Control {
            channel: home,
            controller: controller::PAN,
            value: 10,
        },
        Some(1),
    );
    assert_eq!(mixer.strips[1].pan, 10);
}

/// A sink that only feeds the mixer: what the synth's sink does for the tracks' own
/// controllers (volume and pan), as the transport handles a load and a seek.
struct MixerSink<'a> {
    mixer: &'a mut Mixer,
}

impl Sink for MixerSink<'_> {
    fn send(&mut self, event: MidiEvent) {
        let _ = self.mixer.take(&event, None);
    }

    fn silence(&mut self, _: &Sequence) {}

    fn follow(&mut self, sequence: &Arc<Sequence>) {
        self.mixer.follow(sequence);
    }
}

/// Loads `sequence` at `position` as the engine does: `Load`, `seek`, and the follow of
/// the next render block.
fn load_at(transport: &mut Transport, mixer: &mut Mixer, sequence: &Arc<Sequence>, position: u64) {
    let _ = transport.handle(
        Command::Load(Arc::clone(sequence)),
        0,
        &mut MixerSink { mixer },
    );
    let _ = transport.handle(Command::Seek(position), 0, &mut MixerSink { mixer });
    mixer.follow(sequence);
}

#[test]
fn a_rebuilt_sequence_puts_its_setup_on_its_own_tracks() {
    // The bug: a track panned right kept the pan of another track (the first one, panned
    // left) after it was soloed and unsoloed. The rebuilt sequence's setup (its pans)
    // reached the mixer before the mixer had re-keyed its channels to that sequence, and
    // the strip that then followed the track kept the wrong pan.
    use gscore_model::TrackIndex;

    let mut song = testing::song(
        &[testing::GUITAR_6, testing::GUITAR_6, testing::GUITAR_6],
        1,
    )
    .unwrap();
    let left = TrackIndex::new(0);
    let guitar = TrackIndex::new(2);
    let _ = song.set_track_pan(left, 0).unwrap();
    let _ = song.set_track_pan(guitar, 127).unwrap();
    let pan = |mixer: &Mixer, track: usize| {
        mixer
            .strips
            .iter()
            .find(|strip| strip.song_track == track)
            .map(|strip| strip.pan)
    };

    let mut transport = Transport::default();
    let mut mixer = Mixer::new(48_000);
    let first = Arc::new(Sequence::new(&song, None).unwrap());
    load_at(&mut transport, &mut mixer, &first, 480);
    assert_eq!(pan(&mixer, 0), Some(0));
    assert_eq!(pan(&mixer, 2), Some(127));

    let _ = song.set_track_solo(guitar, true).unwrap();
    let soloed = Arc::new(Sequence::new(&song, None).unwrap());
    load_at(&mut transport, &mut mixer, &soloed, 480);
    assert_eq!(pan(&mixer, 2), Some(127), "the soloed guitar stays right");

    let _ = song.set_track_solo(guitar, false).unwrap();
    let all = Arc::new(Sequence::new(&song, None).unwrap());
    load_at(&mut transport, &mut mixer, &all, 480);
    assert_eq!(pan(&mixer, 0), Some(0), "the left track stays left");
    assert_eq!(
        pan(&mixer, 2),
        Some(127),
        "the unsoloed guitar is still panned right"
    );
}

/// A modelled track's strings for the mixer: one block of sound.
struct Tone {
    samples: [f32; BLOCK],
}

impl Tone {
    fn new() -> Self {
        Tone {
            samples: [0.0; BLOCK],
        }
    }
}

impl Strings for Tone {
    fn slots_of(&self, position: usize) -> &[(usize, usize)] {
        if position == 0 { &[(0, 0)] } else { &[] }
    }

    fn output(&self, _slot: usize) -> &[f32] {
        &self.samples
    }
}

/// A drum channel with nothing in it.
struct Silence;

#[test]
fn overlapping_sounds_choose_their_own_buses_without_changing_the_dry_mix() {
    use gscore_guitar::{BlockKind, ChainKnobs, ChainSpec};
    struct Pair;
    impl Strings for Pair {
        fn separate_lanes(&self, _: usize) -> bool {
            true
        }
        fn slots_of(&self, _: usize) -> &[(usize, usize)] {
            &[(0, 0), (1, 1)]
        }
        fn output(&self, slot: usize) -> &[f32] {
            if slot == 0 {
                &[0.25; BLOCK]
            } else {
                &[0.125; BLOCK]
            }
        }
    }
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&Arc::new(Sequence::new(&song, None).unwrap()));
    mixer.strips[0].volume = 127;
    mixer.strips[0].pan = 0;
    mixer.strips[0].reverb = 0;
    mixer.strips[0].chorus = 127;
    mixer.set_comp_send(0, 127);
    for bus in &mut mixer.buses {
        bus.chain = Some(Box::new(
            ChainSpec::default()
                .prepare(48_000)
                .instance(&ChainKnobs::default().settings, 0.0),
        ));
        bus.mix.1 = true; // inspect bus inputs without returning their audio
    }
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(BlockKind::Sends);
    let mut knobs = ChainKnobs::default();
    knobs.settings[0].sends = [Some(127), None, Some(0)];
    let _ = mixer.set_chain(
        1,
        crate::chains::prepare_chain(&spec, &knobs, 48_000),
        knobs,
    );
    let mut left = [0.0; BLOCK];
    let mut right = [0.0; BLOCK];
    mixer.mix(BLOCK, &Pair, &Silence, &mut left, &mut right);
    let dry = left;
    let unit = std::f32::consts::SQRT_2;
    assert!((dry[0] - 0.375 * unit).abs() < 1e-6);
    assert_eq!(right, [0.0; BLOCK]);
    let [rev, comp, chorus] = &mixer.buses;
    assert!((rev.input[0][0] - 0.125 * unit * 0.5).abs() < 1e-6);
    assert!((chorus.input[0][0] - 0.25 * unit * 0.5).abs() < 1e-6);
    assert_eq!(comp.input[0], dry);
    assert_eq!(comp.input[1], right);
    knobs.settings[0].bypass = true;
    mixer.set_chain_settings(1, knobs);
    mixer.mix(BLOCK, &Pair, &Silence, &mut left, &mut right);
    assert_eq!(dry, left);
    assert_eq!(mixer.buses[0].input[0], [0.0; BLOCK]);
    assert!((mixer.buses[2].input[0][0] - 0.375 * unit * 0.5).abs() < 1e-6);
}

#[test]
fn a_send_before_a_late_effect_keeps_its_timing_but_skips_the_effect() {
    use gscore_guitar::{
        BlockKind, ChainKnobs, ChainSpec, External, ExternalBlock, ExternalSource,
    };
    #[derive(Default)]
    struct Late([f32; 2]);
    impl ExternalBlock for Late {
        fn process(&mut self, left: &mut [f32], right: &mut [f32]) {
            for (l, r) in left.iter_mut().zip(right) {
                let prev = std::mem::replace(&mut self.0, [*l, *r]);
                *l = prev[0] * 0.5;
                *r = prev[1] * 0.5;
            }
        }
        fn reset(&mut self) {
            self.0 = [0.0; 2];
        }
        fn latency(&self) -> u32 {
            1
        }
    }
    impl ExternalSource for Late {
        fn key(&self) -> &str {
            "late"
        }
        fn instance(&self, _: u32) -> Option<Box<dyn ExternalBlock>> {
            Some(Box::<Late>::default())
        }
    }
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    for place in [0, 1] {
        let mut mixer = Mixer::new(48_000);
        mixer.follow(&Arc::new(Sequence::new(&song, None).unwrap()));
        mixer.buses[1].chain = Some(Box::new(
            ChainSpec::default()
                .prepare(48_000)
                .instance(&ChainKnobs::default().settings, 0.0),
        ));
        mixer.buses[1].mix.1 = true;
        let mut spec = ChainSpec::default();
        spec.blocks[place] = Some(BlockKind::Sends);
        spec.blocks[1 - place] = Some(BlockKind::External(External(Arc::new(Late::default()))));
        let mut knobs = ChainKnobs::default();
        knobs.settings[place].sends[1] = Some(127);
        knobs.settings[1 - place].impulse.mix = 1.0;
        let _ = mixer.set_chain(
            0,
            crate::chains::prepare_chain(&spec, &knobs, 48_000),
            knobs,
        );
        let mut tone = Tone::new();
        tone.samples[0] = 0.5;
        let mut left = [0.0; BLOCK];
        mixer.mix(BLOCK, &tone, &Silence, &mut left, &mut [0.0; BLOCK]);
        let sent = &mixer.buses[1].input[0];
        assert_eq!(sent[0], 0.0);
        assert!(left[1] > 0.0);
        let ratio = if place == 0 { 2.0 } else { 1.0 };
        assert!((sent[1] - ratio * left[1]).abs() < 1e-6);
    }
}

impl DrumParts for Silence {
    fn part(&self, _channel: usize, _part: usize, _side: usize) -> &[f32] {
        &[]
    }
}

/// A drum track with two sounds: what is struck goes through the mix in force, and the one
/// before rings out through its own.
#[test]
fn a_drum_track_changes_its_mix_and_the_old_one_rings_out() {
    use gscore_model::{SoundEntry, TrackIndex};
    struct Hit([f32; BLOCK]);
    impl DrumParts for Hit {
        fn part(&self, _channel: usize, part: usize, _side: usize) -> &[f32] {
            if part == 0 { &self.0 } else { &[] }
        }
    }
    let mut song = testing::song(&[testing::GUITAR_6], 2).unwrap();
    let track = TrackIndex::new(0);
    let _ = song.set_track_drums(track, true).unwrap();
    let second = SoundEntry {
        name: "Jazz".to_owned(),
        program: Some(32),
        ..SoundEntry::default()
    };
    let _ = song.add_track_sound(track, second).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    let lane = sequence.performance.tracks[0].lanes[1].id;
    let channel = sequence.tracks[0].channel;
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);
    mixer.set_part_level(lane, 0, 64);
    let room = crate::chains::prepare_drum_room(48_000);
    let _ = mixer.set_track_room(0, room);
    mixer.set_part_room(0, 0, 127);

    // Low enough for the room, which damps the highs.
    let hit = Hit(std::array::from_fn(
        |at| if at % 32 < 16 { 0.5 } else { -0.5 },
    ));
    let rest = Hit([0.0; BLOCK]);
    let peak = |mixer: &mut Mixer, drums: &Hit| {
        let mut left = [0.0; BLOCK];
        mixer.mix(BLOCK, &NoStrings, drums, &mut left, &mut [0.0; BLOCK]);
        crate::meters::peak_of(&left)
    };
    let to = |value: usize| MidiEvent::Control {
        channel,
        controller: controller::DRUM_SOUND,
        value: u8::try_from(value).unwrap(),
    };
    assert_eq!(mixer.kit_mix(channel.get().into()), Some(0));
    let loud = peak(&mut mixer, &hit);
    // As long as a real hit: the room answers after some milliseconds.
    for _ in 0..75 {
        let _ = peak(&mut mixer, &hit);
    }
    assert!(!mixer.take(&to(lane), Some(0)), "not the synthesizer's");
    assert_eq!(mixer.kit_mix(channel.get().into()), Some(lane));
    let rings = (0..200).any(|_| peak(&mut mixer, &rest) > 1e-4);
    assert!(rings, "the first kit's room goes on");
    let mut blocks = 0;
    while peak(&mut mixer, &rest) > 0.0 {
        blocks += 1;
        assert!(blocks < 20_000, "it ends");
    }
    let soft = peak(&mut mixer, &hit);
    assert!((soft / loud - 64.0 / 127.0).abs() < 0.02, "{soft} {loud}");
    // Back, and a key that is no sound of this track is the track's own.
    for value in [0, 40] {
        let _ = mixer.take(&to(value), Some(0));
        assert_eq!(mixer.kit_mix(channel.get().into()), Some(0));
    }
}

/// No modelled strings.
struct NoStrings;

impl Strings for NoStrings {
    fn slots_of(&self, _: usize) -> &[(usize, usize)] {
        &[]
    }

    fn output(&self, _: usize) -> &[f32] {
        &[]
    }
}

/// The live spectrum analyses the one track the interface asked for and leaves the graph
/// dark otherwise; a new target starts from silence.
#[test]
fn the_live_spectrum_follows_the_track_the_interface_asked_for() {
    // `testing` is a dev-dependency and its songs are modelled guitar tracks.
    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);
    let meters = mixer.meters();
    meters.set_spectrum_target(Some(0));

    let mut tone = Tone::new();
    let mut left = [0.0_f32; BLOCK];
    let mut right = [0.0_f32; BLOCK];
    let step = std::f32::consts::TAU * 1_000.0 / 48_000.0;
    let mut phase = 0.0_f32;
    for _ in 0..(48_000 / BLOCK) {
        for sample in &mut tone.samples {
            *sample = 0.5 * phase.sin();
            phase += step;
            if phase > std::f32::consts::TAU {
                phase -= std::f32::consts::TAU;
            }
        }
        mixer.mix(BLOCK, &tone, &Silence, &mut left, &mut right);
    }
    let bands = meters.spectrum();
    assert_eq!(bands.len(), SPECTRUM_BANDS);
    assert!(
        bands.iter().any(|level| *level > -20.0),
        "the spectrum followed the track: {bands:?}"
    );

    // No target: the audio thread stops analysing and the graph goes dark.
    meters.set_spectrum_target(None);
    mixer.mix(BLOCK, &tone, &Silence, &mut left, &mut right);
    assert!(
        meters
            .spectrum()
            .iter()
            .all(|level| *level <= SPECTRUM_FLOOR_DB),
        "{:?}",
        meters.spectrum()
    );
}

/// A Spectrum block's graph is the signal reaching that place, not the chain's output:
/// an EQ after it must not show up in the picture.
#[test]
fn a_spectrum_blocks_place_is_captured_before_the_blocks_after_it() {
    use gscore_guitar::{BLOCKS, BlockKind, BlockSettings, ChainSpec, EqKnobs};

    let song = testing::song(&[testing::GUITAR_6], 1).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);
    // A Spectrum block in the first place, an EQ that removes the high tone after it.
    let spec = ChainSpec {
        blocks: [
            Some(BlockKind::Spectrum),
            Some(BlockKind::Eq),
            None,
            None,
            None,
        ],
    };
    let mut settings = [BlockSettings::default(); BLOCKS];
    settings[1].eq = EqKnobs {
        high_cut: 1_500.0,
        ..EqKnobs::default()
    };
    let knobs = crate::chains::ChainKnobs {
        settings,
        output_db: 0.0,
    };
    let chain = spec.prepare(48_000).instance(&settings, 0.0);
    let _ = mixer.set_chain(0, Some(Box::new(chain)), knobs);

    let meters = mixer.meters();
    meters.set_spectrum_target(Some(0));
    meters.set_spectrum_place(Some(0));
    let mut tone = Tone::new();
    let mut left = [0.0_f32; BLOCK];
    let mut right = [0.0_f32; BLOCK];
    let step = std::f32::consts::TAU * 8_000.0 / 48_000.0;
    let mut phase = 0.0_f32;
    let mut play = |mixer: &mut Mixer, tone: &mut Tone, phase: &mut f32| {
        for _ in 0..(2 * 48_000 / BLOCK) {
            for sample in &mut tone.samples {
                *sample = 0.5 * phase.sin();
                *phase += step;
                if *phase > std::f32::consts::TAU {
                    *phase -= std::f32::consts::TAU;
                }
            }
            mixer.mix(BLOCK, tone, &Silence, &mut left, &mut right);
        }
    };
    play(&mut mixer, &mut tone, &mut phase);
    assert!(
        meters.spectrum().iter().any(|level| *level > -15.0),
        "the probe hears the 8 kHz tone before the EQ: {:?}",
        meters.spectrum()
    );

    // Without a place, the graph is the chain's output: the EQ has taken the tone away.
    meters.set_spectrum_place(None);
    play(&mut mixer, &mut tone, &mut phase);
    assert!(
        meters.spectrum().iter().all(|level| *level < -20.0),
        "after the EQ the same tone is gone: {:?}",
        meters.spectrum()
    );
}

/// A track that leaves the sequence (it is muted, or not soloed) has no strip any more, so
/// nothing can feed its graph. The picture must go dark at once instead of holding the
/// last sound it showed before it was muted.
#[test]
fn a_track_that_leaves_the_sequence_goes_dark_in_the_spectrum() {
    use gscore_model::TrackIndex;

    let song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 1).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    assert_eq!(sequence.tracks.len(), 2, "both tracks play");
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);

    let meters = mixer.meters();
    meters.set_spectrum_target(Some(0));
    let mut tone = Tone::new();
    let mut left = [0.0_f32; BLOCK];
    let mut right = [0.0_f32; BLOCK];
    let step = std::f32::consts::TAU * 1_000.0 / 48_000.0;
    let mut phase = 0.0_f32;
    let mut play = |mixer: &mut Mixer, tone: &mut Tone, phase: &mut f32| {
        for _ in 0..(48_000 / BLOCK) {
            for sample in &mut tone.samples {
                *sample = 0.5 * phase.sin();
                *phase += step;
                if *phase > std::f32::consts::TAU {
                    *phase -= std::f32::consts::TAU;
                }
            }
            mixer.mix(BLOCK, tone, &Silence, &mut left, &mut right);
        }
    };
    play(&mut mixer, &mut tone, &mut phase);
    assert!(
        meters.spectrum().iter().any(|level| *level > -20.0),
        "the track shows its spectrum while it plays: {:?}",
        meters.spectrum()
    );

    // Muting the track rebuilds the sequence without it; the window stays open on it.
    let without = Arc::new(sequence.with_tracks(|track| track != TrackIndex::new(0)));
    mixer.follow(&without);
    mixer.mix(BLOCK, &tone, &Silence, &mut left, &mut right);
    assert!(
        meters
            .spectrum()
            .iter()
            .all(|level| *level <= SPECTRUM_FLOOR_DB),
        "a track that no longer plays shows nothing: {:?}",
        meters.spectrum()
    );
}

/// A silent modelled track must not inherit the right channel another (stereo) strip left
/// in the mixer's shared work buffer. That leak made the spectrum and the input meter of a
/// track with no notes show the previous track's sound.
#[test]
fn a_silent_modelled_track_does_not_show_another_strips_right_channel() {
    /// The modelled strings of the second track only, and silent: the first track plays
    /// through its SoundFont channel.
    struct SilentStrings;

    impl Strings for SilentStrings {
        fn slots_of(&self, position: usize) -> &[(usize, usize)] {
            if position == 1 { &[(0, 0)] } else { &[] }
        }

        fn output(&self, _slot: usize) -> &[f32] {
            &[]
        }
    }

    let song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 1).unwrap();
    let sequence = Arc::new(Sequence::new(&song, None).unwrap());
    assert_eq!(sequence.tracks.len(), 2);
    let channel = usize::from(sequence.tracks[0].channel.get());
    let mut mixer = Mixer::new(48_000);
    mixer.follow(&sequence);
    let meters = mixer.meters();
    meters.set_spectrum_target(Some(1));
    let mut left = [0.0_f32; BLOCK];
    let mut right = [0.0_f32; BLOCK];
    for _ in 0..(48_000 / BLOCK) {
        if let Some(buffer) = mixer.channel_buffers().get_mut(channel) {
            buffer[0].fill(0.5);
            buffer[1].fill(0.5);
        }
        mixer.mix(BLOCK, &SilentStrings, &Silence, &mut left, &mut right);
    }
    assert!(
        meters
            .spectrum()
            .iter()
            .all(|level| *level <= SPECTRUM_FLOOR_DB),
        "the silent track shows no spectrum: {:?}",
        meters.spectrum()
    );
    assert!(
        meters.input(1).mark_left <= 0.0 && meters.input(1).mark_right <= 0.0,
        "nor an input level: {:?}",
        meters.input(1)
    );
}

/// Soloing the second track moves its strip to the first place: the delay line there still
/// holds what the first track played, and must not be handed out as the second's.
#[test]
fn a_strips_delay_line_follows_its_track() {
    use gscore_model::TrackIndex;

    let mut song = testing::song(&[testing::GUITAR_6, testing::GUITAR_6], 1).unwrap();
    let mut mixer = Mixer::new(48_000);
    let both = Arc::new(Sequence::new(&song, None).unwrap());
    mixer.follow(&both);
    for (delay, level) in mixer.compensation.iter_mut().zip([0.25_f32, 0.5]) {
        let (mut left, mut right) = ([level; BLOCK], [level; BLOCK]);
        delay.process(&mut left, &mut right, BLOCK);
    }
    let _ = song.set_track_solo(TrackIndex::new(1), true).unwrap();
    let soloed = Arc::new(Sequence::new(&song, None).unwrap());
    mixer.follow(&soloed);
    assert_eq!(mixer.strips[0].song_track, 1);
    let mut held = |place: usize| {
        let (mut left, mut right) = ([0.0_f32; BLOCK], [0.0_f32; BLOCK]);
        mixer.compensation[place].process(&mut left, &mut right, BLOCK);
        left[0]
    };
    assert_eq!(held(0), 0.5, "the soloed track's own sound");
    assert_eq!(held(1), 0.0, "nothing of the other");
}
