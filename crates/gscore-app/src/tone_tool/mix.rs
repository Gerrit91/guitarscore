//! `tones mix`: how loud the tracks of real songs come out with the factory defaults.
//!
//! Each track is rendered alone, as the app plays it on a fresh machine (its program's or
//! Guitar Pro sound's built-in tone, the default drum parts, room and buses), with every
//! track's volume at 0 dB, and then the whole mix. The loudness is the integrated
//! loudness of ITU-R BS.1770 (K-weighted, gated), in LUFS, so a distorted guitar that
//! holds its level is weighed against a drum kit that only peaks as a listener hears it.
//!
//! This runs only in the tool (the `tones` example), never in the application.

use std::path::PathBuf;

use gscore_model::{Song, TrackIndex};
use gscore_play::Sequence;

use crate::playback::Playback;

use super::*;

/// What `mix` was asked to do.
#[derive(Debug, Default)]
pub(super) struct MixArgs {
    files: Vec<PathBuf>,
    /// Only the first this many seconds of each song (`None`: all of it).
    seconds: Option<f32>,
    /// Keep the song's own volumes instead of setting every track to 0 dB.
    own_volumes: bool,
    /// Render only the drum tracks alone (and the whole mix): the drum bus and the master
    /// are tuned in minutes instead of a quarter of an hour.
    drums_only: bool,
    /// Only this track (1-based, as printed).
    track: Option<usize>,
    /// Also write each rendering into this folder, to listen to it.
    out: Option<PathBuf>,
    /// Play as this machine does: its settings' string sounds and chains, saved tones,
    /// drum parts, buses and master chain, instead of a fresh machine's.
    machine: bool,
}

pub(super) fn parse_mix(args: &[String]) -> Result<MixArgs, String> {
    let mut mix = MixArgs::default();
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--seconds" => {
                let text = next_value(&mut rest, argument)?;
                let seconds: f32 = text
                    .parse()
                    .ok()
                    .filter(|s: &f32| s.is_finite() && *s > 0.0)
                    .ok_or_else(|| format!("`{text}` is not a length in seconds"))?;
                mix.seconds = Some(seconds);
            }
            "--own-volumes" => mix.own_volumes = true,
            "--drums-only" => mix.drums_only = true,
            "--track" => {
                let text = next_value(&mut rest, argument)?;
                let track: usize = text
                    .parse()
                    .ok()
                    .filter(|&t: &usize| t > 0)
                    .ok_or_else(|| format!("`{text}` is not a track number"))?;
                mix.track = Some(track);
            }
            "--out" => mix.out = Some(PathBuf::from(next_value(&mut rest, argument)?)),
            "--machine" => mix.machine = true,
            other if other.starts_with("--") => {
                return Err(format!("unknown option `{other}`\n\n{USAGE}"));
            }
            file => mix.files.push(PathBuf::from(file)),
        }
    }
    if mix.files.is_empty() {
        return Err(format!("`mix` needs at least one song file\n\n{USAGE}"));
    }
    Ok(mix)
}

/// The rate the songs are rendered at.
const RATE: u32 = 48_000;

