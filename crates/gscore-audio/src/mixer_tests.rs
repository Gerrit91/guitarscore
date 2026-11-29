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
    fn slot_of(&self, position: usize) -> Option<usize> {
        (position == 0).then_some(0)
    }

    fn output(&self, _slot: usize) -> &[f32] {
        &self.samples
    }
}

/// A drum channel with nothing in it.
struct Silence;

impl DrumParts for Silence {
    fn part(&self, _channel: usize, _part: usize, _side: usize) -> &[f32] {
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
