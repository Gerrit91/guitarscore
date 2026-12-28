//! Makes the recorded pluck sets (`*.gspk`) from reference DI recordings, which
//! are not public. The sets are the crate `guitarscore-plucks` in the repository
//! `guitarscore-sounds`:
//!
//! ```text
//! cargo run --release -p gscore-guitar --example plucks -- RECORDINGS OUT [SETS]
//! ```
//!
//! `RECORDINGS` is the folder the manifest's paths start from (a folder of
//! reference recordings); `OUT` is `plucks/data` in a checkout of `guitarscore-sounds`. `SETS`, a
//! comma-separated list of set names (`electric-palm-light,electric-palm-heavy`), writes
//! only those; the others stay as they are. To try new sets here before they are committed
//! there, add to the workspace's `Cargo.toml`:
//!
//! ```toml
//! [patch."https://github.com/Gerrit91/guitarscore-sounds"]
//! guitarscore-plucks = { path = "../guitarscore-sounds/plucks" }
//! ```
//!
//! With `--brightness` first, the acoustic sets in `OUT` are not cut again: each take only gets
//! the brightness its note rang with in the recording
//! ([`PluckEntry::recorded_brightness`]), and its samples stay as they are. It prints each
//! take's brightness as recorded and as played on the string model.
//!
//! With `--played` first, nothing is cut: how each take of the acoustic sets in `OUT` plays
//! at its own note is written to `played.txt` there (cutting an acoustic set writes it
//! too). A test holds playback to it: when the string model changes, the sets are cut
//! again.
//!
//! With `--fidelity` first, nothing is written: each take of the acoustic sets in `OUT` is
//! played at its own note on the string model and its first partials
//! ([`partial_levels`]) are set beside its recording's. A take that
//! strays from its recording is listed; a set cut on an older string model strays most
//! (2026-12-18: the steel's A-string fret-12 takes, cut before five model changes,
//! rang their 7th partial 17 dB above the recording).
//!
//! A palm-mute set ([`PluckSet::palm_weight`]) is cut from a string muted as hard as its
//! takes were and keeps [`PALM_DIRECT_KEEP`] of its real attack: a chug is mostly over
//! by then, so it plays as recorded. It is scaled as its ringing set
//! ([`PluckSet::palm`]), keeping the recording's balance between the two.
//! The notes are listed in `manifest.txt` in `OUT`.
//!
//! For each note: its onset (the first sample above 5 % of its peak and above the noise
//! before it) and its pitch are
//! found; the string model the note is played on (the instrument's preset, with the
//! neutral output filters a recorded pluck plays through) is measured with a strong click
//! (a lone weak one would make the voice switch itself off as silent before the wave
//! comes round); the note, from [`PRE_SECONDS`] before its onset, is divided by that
//! response below the set's loop top (fading out by twice it; `LOOP_TOP` on the bass and
//! the electric, 6 kHz on the acoustic): the loop part, its first 75 ms
//! after the pre-roll kept. What the loop part plays back is taken from the note: the
//! rest of the real attack is the direct part, its first 60 ms after the pre-roll kept.
//! A set is scaled so that its pluck for the tone tool's reference note (an A2 at velocity
//! 0.8) is as loud as the computed pluck on it: every tone was levelled with that note.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr,
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss,
    clippy::cast_possible_wrap,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::float_arithmetic
)]

// Dev-dependencies are shared by every example and test; `stats_alloc` belongs to the
// no-allocation test, this marks it for the example's unused-dependency check.
use stats_alloc as _;

use std::path::{Path, PathBuf};

use gscore_guitar::{
    Attack, GuitarModel, LOOP_TOP, PRE_SECONDS, Pluck, PluckBank, PluckColour, PluckEntry,
    PluckFile, PluckSet, PluckString, StringModel, StringVoice, partial_levels, resample,
    ring_brightness,
};

const RATE: u32 = 48_000;
const RATE_F: f32 = 48_000.0;
/// The analysis length (5.5 s): long enough for the string's response to have died
/// down a long way.
const N: usize = 1 << 18;
/// What is kept after the pre-roll: the loop part, the direct part (seconds).
const LOOP_KEEP: f32 = 0.075;
const DIRECT_KEEP: f32 = 0.06;
/// What a palm-mute take keeps of its real attack after the pre-roll (seconds).
const PALM_DIRECT_KEEP: f32 = 0.2;
/// A palm mute's loop part is the recording's below this (Hz, fading out by twice it): its
/// highs are all its direct part's. Divided by a muted string's response up to the
/// ringing sets' [`LOOP_TOP`], a take played at a fret it was not recorded on rang a
/// whistle at 1-3 kHz, up to 29 dB over its neighbours (2026-12-10, the low E at fret 2
/// heard as "eek" on every chug): its loop part was cut for its own string's overtones.
/// Its highs are gone by the end of the direct part anyway. On the high strings it reaches
/// [`PALM_LOOP_FUNDAMENTALS`] times the note, so the loop part holds the note's
/// fundamental (cut below it, the open high E's attack read 22 cents flat).
const PALM_LOOP_TOP: f32 = 500.0;
/// The palm loop top's least height in fundamentals of the take.
const PALM_LOOP_FUNDAMENTALS: f32 = 2.0;
/// How far a palm mute's overtone may stand over its neighbours (dB) before it is cut.
/// A palm on the string damps its overtones unevenly: a take may keep one of them ringing
/// (2026-12-10: the heavy D string at fret 5 kept its 4th, louder than its fundamental, a
/// whistle on every chug of a power chord at frets 2-7, "eek, eek"). Played across the
/// frets a take covers, the whistle moves with it; evened here, every fret chugs alike.
const PALM_OVERTONE_ALLOWANCE: f32 = 3.0;
/// The first overtone a palm mute's evening cuts (2 = the octave is kept): the fundamental
/// and the octave are a chug's body (a strong octave is its weight, not a whistle). By
/// number, not frequency: a take plays up to 7 frets above its own (a third overtone
/// below 600 Hz in the take whistled at 620-660 Hz at fret 12).
const PALM_OVERTONE_FROM: usize = 2;
/// The highest overtone a palm mute's evening looks at.
const PALM_OVERTONES: usize = 16;
/// How much of a palm mute's attack its overtones are measured on (seconds).
const PALM_OVERTONE_SPAN: f32 = 0.15;