pub(super) fn run_mix(args: MixArgs) -> Result<(), String> {
    let soundfont = gscore_audio::find_soundfont()
        .ok_or_else(|| "no SoundFont found (set GSCORE_SOUNDFONT)".to_owned())?;
    println!("SoundFont {}", soundfont.display());
    let bank = gscore_audio::SoundBank::open(&soundfont).map_err(|e| e.to_string())?;
    let machine = if args.machine {
        let path = settings_path(None)?;
        println!("this machine's settings: {}", path.display());
        Some(load_settings(&path)?)
    } else {
        None
    };
    for path in &args.files {
        let imported = gscore_session::open(path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let mut song = imported.song;
        prepare(&mut song, args.own_volumes)?;
        println!("\n{}", path.display());
        let names: Vec<String> = song.tracks().map(|t| t.name().to_owned()).collect();
        for (track, name) in names.iter().enumerate() {
            let drums = song
                .track(TrackIndex::new(track))
                .is_some_and(|view| view.is_percussion());
            if (args.drums_only && !drums) || args.track.is_some_and(|only| only != track + 1) {
                continue;
            }
            let mut only = song.clone();
            for other in 0..only.track_count() {
                let _ = only
                    .set_track_mute(TrackIndex::new(other), other != track)
                    .map_err(|e| e.to_string())?;
            }
            let (left, right, label) =
                render(&only, &bank, machine.as_ref(), args.seconds, Some(track))?;
            print_line(&format!("{:>2} {name}", track + 1), &label, &left, &right);
            if let Some(dir) = &args.out {
                write_out(dir, &format!("{:02}-{name}", track + 1), &left, &right)?;
            }
        }
        if args.track.is_some() {
            continue;
        }
        let (left, right, _) = render(&song, &bank, machine.as_ref(), args.seconds, None)?;
        print_line("   the whole mix", "", &left, &right);
        if let Some(dir) = &args.out {
            write_out(dir, "mix", &left, &right)?;
        }
    }
    Ok(())
}

/// Every track sounding, at 0 dB unless the song's own volumes are kept; the master at
/// unity.
fn prepare(song: &mut Song, own_volumes: bool) -> Result<(), String> {
    for index in 0..song.track_count() {
        let track = TrackIndex::new(index);
        let _ = song
            .set_track_mute(track, false)
            .map_err(|e| e.to_string())?;
        let _ = song
            .set_track_solo(track, false)
            .map_err(|e| e.to_string())?;
        if !own_volumes {
            let _ = song
                .set_track_volume(track, 127)
                .map_err(|e| e.to_string())?;
        }
    }
    let _ = song
        .set_master_volume(gscore_model::MASTER_UNITY)
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// `song` rendered as a fresh machine plays it, and what plays `track`.
fn render(
    song: &Song,
    bank: &gscore_audio::SoundBank,
    machine: Option<&Settings>,
    seconds: Option<f32>,
    track: Option<usize>,
) -> Result<(Vec<f32>, Vec<f32>, String), String> {
    let mut playback = Playback::default();
    // As the app hands its settings to playback when it starts.
    if let Some(settings) = machine {
        playback.store_string_sounds(settings.string_sounds);
        playback.store_string_chains(settings.string_chains.clone());
        playback.store_string_presets(settings.string_presets.clone());
        playback.store_drum_parts(settings.drum_parts.clone());
        playback.store_reverb_bus(settings.reverb_bus.clone());
        playback.store_compressor_bus(settings.compressor_bus.clone());
        playback.store_chorus_bus(settings.chorus_bus.clone());
        playback.store_master_chain(settings.master_chain.clone());
    }
    let rse_tones: BTreeMap<usize, String> = (0..song.track_count())
        .filter_map(|track| {
            let key = crate::rse_sound::of_track(song, track)?;
            Some((track, crate::tone_library::for_rse(&key)?.name.clone()))
        })
        .collect();
    let sequence = crate::playback::with_engines(
        Sequence::new(song, None).map_err(|e| e.to_string())?,
        true,
        &[],
    );
    let label = track
        .map(|track| playback.export_label(&sequence, &rse_tones, track))
        .unwrap_or_default();
    playback.set_track_rse_tones(rse_tones);
    playback.follow_for_export(&sequence);
    let rooms: BTreeMap<usize, crate::playback::DrumRoomChoice> = (0..song.track_count())
        .filter(|&track| {
            song.track(TrackIndex::new(track))
                .is_some_and(|view| view.is_percussion())
        })
        .map(|track| {
            (
                track,
                crate::playback::DrumRoomChoice {
                    room: crate::chain_settings::default_drum_room(),
                    send: 0,
                },
            )
        })
        .collect();
    playback.set_drum_rooms(rooms);
    let trims: Vec<(usize, f32)> = sequence
        .performance
        .tracks
        .iter()
        .map(|t| {
            (
                t.track.get(),
                crate::chain_settings::default_trim_db(t.engine),
            )
        })
        .collect();
    let tones = playback.export_tones();
    let (track_models, chains) = tones.resolve(&sequence);
    let mut wav = Vec::new();
    gscore_audio::write_wav_with(
        &mut wav,
        &sequence,
        bank,
        RATE,
        &playback.string_models(),
        &track_models,
        &chains,
        &trims,
        &playback.export_rooms(),
        &playback.export_parts(),
        &playback.export_buses(),
    )
    .map_err(|e| e.to_string())?;
    let limit = seconds.map_or(usize::MAX, |s| (s * RATE as f32) as usize);
    let (mut left, mut right) = decode_wav(&wav);
    left.truncate(limit);
    right.truncate(limit);
    Ok((left, right, label))
}

/// Writes `left` and `right` as `dir/name.wav` (16-bit stereo at [`RATE`]).
fn write_out(dir: &Path, name: &str, left: &[f32], right: &[f32]) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("{name}.wav"));
    let frames = u32::try_from(left.len()).map_err(|_| "too long".to_owned())?;
    let data = frames.saturating_mul(4);
    let mut wav = Vec::with_capacity(44 + left.len() * 4);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36_u32.saturating_add(data)).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16_u32.to_le_bytes());
    wav.extend_from_slice(&1_u16.to_le_bytes());
    wav.extend_from_slice(&2_u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 4).to_le_bytes());
    wav.extend_from_slice(&4_u16.to_le_bytes());
    wav.extend_from_slice(&16_u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for (l, r) in left.iter().zip(right) {
        for sample in [l, r] {
            let value = (sample.clamp(-1.0, 1.0) * 32_767.0) as i16;
            wav.extend_from_slice(&value.to_le_bytes());
        }
    }
    std::fs::write(&path, wav).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    println!("     wrote {}", path.display());
    Ok(())
}

