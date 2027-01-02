//! The browser's synthesizer against the desktop's engine: the same song, sounds and
//! requests, here as the bytes that reach the worklet, must give the same samples, whether
//! the SoundFont was there first or came late.

#![allow(
    clippy::unwrap_used,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]

use gscore_audio::testing::sine_soundfont;
use gscore_audio::{Bus, ChainKnobs, Clip, decode_sound, encode_sound};
use gscore_guitar::{BlockKind, ChainSpec, GuitarModel};
use gscore_model::testing::{TestNote, song_with_notes_on_tracks};
use gscore_play::{Channel, StringKind, controller, decode_sequence, encode_sequence};

use super::*;

const RATE: u32 = 48_000;
/// One quarter of the test song, in ticks.
const QUARTER: u64 = PPQ as u64;

#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)] // A few dozen of them.
enum Step {
    Load(Arc<Sequence>),
    Replace(Arc<Sequence>),
    Ask(Request),
    Sound(SoundMessage),
    Recording(bool),
    Mix(f32, u64, bool, f32),
}

/// The page's synthesizer, given each step as it crosses to the worklet.
fn page(engine: &mut LateEngine, step: &Step) {
    let sent = |sequence| Arc::new(decode_sequence(&encode_sequence(sequence)).unwrap());
    match step {
        Step::Load(sequence) => engine.load(sent(sequence)),
        Step::Replace(sequence) => engine.replace(sent(sequence)),
        Step::Ask(Request::Midi(event)) => {
            let mut bytes = event.bytes();
            bytes.resize(3, 0);
            let event = MidiEvent::from_bytes(bytes.try_into().unwrap()).unwrap();
            engine.ask(Request::Midi(event));
        }
        Step::Ask(request) => engine.ask(*request),
        Step::Sound(message) => engine.sound(decode_sound(&encode_sound(message)).unwrap()),
        Step::Recording(on) => engine.set_recording(on.then(clip)),
        Step::Mix(gain, lead, silent, pitch) => {
            engine.set_recording_mix(*gain, *lead, *silent, *pitch);
        }
    }
}

/// The desktop's engine, given each step in memory.
fn desktop(engine: &mut SynthEngine, step: &Step) {
    match step {
        Step::Load(sequence) => drop(engine.load(Arc::clone(sequence))),
        Step::Replace(sequence) => engine.replace(Arc::clone(sequence)),
        Step::Ask(request) => carry_out(engine, *request),
        Step::Sound(message) => engine.apply_sound(message.clone()),
        Step::Recording(on) => drop(engine.set_recording(on.then(|| Arc::new(clip())))),
        Step::Mix(gain, lead, silent, pitch) => {
            engine.set_recording_pitch(*pitch);
            engine.set_recording_gain(*gain);
            engine.set_recording_lead(*lead);
            engine.set_tracks_silent(*silent);
        }
    }
}

/// Two seconds of a slow triangle.
fn clip() -> Clip {
    let samples: Vec<i16> = (0..96_000_i32)
        .map(|at| i16::try_from((at % 200 - 100).abs() * 80).unwrap())
        .collect();
    Clip::new(RATE, 1, samples.into()).unwrap()
}