/// `segment` (its note at `pre`, pitch `f`) with each overtone that stands more than
/// [`PALM_OVERTONE_ALLOWANCE`] over its neighbours (the median of the two on each side)
/// cut to that, by a narrow cut run forwards and back (no delay, the onset stays put), from
/// the [`PALM_OVERTONE_FROM`]th overtone up (counted from 0, the fundamental).
fn even_overtones(segment: &[f32], pre: usize, f: f32) -> Vec<f32> {
    let span = (PALM_OVERTONE_SPAN * RATE as f32) as usize;
    let attack = &segment[pre..(pre + span).min(segment.len())];
    // Each overtone's level and its exact spot (the take's overtones run a little sharp).
    let mut levels: Vec<(f32, f32)> = Vec::new();
    for k in 1..=PALM_OVERTONES {
        let centre = f * k as f32;
        if centre > 0.4 * RATE as f32 {
            break;
        }
        let (mut best, mut at) = (f32::MIN, centre);
        let mut probe = centre * 0.97;
        while probe <= centre * 1.03 {
            let level = level_db(attack, probe);
            if level > best {
                (best, at) = (level, probe);
            }
            probe += (centre * 0.003).max(1.0);
        }
        levels.push((at, best));
    }
    let mut out: Vec<f64> = segment.iter().map(|&v| f64::from(v)).collect();
    for k in 1..levels.len() {
        let (at, level) = levels[k];
        let mut around: Vec<f32> = (k.saturating_sub(2)..(k + 3).min(levels.len()))
            .filter(|&j| j != k)
            .map(|j| levels[j].1)
            .collect();
        around.sort_by(f32::total_cmp);
        let neighbours = around[around.len() / 2];
        let excess = level - neighbours - PALM_OVERTONE_ALLOWANCE;
        if excess <= 0.0 || k < PALM_OVERTONE_FROM {
            continue;
        }
        if std::env::var_os("PLUCKS_VERBOSE").is_some() {
            eprintln!(
                "  {f:.1} Hz: overtone {} at {at:.0} Hz cut {excess:.1} dB",
                k + 1
            );
        }
        // Half the cut each way; about a quarter of the note wide.
        let q = 2.0 * (k + 1) as f64;
        cut(&mut out, f64::from(at), q, -f64::from(excess) / 2.0);
        out.reverse();
        cut(&mut out, f64::from(at), q, -f64::from(excess) / 2.0);
        out.reverse();
    }
    out.into_iter().map(|v| v as f32).collect()
}

/// The level (dB) of `x` at `frequency`, Hann-windowed.
fn level_db(x: &[f32], frequency: f32) -> f32 {
    let n = x.len() as f64;
    let step = std::f64::consts::TAU * f64::from(frequency) / f64::from(RATE);
    let (mut re, mut im) = (0.0, 0.0);
    for (i, &v) in x.iter().enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
        let a = step * i as f64;
        re += f64::from(v) * w * a.cos();
        im += f64::from(v) * w * a.sin();
    }
    (10.0 * (re * re + im * im).max(1e-30).log10()) as f32
}

/// `x` through a peaking filter (RBJ) at `centre` Hz, `gain_db`.
fn cut(x: &mut [f64], centre: f64, q: f64, gain_db: f64) {
    let a = 10f64.powf(gain_db / 40.0);
    let w = std::f64::consts::TAU * centre / f64::from(RATE);
    let alpha = w.sin() / (2.0 * q);
    let a0 = 1.0 + alpha / a;
    let (b0, b1, b2) = (
        (1.0 + alpha * a) / a0,
        -2.0 * w.cos() / a0,
        (1.0 - alpha * a) / a0,
    );
    let (a1, a2) = (-2.0 * w.cos() / a0, (1.0 - alpha / a) / a0);
    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    for v in x.iter_mut() {
        let y = b0 * *v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
        (x2, x1, y2, y1) = (x1, *v, y1, y);
        *v = y;
    }
}

/// How long a palm mute's attack is that its pitch is read on (seconds).
const PALM_ATTACK: f32 = 0.12;
/// The regularisation of the division (a share of the response's peak power).
const LAMBDA: f64 = 1e-6;
/// The overtone the local hold (see [`local_hold`]) starts from; it is full at twice it.
const HOLD_FROM: f64 = 16.0;

/// Whether `set`'s takes are tuned to their nominal pitches. A take keeps the instrument's
/// own intonation otherwise, and its recorded attack plays that far off the string it
/// starts (2026-12-01: the steel's soft low E at fret 12, 01 bar 15, a little sharp;
/// that take's fundamental lay 4 cents flat, others up to 13 off). The acoustics only: the
/// electric's and the bass's takes lie as far off (up to 18 cents, one picked bass note
/// 27), but their loop part ends at 1.2 kHz, so the string in tune carries their attack;
/// measured, a re-cut moved their attack's overtones by at most 3 cents and made the clean
/// electric tones 2.4 dB quieter, so their approved sets were kept.
fn retunes(set: PluckSet) -> bool {
    matches!(
        set,
        PluckSet::SteelFinger | PluckSet::SteelPick | PluckSet::NylonFinger | PluckSet::NylonPick
    )
}