/// The samples of a 16-bit stereo WAV file as written by `gscore_audio::write_wav_with`.
pub(super) fn decode_wav(wav: &[u8]) -> (Vec<f32>, Vec<f32>) {
    wav.get(44..)
        .unwrap_or_default()
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[l0, l1, r0, r1]| {
            let sample = |a: u8, b: u8| f32::from(i16::from_le_bytes([a, b])) / 32_767.0;
            (sample(l0, l1), sample(r0, r1))
        })
        .unzip()
}

fn print_line(name: &str, label: &str, left: &[f32], right: &[f32]) {
    let lufs = integrated_loudness(left, right, RATE as f32);
    let peak = left
        .iter()
        .chain(right)
        .fold(0.0_f32, |peak, s| peak.max(s.abs()));
    let peak_db = 20.0 * peak.max(1e-9).log10();
    let clipped = left
        .iter()
        .chain(right)
        .filter(|s| s.abs() >= 0.9999)
        .count();
    let lufs_text = lufs.map_or_else(|| "silent".to_owned(), |l| format!("{l:6.1} LUFS"));
    println!(
        "  {name:<34} {lufs_text:>12}  peak {peak_db:6.1} dBFS{}  {label}",
        if clipped > 0 {
            format!(" ({clipped} clipped)")
        } else {
            String::new()
        }
    );
}

/// One biquad section (direct form I).
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    x: [f32; 2],
    y: [f32; 2],
}

impl Biquad {
    fn run(&mut self, input: f32) -> f32 {
        let out = self.b[0] * input + self.b[1] * self.x[0] + self.b[2] * self.x[1]
            - self.a[0] * self.y[0]
            - self.a[1] * self.y[1];
        self.x = [input, self.x[0]];
        self.y = [out, self.y[0]];
        out
    }
}

/// BS.1770's K-weighting at `rate`: a high shelf (+4 dB above about 1.5 kHz, the head)
/// and a high pass at about 38 Hz.
fn k_weighting(rate: f32) -> [Biquad; 2] {
    use std::f32::consts::PI;
    // The filter design of the standard's reference code (pyloudnorm, libebur128).
    let (f0, gain_db, q) = (1_681.974_5_f32, 3.999_843_8_f32, 0.707_175_25_f32);
    let k = (PI * f0 / rate).tan();
    let vh = 10.0_f32.powf(gain_db / 20.0);
    let vb = vh.powf(0.499_666_8);
    let a0 = 1.0 + k / q + k * k;
    let shelf = Biquad {
        b: [
            (vh + vb * k / q + k * k) / a0,
            2.0 * (k * k - vh) / a0,
            (vh - vb * k / q + k * k) / a0,
        ],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        x: [0.0; 2],
        y: [0.0; 2],
    };
    let (f0, q) = (38.135_47_f32, 0.500_327_04_f32);
    let k = (PI * f0 / rate).tan();
    let a0 = 1.0 + k / q + k * k;
    let high_pass = Biquad {
        b: [1.0, -2.0, 1.0],
        a: [2.0 * (k * k - 1.0) / a0, (1.0 - k / q + k * k) / a0],
        x: [0.0; 2],
        y: [0.0; 2],
    };
    [shelf, high_pass]
}

/// The integrated loudness of a stereo signal (LUFS), or `None` when it is silent.
pub(super) fn integrated_loudness(left: &[f32], right: &[f32], rate: f32) -> Option<f32> {
    let weigh = |channel: &[f32]| {
        let [mut shelf, mut high_pass] = k_weighting(rate);
        channel
            .iter()
            .map(|&s| {
                let w = high_pass.run(shelf.run(s));
                w * w
            })
            .collect::<Vec<f32>>()
    };
    let (l, r) = (weigh(left), weigh(right));
    let block = (0.4 * rate) as usize;
    let step = block / 4;
    if l.len() < block || step == 0 {
        return None;
    }
    let mut powers = Vec::new();
    let mut start = 0;
    while start + block <= l.len() {
        let window = start..start + block;
        let sum: f64 = l
            .get(window.clone())
            .unwrap_or_default()
            .iter()
            .zip(r.get(window).unwrap_or_default())
            .map(|(a, b)| f64::from(*a) + f64::from(*b))
            .sum();
        powers.push(sum / block as f64);
        start += step;
    }
    let loudness = |power: f64| -0.691 + 10.0 * power.max(1e-20).log10();
    let mean = |blocks: &[f64]| blocks.iter().sum::<f64>() / blocks.len().max(1) as f64;
    let absolute: Vec<f64> = powers
        .into_iter()
        .filter(|&p| loudness(p) > -70.0)
        .collect();
    if absolute.is_empty() {
        return None;
    }
    let relative_gate = loudness(mean(&absolute)) - 10.0;
    let gated: Vec<f64> = absolute
        .iter()
        .copied()
        .filter(|&p| loudness(p) > relative_gate)
        .collect();
    Some(loudness(mean(&gated)) as f32)
}