/// Four quarters on `tracks` guitars.
fn song(tracks: usize, modelled: bool) -> Arc<Sequence> {
    let (low, high) = (TestNote::new(6, 3), TestNote::new(2, 5));
    let beats: [(u16, &[TestNote<'_>]); 4] =
        [(4, &[low, high]), (4, &[high]), (4, &[low]), (4, &[high])];
    let song = song_with_notes_on_tracks(tracks, &beats).unwrap();
    let sequence = Sequence::new(&song, None).unwrap();
    Arc::new(if modelled {
        sequence.with_modelled_guitars()
    } else {
        sequence
    })
}

fn chain(kind: BlockKind, output_db: f32) -> (ChainSpec, ChainKnobs) {
    let mut spec = ChainSpec::default();
    spec.blocks[0] = Some(kind);
    let knobs = ChainKnobs {
        output_db,
        ..ChainKnobs::default()
    };
    (spec, knobs)
}

/// The numbers of a session (Knuth's constants).
struct Rng(u64);

impl Rng {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % end
    }

    fn step(&mut self) -> Step {
        let ticks = |rng: &mut Rng| u64::try_from(rng.below(9)).unwrap() * QUARTER / 2;
        let track = self.below(2);
        let decibels = -[0.0, 3.0, 9.0, 20.0][self.below(4)];
        let value = [0, 30, 64, 127][self.below(4)];
        let (drive, knobs) = chain(BlockKind::Drive, decibels);
        let channel = Channel::new(u8::try_from(track).unwrap()).unwrap();
        match self.below(24) {
            0 => Step::Load(song(1 + track, self.below(2) == 0)),
            1 | 2 => Step::Replace(song(1 + track, self.below(2) == 0)),
            3..=5 => Step::Ask(Request::Play),
            6 => Step::Ask(Request::Pause),
            7 => Step::Ask(Request::Stop),
            8 => Step::Ask(Request::Seek(ticks(self))),
            9 => Step::Ask(Request::TempoScale([0.5, 0.8, 1.0, 1.5][self.below(4)])),
            10 => {
                let (start, end) = (ticks(self), ticks(self));
                Step::Ask(Request::Loop((start < end).then_some((start, end))))
            }
            11 => Step::Ask(Request::Midi(MidiEvent::Control {
                channel,
                controller: [controller::VOLUME, controller::PAN][self.below(2)],
                value,
            })),
            12 => Step::Sound(SoundMessage::StringModel(
                StringKind::Steel,
                [GuitarModel::Electric, GuitarModel::Nylon][self.below(2)].strings(),
            )),
            13 => Step::Sound(SoundMessage::TrackModel(
                track,
                (value > 30).then(|| GuitarModel::Nylon.strings()),
            )),
            14 => Step::Sound(SoundMessage::Chain(track, drive, knobs)),
            15 => Step::Sound(SoundMessage::ChainSettings(track, knobs)),
            16 => Step::Sound(SoundMessage::MasterChain(drive, knobs)),
            17 => Step::Sound(SoundMessage::MasterChainSettings(knobs)),
            18 => {
                let (delay, knobs) = chain(BlockKind::Delay, decibels);
                let muted = self.below(4) == 0;
                Step::Sound(SoundMessage::Bus(Bus::Chorus, delay, knobs, value, muted))
            }
            19 => Step::Sound(SoundMessage::Trim(track, decibels)),
            20 => Step::Recording(self.below(3) > 0),
            21 => Step::Sound(SoundMessage::RecordingChain(drive, knobs)),
            22 => Step::Sound(SoundMessage::RecordingChainSettings(knobs)),
            _ => {
                let gain = f32::from(value) / 127.0;
                let pitch = match self.below(4) {
                    0 => -1.0,
                    1 => 2.5,
                    _ => 0.0,
                };
                Step::Mix(gain, ticks(self) * 100, self.below(3) == 0, pitch)
            }
        }
    }
}

fn font() -> Vec<u8> {
    sine_soundfont("Sine")
}

/// The first of `frames` rendered frames at which the two differ.
fn differs(
    frames: usize,
    mut one: impl FnMut(&mut [f32], &mut [f32]),
    mut other: impl FnMut(&mut [f32], &mut [f32]),
) -> Option<String> {
    let mut sides = [[0.0_f32; 128]; 4];
    for block in 0..frames.div_ceil(128) {
        let [left, right, other_left, other_right] = &mut sides;
        one(left, right);
        other(other_left, other_right);
        let pairs = (left.iter().zip(other_left)).chain(right.iter().zip(other_right));
        for (at, (a, b)) in pairs.enumerate() {
            if (*a - *b).abs() > 1e-6 {
                return Some(format!("block {block}, sample {at}: {a} and {b}"));
            }
        }
    }
    None
}

/// What the page plays after `steps`, the SoundFont having come before the one at `late`,
/// against the desktop. From there on some sound passes between the steps.
fn wrong(steps: &[Step], late: usize) -> Option<String> {
    let bank = SoundBank::from_bytes(&font()).unwrap();
    let mut there = SynthEngine::new(&bank, RATE).unwrap();
    let mut here = LateEngine::new(48_000.0);
    for (at, step) in steps.iter().enumerate() {
        if at == late {
            here.load_soundfont(&font(), |_, _| {}).unwrap();
        }
        page(&mut here, step);
        desktop(&mut there, step);
        if at >= late
            && let Some(found) = differs(3_000, |l, r| here.render(l, r), |l, r| there.render(l, r))
        {
            return Some(format!("after step {at} {step:?}: {found}"));
        }
        if at >= late && (here.position(), here.state()) != (there.position(), there.state()) {
            return Some(format!("after step {at} {step:?}: it is elsewhere"));
        }
    }
    None
}

#[test]
fn the_page_plays_what_the_desktop_plays_however_late_its_sounds_come() {
    // Unoptimized, an engine is copied over the stack a few times while it is made.
    let sessions = std::thread::Builder::new().stack_size(16 << 20);
    sessions.spawn(sessions_agree).unwrap().join().unwrap();
}

fn sessions_agree() {
    let seeds = std::env::var("SEEDS").map_or(12, |seeds| seeds.parse().unwrap());
    for seed in 0..seeds {
        let mut rng = Rng(seed);
        let mut steps = vec![Step::Load(song(2, seed % 2 == 0))];
        steps.extend((0..24).map(|_| rng.step()));
        let late = rng.below(16);
        if let Some(found) = wrong(&steps, late) {
            // Without the steps it does not need.
            let (mut fewer, mut late) = (steps, late);
            let mut at = 0;
            while at < fewer.len() {
                let mut without = fewer.clone();
                let _ = without.remove(at);
                let earlier = late - usize::from(at < late);
                if wrong(&without, earlier).is_some() {
                    (fewer, late) = (without, earlier);
                } else {
                    at += 1;
                }
            }
            let kinds: Vec<String> = (fewer.iter())
                .map(|step| format!("{step:?}").chars().take(90).collect())
                .collect();
            let now = wrong(&fewer, late);
            panic!("seed {seed}, late {late}: {found}\nshort: {now:?}\n{kinds:#?}");
        }
    }
}

#[test]
fn a_speed_and_a_loop_set_before_the_sounds_came_outlast_a_stop() {
    let mut engine = LateEngine::new(48_000.0);
    engine.load(song(1, false));
    engine.ask(Request::TempoScale(0.5));
    engine.ask(Request::Loop(Some((0, QUARTER))));
    engine.ask(Request::Play);
    engine.ask(Request::Stop);
    engine.load_soundfont(&font(), |_, _| {}).unwrap();
    assert_eq!(engine.state(), PlayState::Stopped);
    engine.ask(Request::Play);
    assert!((engine.rate() - 960.0).abs() < 0.01, "{}", engine.rate());
    let (mut left, mut right) = (vec![0.0; 60_000], vec![0.0; 60_000]);
    engine.render(&mut left, &mut right);
    assert_eq!(engine.loop_passes(), 1);
}

/// The sounds kept for a later engine: one entry per thing, however long a knob is turned.
#[test]
fn turning_a_knob_keeps_one_message_and_a_new_chain_voids_it() {
    let mut engine = LateEngine::new(48_000.0);
    let (spec, _) = chain(BlockKind::Drive, 0.0);
    for turn in 0..50_u8 {
        let (_, knobs) = chain(BlockKind::Drive, -f32::from(turn));
        engine.sound(SoundMessage::ChainSettings(0, knobs));
        engine.sound(SoundMessage::ChainSettings(1, knobs));
    }
    assert_eq!(engine.sounds.len(), 2);
    engine.sound(SoundMessage::Chain(0, spec, ChainKnobs::default()));
    let kept: Vec<_> = engine.sounds.iter().collect();
    assert!(
        matches!(
            kept[..],
            [
                SoundMessage::ChainSettings(1, _),
                SoundMessage::Chain(0, ..)
            ]
        ),
        "{kept:?}"
    );
}

#[test]
fn a_broken_soundfont_and_a_senseless_rate_leave_it_silent_not_broken() {
    let mut engine = LateEngine::new(f32::NAN);
    assert_eq!(engine.sample_rate, 44_100);
    engine.load(song(1, false));
    engine.ask(Request::Play);
    let font = font();
    assert!(engine.load_soundfont(&font[..40], |_, _| {}).is_err());
    let (mut left, mut right) = ([1.0; 128], [1.0; 128]);
    engine.render(&mut left, &mut right);
    assert!(left.iter().chain(&right).all(|sample| *sample == 0.0));
    // What was asked still waits for a good one.
    engine.load_soundfont(&font, |_, _| {}).unwrap();
    assert_eq!(engine.state(), PlayState::Playing);
}

#[test]
fn preparing_reports_from_nothing_to_done_and_never_back() {
    let mut told = Vec::new();
    let mut engine = LateEngine::new(48_000.0);
    engine
        .load_soundfont(&font(), |fraction, _| told.push(fraction))
        .unwrap();
    assert!(told.windows(2).all(|pair| pair[0] <= pair[1]), "{told:?}");
    assert!(told.iter().all(|fraction| (0.0..=1.0).contains(fraction)));
}