/// How far the division is held above [`LOOP_TOP`] for `set` (from the [`HOLD_FROM`]th
/// overtone, fully from twice it): a share of the response's power averaged over one
/// overtone's spacing around each frequency. Only the acoustics' loop parts reach that
/// high. Their low strings' plucks rang a rough, noisy burst for about 0.1-0.5 s after the
/// direct part (2026-12-01: an unpleasant, nearly distorted fret noise, on a low E above
/// all): the steel's low E 10-17 dB over its pickup at 3-12 kHz, the nylon's
/// 12-17 dB between its overtones at 3-6 kHz. Held so, the steel's low E is within about
/// 5 dB of its pickup and keeps its A string's ringing at 1-3 kHz; the nylon's noise is
/// down 6-12 dB (its A string's faint overtones above 3 kHz go with it).
fn local_hold(set: PluckSet) -> f64 {
    match set {
        PluckSet::SteelFinger
        | PluckSet::SteelPick
        | PluckSet::NylonFinger
        | PluckSet::NylonPick => 1.0,
        PluckSet::BassFinger
        | PluckSet::BassPick
        | PluckSet::ElectricPick
        | PluckSet::ElectricPalmLight
        | PluckSet::ElectricPalmHeavy => 0.0,
    }
}

/// The response's power averaged over `width` bins around each bin (of the first half).
fn local_power(hs: &[Complex], width: f64) -> Vec<f64> {
    let half = hs.len() / 2 + 1;
    let mut sum = vec![0.0; half + 1];
    for k in 0..half {
        let (r, i) = hs[k];
        sum[k + 1] = sum[k] + r * r + i * i;
    }
    let reach = ((width / 2.0) as usize).max(1);
    (0..half)
        .map(|k| {
            let (a, b) = (k.saturating_sub(reach), (k + reach + 1).min(half));
            (sum[b] - sum[a]) / (b - a) as f64
        })
        .collect()
}

struct Note {
    set: PluckSet,
    recording: PathBuf,
    open: f32,
    fret: u8,
    velocity: f32,
    at: f32,
}

fn set_of(name: &str) -> PluckSet {
    PluckSet::ALL
        .into_iter()
        .find(|set| set.file_name().trim_end_matches(".gspk") == name)
        .unwrap_or_else(|| panic!("unknown set {name}"))
}

fn manifest(path: &Path, recordings: &Path) -> Vec<Note> {
    std::fs::read_to_string(path)
        .unwrap()
        .lines()
        .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        .map(|line| {
            let fields: Vec<&str> = line.split('|').map(str::trim).collect();
            assert_eq!(fields.len(), 6, "{line}");
            Note {
                set: set_of(fields[0]),
                recording: recordings.join(fields[1]),
                open: fields[2].parse().unwrap(),
                fret: fields[3].parse().unwrap(),
                velocity: fields[4].parse().unwrap(),
                at: fields[5].parse().unwrap(),
            }
        })
        .collect()
}

/// A mono WAV file's samples (16 or 24 bit PCM, or 32 bit float) at 48 kHz.
fn read_wav(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let chunk = |id: &[u8]| -> (usize, usize) {
        let mut at = 12;
        while at + 8 <= bytes.len() {
            let size = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap()) as usize;
            if &bytes[at..at + 4] == id {
                return (at + 8, size.min(bytes.len() - at - 8));
            }
            at += 8 + size + (size & 1);
        }
        panic!(
            "{}: no {} chunk",
            path.display(),
            String::from_utf8_lossy(id)
        );
    };
    let (fmt, _) = chunk(b"fmt ");
    let format = u16::from_le_bytes(bytes[fmt..fmt + 2].try_into().unwrap());
    let channels = u16::from_le_bytes(bytes[fmt + 2..fmt + 4].try_into().unwrap());
    let rate = u32::from_le_bytes(bytes[fmt + 4..fmt + 8].try_into().unwrap());
    let bits = u16::from_le_bytes(bytes[fmt + 14..fmt + 16].try_into().unwrap());
    assert!(
        channels == 1 && rate == RATE,
        "{}: mono 48 kHz",
        path.display()
    );
    let (data, size) = chunk(b"data");
    let data = &bytes[data..data + size];
    match (format, bits) {
        (1, 16) => data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0)
            .collect(),
        (1, 24) => data
            .as_chunks::<3>()
            .0
            .iter()
            .map(|b| (i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8) as f32 / 8_388_608.0)
            .collect(),
        (3 | 0xFFFE, 32) => data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| f32::from_le_bytes(*b))
            .collect(),
        other => panic!("{}: format {other:?}", path.display()),
    }
}

type Complex = (f64, f64);

fn fft(a: &mut [Complex], inverse: bool) {
    let n = a.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = std::f64::consts::TAU / len as f64 * if inverse { 1.0 } else { -1.0 };
        let step = (angle.cos(), angle.sin());
        for start in (0..n).step_by(len) {
            let mut w = (1.0, 0.0);
            for k in 0..len / 2 {
                let (u, v) = (a[start + k], a[start + k + len / 2]);
                let v = (v.0 * w.0 - v.1 * w.1, v.0 * w.1 + v.1 * w.0);
                a[start + k] = (u.0 + v.0, u.1 + v.1);
                a[start + k + len / 2] = (u.0 - v.0, u.1 - v.1);
                w = (w.0 * step.0 - w.1 * step.1, w.0 * step.1 + w.1 * step.0);
            }
        }
        len <<= 1;
    }
    if inverse {
        for value in a.iter_mut() {
            *value = (value.0 / n as f64, value.1 / n as f64);
        }
    }
}

fn spectrum(x: &[f32]) -> Vec<Complex> {
    let mut a: Vec<Complex> = (0..N)
        .map(|i| (f64::from(x.get(i).copied().unwrap_or(0.0)), 0.0))
        .collect();
    fft(&mut a, false);
    a
}

fn render(mut voice: StringVoice, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0_f32; frames];
    for block in out.chunks_mut(64) {
        voice.render(block);
    }
    out
}

fn voice(model: StringModel, open: f32) -> StringVoice {
    let mut voice = StringVoice::new(RATE_F, 25.0, model);
    voice.set_open(open);
    voice
}

fn recorded(
    model: StringModel,
    open: f32,
    f: f32,
    (e, d): (&[f32], &[f32]),
    palm: bool,
    frames: usize,
) -> Vec<f32> {
    let mut v = voice(model, open);
    if palm {
        let pluck = gscore_guitar::RecordedPluck {
            excitation: e.to_vec(),
            direct: d.to_vec(),
            onset: PRE_SECONDS * RATE_F,
            sped_top: 2.0 * LOOP_TOP,
            ..gscore_guitar::RecordedPluck::default()
        };
        v.pluck_recorded_onset_palm(f, 1.0, 1.0, &pluck, PluckColour::default());
    } else {
        v.pluck_recorded(f, 1.0, e, d);
    }
    render(v, frames)
}

/// The string's response to a click (palm-muted when `palm`), as a spectrum.
fn response(model: StringModel, open: f32, f: f32, palm: bool) -> Vec<Complex> {
    const CLICK: f32 = 1.0e4;
    // The click comes after the pre-roll: a pluck fades in over its first samples (a click
    // at the start would be silenced), and the response is taken from the click on.
    let pre = (PRE_SECONDS * RATE_F) as usize;
    let mut click = vec![0.0_f32; pre + 1];
    click[pre] = CLICK;
    let h: Vec<f32> = recorded(model, open, f, (&click, &[]), palm, pre + N)[pre..]
        .iter()
        .map(|x| x / CLICK)
        .collect();
    spectrum(&h)
}

/// The note's fundamental (Hz), from 0.2 s to 1.2 s after its onset: the peak of its
/// spectrum near `nominal` (±4 %), found to a tenth of a cent. Not the period of the whole
/// wave: the stretched, bright upper overtones pulled that short, and a take read up to 20
/// cents sharp (2026-12-01: the steel's soft low E at fret 12 read +16 cents, its
/// fundamental lay at -4).
fn pitch(x: &[f32], nominal: f32) -> f32 {
    let s = &x[9_600..57_600];
    let n = s.len() as f64;
    let level = |frequency: f64| -> f64 {
        let w = std::f64::consts::TAU * frequency / f64::from(RATE);
        let (mut re, mut im) = (0.0_f64, 0.0_f64);
        for (i, v) in s.iter().enumerate() {
            let hann = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n).cos();
            let value = f64::from(*v) * hann;
            re += value * (w * i as f64).cos();
            im += value * (w * i as f64).sin();
        }
        re * re + im * im
    };
    let nominal = f64::from(nominal);
    let at = |cents: f64| nominal * (cents / 1200.0).exp2();
    // A coarse scan over ±4 % in 2-cent steps, then a golden search to a tenth of a cent.
    let coarse = (-68..=68)
        .map(|step| f64::from(step) * 2.0)
        .max_by(|a, b| level(at(*a)).total_cmp(&level(at(*b))))
        .unwrap_or(0.0);
    let (mut lo, mut hi) = (coarse - 2.0, coarse + 2.0);
    let ratio = 0.5 * (5.0_f64.sqrt() - 1.0);
    while hi - lo > 0.1 {
        let a = hi - ratio * (hi - lo);
        let c = lo + ratio * (hi - lo);
        if level(at(a)) > level(at(c)) {
            hi = c;
        } else {
            lo = a;
        }
    }
    at(0.5 * (lo + hi)) as f32
}

/// Where a palm mute's attack lies (Hz): its first [`PALM_ATTACK`] seconds, partials 1 to 6
/// (up to 4 kHz), each found within 60 cents of `n` times `nominal` and weighed by its
/// power. Played as recorded, the reference's chugs started 8 to 54 cents sharp (heavy ones
/// most: the palm pulls the strings sharp, 2026-12-10), half a semitone off a bass playing
/// with them; tuned by this, a chug lands on its note.
fn attack_pitch(x: &[f32], nominal: f32) -> f32 {
    let n = (PALM_ATTACK * RATE_F) as usize;
    let windowed: Vec<f64> = (0..n)
        .map(|i| {
            f64::from(x[i]) * (0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos())
        })
        .collect();
    let power = |hz: f64| {
        let w = std::f64::consts::TAU * hz / f64::from(RATE);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, v) in windowed.iter().enumerate() {
            let a = w * i as f64;
            re += v * a.cos();
            im += v * a.sin();
        }
        re * re + im * im
    };
    let (mut sum, mut total) = (0.0, 0.0);
    for partial in 1..=6 {
        let target = f64::from(nominal) * f64::from(partial);
        if target > 4_000.0 {
            break;
        }
        let (mut best, mut best_power) = (0.0, 0.0);
        let mut cents = -60.0;
        while cents <= 60.0 {
            let p = power(target * (cents / 1200.0_f64).exp2());
            if p > best_power {
                (best, best_power) = (cents, p);
            }
            cents += 0.5;
        }
        sum += best * best_power;
        total += best_power;
    }
    let cents = if total > 0.0 { sum / total } else { 0.0 };
    nominal * (cents / 1200.0).exp2() as f32
}

/// The loop part and the direct part of `note` (from the pre-roll on), on a palm-muted
/// string when `palm`.
fn extract(
    model: StringModel,
    open: f32,
    f: f32,
    note: &[f32],
    (top, hold): (f32, f64),
    palm: bool,
) -> (Vec<f32>, Vec<f32>) {
    let pre = (PRE_SECONDS * RATE_F) as usize;
    let hs = response(model, open, f, palm);
    let os = spectrum(note);
    let bin = f64::from(RATE) / N as f64;
    let top = f64::from(top);
    let peak = hs.iter().map(|(r, i)| r * r + i * i).fold(0.0, f64::max);
    let local = local_power(&hs, f64::from(f) / bin);
    let share = hold;
    let mut e: Vec<Complex> = hs
        .iter()
        .zip(&os)
        .enumerate()
        .map(|(k, (h, o))| {
            let frequency = k.min(N - k) as f64 * bin;
            let taper = if frequency <= top {
                1.0
            } else if frequency >= 2.0 * top {
                0.0
            } else {
                (std::f64::consts::FRAC_PI_2 * (frequency / top).log2())
                    .cos()
                    .powi(2)
            };
            // Above the electric's loop top the division is also held to the response's
            // local level, from the 16th overtone on (where the stiffness allpasses stop
            // following the real stretch) and fully from the 32nd: between the model's
            // overtones, where a real one lies a little off them (high up on a low string),
            // it would raise the recording up to 60 dB into a burst that rings on in the
            // string after the direct part ends.
            let overtone = frequency / f64::from(f);
            let ramp = ((overtone - HOLD_FROM) / HOLD_FROM).clamp(0.0, 1.0);
            let held = if frequency > f64::from(LOOP_TOP) {
                share * ramp * local[k.min(N - k)]
            } else {
                0.0
            };
            let d = h.0 * h.0 + h.1 * h.1 + LAMBDA * peak + held;
            (
                taper * (o.0 * h.0 + o.1 * h.1) / d,
                taper * (o.1 * h.0 - o.0 * h.1) / d,
            )
        })
        .collect();
    fft(&mut e, true);
    let keep = pre + (LOOP_KEEP * RATE_F) as usize;
    let fade = keep / 4;
    let e: Vec<f32> = (0..keep)
        .map(|i| {
            let w = if i + fade >= keep {
                0.5 + 0.5 * (std::f64::consts::PI * (i + fade - keep) as f64 / fade as f64).cos()
            } else {
                1.0
            };
            (e[i].0 * w) as f32
        })
        .collect();
    // What the loop part makes, and the rest of the real attack.
    let mut y = spectrum(&e);
    for (x, h) in y.iter_mut().zip(&hs) {
        *x = (x.0 * h.0 - x.1 * h.1, x.0 * h.1 + x.1 * h.0);
    }
    fft(&mut y, true);
    let keep = if palm { PALM_DIRECT_KEEP } else { DIRECT_KEEP };
    let length = pre + (keep * RATE_F) as usize;
    let (fade_in, fade_out) = (240, 720);
    let d: Vec<f32> = (0..length)
        .map(|i| {
            let w = if i < fade_in {
                i as f32 / fade_in as f32
            } else if i + fade_out >= length {
                (length - i) as f32 / fade_out as f32
            } else {
                1.0
            };
            (note[i] - y[i].0 as f32) * w
        })
        .collect();
    (e, d)
}

/// How high the set's loop part is the recording's own, Hz, and its rate in the file (it
/// holds nothing above twice the top). The acoustic's ringing highs are its recording's
/// too: cut at 1.2 kHz, its notes rang 15 to 23 dB too dark above 2.4 kHz in their first
/// second and a half (2026-11-28).
fn loop_top(set: PluckSet) -> f32 {
    match set {
        PluckSet::SteelFinger
        | PluckSet::SteelPick
        | PluckSet::NylonFinger
        | PluckSet::NylonPick => 6_000.0,
        PluckSet::BassFinger
        | PluckSet::BassPick
        | PluckSet::ElectricPick
        | PluckSet::ElectricPalmLight
        | PluckSet::ElectricPalmHeavy => LOOP_TOP,
    }
}

fn loop_rate(set: PluckSet) -> u32 {
    match set {
        PluckSet::SteelFinger
        | PluckSet::SteelPick
        | PluckSet::NylonFinger
        | PluckSet::NylonPick => 24_000,
        PluckSet::BassFinger
        | PluckSet::BassPick
        | PluckSet::ElectricPick
        | PluckSet::ElectricPalmLight
        | PluckSet::ElectricPalmHeavy => 12_000,
    }
}

fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
}

/// The tone tool's reference note (`gscore-app`'s `tone_tool::measure`): an A2 at velocity
/// 0.8, measured from 0.2 to 1.5 s, on a voice made for 60 Hz.
const REFERENCE: f32 = 110.0;
const REFERENCE_VELOCITY: f32 = 0.8;
const REFERENCE_FROM: f32 = 0.2;
const REFERENCE_TO: f32 = 1.5;

/// The gain that makes the set's pluck for the reference note (the one the engine would
/// choose) as loud as the computed pluck on it: every tone was levelled with that note,
/// so tones keep their levels; the other notes keep the recording's balance.
fn reference_gain(model: StringModel, strings: &[PluckString], top: f32) -> f32 {
    let file = PluckFile {
        direct_rate: RATE,
        loop_rate: RATE,
        loop_top: top,
        strings: strings.to_vec(),
    };
    let bank = PluckBank::from_file(&file, RATE).unwrap();
    let (pluck, amplitude, speed) = bank.choose(REFERENCE, 0, REFERENCE_VELOCITY).unwrap();
    let window = |out: &[f32], offset: usize| {
        let from = offset + (REFERENCE_FROM * RATE_F) as usize;
        let to = offset + (REFERENCE_TO * RATE_F) as usize;
        rms(&out[from..to])
    };
    let frames = (2.0 * RATE_F) as usize;
    let mut computed = StringVoice::new(RATE_F, 60.0, model);
    computed.pluck(Pluck {
        frequency: REFERENCE,
        velocity: REFERENCE_VELOCITY,
        attack: Attack::Pick,
        palm_mute: false,
        dead: false,
        harmonic: false,
    });
    let computed = render(computed, frames);
    let pre = (PRE_SECONDS * RATE_F) as usize;
    let mut played = StringVoice::new(RATE_F, 60.0, model);
    played.set_open(REFERENCE);
    played.pluck_recorded_onset(REFERENCE, amplitude, speed, pluck, PluckColour::default());
    let played = render(played, frames + pre);
    window(&computed, 0) / window(&played, pre).max(1e-9)
}

fn preset(set: PluckSet) -> StringModel {
    match set {
        PluckSet::BassFinger | PluckSet::BassPick => GuitarModel::Bass.strings(),
        PluckSet::ElectricPick | PluckSet::ElectricPalmLight | PluckSet::ElectricPalmHeavy => {
            StringModel {
                palm_mute: set
                    .palm_weight()
                    .unwrap_or(GuitarModel::Electric.strings().palm_mute),
                ..GuitarModel::Electric.strings()
            }
        }
        PluckSet::SteelFinger | PluckSet::SteelPick => GuitarModel::Steel.strings(),
        PluckSet::NylonFinger | PluckSet::NylonPick => GuitarModel::Nylon.strings(),
    }
}

/// The first sample of `audio` above 5 % of the note's peak (the note about `at` seconds
/// in) and above the noise before it.
fn onset_of(audio: &[f32], at: f32) -> usize {
    let from = ((at - 0.1) * RATE_F) as usize;
    let loudest = |part: &[f32]| part.iter().fold(0.0_f32, |m, v| m.max(v.abs()));
    let peak = loudest(&audio[from..from + 24_000]);
    // Above the noise too: the acoustic's pickup is 15 dB noisier than the
    // electric's DI, and a soft note's 5 % lies within its noise.
    let noise = loudest(&audio[from - 4_800..from]);
    from + audio[from..]
        .iter()
        .position(|v| v.abs() > (0.05 * peak).max(2.0 * noise))
        .unwrap()
}

/// How bright the note at `onset` rang in `audio`, as playback measures a take on the
/// string ([`ring_brightness`]): lined up as playback lines a take up, on the first point
/// where its sound reaches a fifth of its peak (its largest swing within a millisecond, in
/// the 80 ms from 10 ms before the onset found).
fn recorded_brightness(audio: &[f32], onset: usize) -> f32 {
    let smooth = 48;
    let from = onset - (0.010 * RATE_F) as usize;
    let until = onset + (0.080 * RATE_F) as usize;
    let envelope: Vec<f32> = (from..until)
        .map(|at| {
            audio[at..at + smooth]
                .iter()
                .fold(0.0_f32, |m, v| m.max(v.abs()))
        })
        .collect();
    let peak = envelope.iter().fold(0.0_f32, |m, v| m.max(*v));
    let attack = from + envelope.iter().position(|v| *v >= 0.2 * peak).unwrap_or(0);
    let pre = (PRE_SECONDS * RATE_F) as usize;
    ring_brightness(&audio[attack - pre..attack + RATE as usize], RATE_F)
}

/// Whether `set`'s takes keep how bright they rang in their recordings: the acoustics',
/// whose loop part is the recording's own up to 6 kHz ([`loop_top`]), so the string rings
/// what was recorded there. The electric's and the bass's highs are the string model's
/// (their loop part ends at [`LOOP_TOP`]): their tones were set on it.
fn measures_brightness(set: PluckSet) -> bool {
    retunes(set)
}

/// Gives each take of the sets in `out` the brightness its note rang with in its recording,
/// leaving its samples as they are, and prints it beside how bright the take plays.
fn measure_brightness(notes: &[Note], out: &Path, wanted: impl Fn(PluckSet) -> bool) {
    let mut cache: Vec<(PathBuf, Vec<f32>)> = Vec::new();
    for set in PluckSet::ALL
        .into_iter()
        .filter(|set| wanted(*set) && measures_brightness(*set))
    {
        let path = out.join(set.file_name());
        let mut file = PluckFile::decode(&std::fs::read(&path).unwrap()).unwrap();
        let mut bank = PluckBank::from_file(&file, RATE).unwrap();
        bank.measure_loudness(preset(set), RATE);
        for note in notes.iter().filter(|note| note.set == set) {
            if !cache.iter().any(|(path, _)| *path == note.recording) {
                cache.push((note.recording.clone(), read_wav(&note.recording)));
            }
            let audio = &cache
                .iter()
                .find(|(path, _)| *path == note.recording)
                .unwrap()
                .1;
            let recorded = recorded_brightness(audio, onset_of(audio, note.at));
            let entry = file
                .strings
                .iter_mut()
                .find(|s| (s.open / note.open - 1.0).abs() < 0.01)
                .and_then(|s| {
                    s.entries
                        .iter_mut()
                        .find(|e| e.fret == note.fret && (e.velocity - note.velocity).abs() < 1e-3)
                })
                .unwrap_or_else(|| panic!("{set:?}: no take for {:?}", note.recording));
            entry.recorded_brightness = Some(recorded);
            let (pluck, _, speed) = bank.choose(note.open, note.fret, note.velocity).unwrap();
            println!(
                "{:?} {:>7.2} Hz fret {:>2} velocity {:.2}: recorded {:>6.1} dB, played {:>6.1} dB ({:+.1}){}",
                set,
                note.open,
                note.fret,
                note.velocity,
                recorded,
                pluck.brightness,
                pluck.brightness - recorded,
                if (speed - 1.0).abs() > 1e-3 || pluck.rough {
                    " (rough: another take plays)"
                } else {
                    ""
                }
            );
        }
        std::fs::write(&path, file.encode()).unwrap();
        println!("{set:?} -> {}", path.display());
    }
}

/// The file beside the sets that lists how each acoustic take plays at its own note as it
/// was cut ([`PluckBank::played_partials`]): a test holds playback to it.
const PLAYED_FILE: &str = "played.txt";

/// Writes how each take of `set` (in `out`) plays now into [`PLAYED_FILE`] there, in place
/// of the set's lines.
fn write_played(out: &Path, set: PluckSet) {
    let file = PluckFile::decode(&std::fs::read(out.join(set.file_name())).unwrap()).unwrap();
    let bank = PluckBank::load_from(&file, set, RATE).unwrap();
    let name = set.file_name().trim_end_matches(".gspk");
    let path = out.join(PLAYED_FILE);
    let old = std::fs::read_to_string(&path).unwrap_or_else(|_| {
        "# How each acoustic take plays at its own note as its set was cut: set, open string \
         (Hz), fret, strength, then its first partials (dB, the loudest 0).\n\
         # Written by `examples/plucks.rs`; a test holds playback to it.\n"
            .to_owned()
    });
    let mut lines: Vec<String> = old
        .lines()
        .filter(|line| line.split_whitespace().next() != Some(name))
        .map(str::to_owned)
        .collect();
    for (open, fret, velocity, levels) in bank.played_partials(set.instrument().strings(), RATE) {
        let levels: Vec<String> = levels.iter().map(|l| format!("{l:.1}")).collect();
        lines.push(format!(
            "{name} {open:.2} {fret} {velocity:.2} {}",
            levels.join(" ")
        ));
    }
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    println!("{set:?}: how its takes play -> {}", path.display());
}

/// Plays each take of the acoustic sets in `out` at its own note and prints how far its
/// partials stray from its recording's (see the module docs).
fn fidelity(notes: &[Note], out: &Path, wanted: impl Fn(PluckSet) -> bool) {
    let mut cache: Vec<(PathBuf, Vec<f32>)> = Vec::new();
    for set in PluckSet::ALL
        .into_iter()
        .filter(|set| wanted(*set) && retunes(*set))
    {
        let file = PluckFile::decode(&std::fs::read(out.join(set.file_name())).unwrap()).unwrap();
        let bank = PluckBank::load_from(&file, set, RATE).unwrap();
        let mut strays = Vec::new();
        for note in notes.iter().filter(|note| note.set == set) {
            if !cache.iter().any(|(path, _)| *path == note.recording) {
                cache.push((note.recording.clone(), read_wav(&note.recording)));
            }
            let audio = &cache
                .iter()
                .find(|(path, _)| *path == note.recording)
                .unwrap()
                .1;
            let onset = onset_of(audio, note.at);
            let f = note.open * (f32::from(note.fret) / 12.0).exp2();
            let recorded = partial_levels(&audio[onset..], f, RATE_F);
            let (pluck, amp, speed) = bank.choose(note.open, note.fret, note.velocity).unwrap();
            let mut voice = StringVoice::new(RATE_F, 25.0, preset(set));
            voice.set_open(note.open);
            voice.pluck_recorded_onset(f, amp, speed, pluck, PluckColour::default());
            let pre = (PRE_SECONDS * RATE_F) as usize;
            let mut played = vec![0.0_f32; pre + RATE as usize];
            for block in played.chunks_mut(64) {
                voice.render(block);
            }
            let played = partial_levels(&played[pre..], f, RATE_F);
            let off: Vec<f64> = played
                .iter()
                .zip(&recorded)
                .map(|(p, r)| f64::from(p - r))
                .collect();
            let worst = off
                .iter()
                .copied()
                .fold(0.0_f64, |m, d| if d.abs() > m.abs() { d } else { m });
            let mean = (off.iter().map(|d| d * d).sum::<f64>() / off.len() as f64).sqrt();
            strays.push(mean);
            println!(
                "{set:?} {:>7.2} Hz fret {:>2} velocity {:.2}: {mean:>5.1} dB rms, worst {worst:+5.1} dB{}  [{}]",
                note.open,
                note.fret,
                note.velocity,
                if pluck.rough || (speed - 1.0).abs() > 1e-3 {
                    " (another take plays)"
                } else {
                    ""
                },
                off.iter()
                    .map(|d| format!("{d:+.0}"))
                    .collect::<Vec<_>>()
                    .join(" "),
            );
        }
        strays.sort_by(f64::total_cmp);
        println!(
            "{set:?}: median {:.1} dB rms, worst {:.1} dB rms",
            strays[strays.len() / 2],
            strays.last().copied().unwrap_or(0.0)
        );
    }
}

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let brightness_only = args.get(1).is_some_and(|arg| arg == "--brightness");
    if brightness_only {
        args.remove(1);
    }
    let fidelity_only = args.get(1).is_some_and(|arg| arg == "--fidelity");
    if fidelity_only {
        args.remove(1);
    }
    let played_only = args.get(1).is_some_and(|arg| arg == "--played");
    if played_only {
        args.remove(1);
    }
    let recordings = PathBuf::from(args.get(1).expect("the recordings folder"));
    let out = PathBuf::from(
        args.get(2)
            .expect("the plucks' folder (plucks/data in guitarscore-sounds)"),
    );
    let only: Option<Vec<PluckSet>> = args
        .get(3)
        .map(|list| list.split(',').map(|name| set_of(name.trim())).collect());
    let wanted = |set: PluckSet| only.as_ref().is_none_or(|only| only.contains(&set));
    let notes = manifest(&out.join("manifest.txt"), &recordings);
    if brightness_only {
        measure_brightness(&notes, &out, wanted);
        return;
    }
    if fidelity_only {
        fidelity(&notes, &out, wanted);
        return;
    }
    if played_only {
        for set in PluckSet::ALL
            .into_iter()
            .filter(|set| wanted(*set) && retunes(*set))
        {
            write_played(&out, set);
        }
        return;
    }
    let pre = (PRE_SECONDS * RATE_F) as usize;
    let mut cache: Vec<(PathBuf, Vec<f32>)> = Vec::new();
    // Each set's scale, for the palm-mute sets that take their ringing set's.
    let mut gains: Vec<(PluckSet, f32)> = Vec::new();
    for set in PluckSet::ALL {
        // A set not asked for is still made when a palm-mute set asked for takes its scale.
        let needed = wanted(set)
            || PluckSet::ALL.into_iter().any(|other| {
                wanted(other) && set.palm().is_some_and(|(l, h)| l == other || h == other)
            });
        if !needed {
            continue;
        }
        let model = preset(set);
        let palm = set.palm_weight().is_some();
        let mut strings: Vec<PluckString> = Vec::new();
        let mut ratios = Vec::new();
        for note in notes.iter().filter(|note| note.set == set) {
            if !cache.iter().any(|(path, _)| *path == note.recording) {
                cache.push((note.recording.clone(), read_wav(&note.recording)));
            }
            let audio = &cache
                .iter()
                .find(|(path, _)| *path == note.recording)
                .unwrap()
                .1;
            let onset = onset_of(audio, note.at);
            let start = onset - pre;
            let segment = &audio[start..start + N];
            let nominal = note.open * (f32::from(note.fret) / 12.0).exp2();
            // A palm mute has died away before the pitch could be read (from 0.2 s on): it
            // is read on its attack.
            let f = if palm {
                attack_pitch(&segment[pre..], nominal)
            } else {
                pitch(&segment[pre..], nominal)
            };
            let open = f / (f32::from(note.fret) / 12.0).exp2();
            let evened;
            let segment = if palm {
                evened = even_overtones(segment, pre, f);
                &evened[..]
            } else {
                segment
            };
            let (e, d) = extract(
                model,
                open,
                f,
                segment,
                (
                    if palm {
                        PALM_LOOP_TOP.max(PALM_LOOP_FUNDAMENTALS * f)
                    } else {
                        loop_top(set)
                    },
                    local_hold(set),
                ),
                palm,
            );
            let measured = f;
            // Played back, a pluck is taken to be at its string's nominal pitch: a take
            // played sharp or flat is tuned to it here (its loop part was divided by a
            // string at the take's own pitch, so it stays matched to the string it plays).
            let (e, d, open, f) = if retunes(set) || palm {
                let from = (f64::from(RATE) * f64::from(nominal) / f64::from(f)).round() as u32;
                (
                    resample(&e, from, RATE),
                    resample(&d, from, RATE),
                    note.open,
                    nominal,
                )
            } else {
                (e, d, open, f)
            };
            // How loud the computed pluck is at this strength, against this one played back.
            let mut computed = voice(model, open);
            computed.pluck(Pluck {
                frequency: f,
                velocity: note.velocity,
                attack: Attack::Pick,
                palm_mute: palm,
                dead: false,
                harmonic: false,
            });
            let computed = render(computed, 24_000);
            let back = recorded(model, open, f, (&e, &d), palm, pre + 24_000);
            let ratio = rms(&computed) / rms(&back[pre..]).max(1e-9);
            ratios.push(ratio);
            println!(
                "{:?} {:>7.2} Hz fret {:>2} velocity {:.2}: onset {:.3} s, pitch {:.2} Hz ({:+.0} cents), computed/recorded {:+.1} dB",
                set,
                note.open,
                note.fret,
                note.velocity,
                onset as f32 / RATE_F,
                measured,
                1200.0 * (measured / nominal).log2(),
                20.0 * ratio.log10()
            );
            let entry = PluckEntry {
                fret: note.fret,
                velocity: note.velocity,
                excitation: e,
                direct: d,
                recorded_brightness: measures_brightness(set)
                    .then(|| recorded_brightness(audio, onset)),
            };
            match strings
                .iter_mut()
                .find(|s| (s.open / note.open - 1.0).abs() < 0.01)
            {
                Some(string) => string.entries.push(entry),
                None => strings.push(PluckString {
                    open: note.open,
                    entries: vec![entry],
                }),
            }
        }
        let ringing = PluckSet::ALL
            .into_iter()
            .find(|each| each.palm().is_some_and(|(l, h)| l == set || h == set));
        let gain = match ringing {
            Some(ringing) => {
                gains
                    .iter()
                    .find(|(each, _)| *each == ringing)
                    .expect("the ringing set is made first")
                    .1
            }
            None => reference_gain(model, &strings, loop_top(set)),
        };
        gains.push((set, gain));
        if !wanted(set) {
            continue;
        }
        for entry in strings.iter_mut().flat_map(|s| s.entries.iter_mut()) {
            for x in entry.direct.iter_mut() {
                *x *= gain;
            }
            entry.excitation = resample(&entry.excitation, RATE, loop_rate(set))
                .iter()
                .map(|x| x * gain)
                .collect();
        }
        let file = PluckFile {
            direct_rate: RATE,
            loop_rate: loop_rate(set),
            loop_top: loop_top(set),
            strings,
        };
        let bytes = file.encode();
        let path = out.join(set.file_name());
        std::fs::write(&path, &bytes).unwrap();
        println!(
            "{:?}: {} plucks, scaled {:+.1} dB (the reference note), {} kB -> {}",
            set,
            ratios.len(),
            20.0 * gain.log10(),
            bytes.len() / 1024,
            path.display()
        );
        if retunes(set) && wanted(set) {
            write_played(&out, set);
        }
    }
}
