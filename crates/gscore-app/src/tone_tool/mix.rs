//! `tones mix`: how loud the tracks of real songs come out with the factory defaults.
//!
//! Each track is rendered alone, as the app plays it on a fresh machine (its program's or
//! Guitar Pro sound's built-in tone, the default drum parts, room and buses), with every
//! track's volume at 0 dB, and then the whole mix. The loudness is the integrated
//! loudness of ITU-R BS.1770 (K-weighted, gated), in LUFS, so a distorted guitar that
//! holds its level is weighed against a drum kit that only peaks as a listener hears it.
//!
//! This runs only in the tool (the `tones` example); the loudness meter is
//! `gscore_audio`'s, the one the app's automatic song loudness uses.

use std::path::PathBuf;

use gscore_model::{Song, TrackIndex};
use gscore_play::Sequence;

use crate::playback::Playback;
use gscore_play::StringKind;
use gscore_sound_state::drum_preset::DrumPreset;

use super::*;

/// What `mix` was asked to do.
#[derive(Debug, Default, Args)]
pub(super) struct MixArgs {
    /// The songs to measure
    #[arg(value_name = "FILE", required = true)]
    files: Vec<PathBuf>,
    /// Only the first N seconds of each song
    #[arg(long, value_name = "N", value_parser = parse_seconds)]
    seconds: Option<f32>,
    /// Keep the songs' own track volumes instead of setting every track to 0 dB
    #[arg(long)]
    own_volumes: bool,
    /// Render only the drum tracks alone (and the whole mix)
    #[arg(long)]
    drums_only: bool,
    /// Render only the whole mix (and as the automatic song loudness plays it)
    #[arg(long)]
    mix_only: bool,
    /// Render only track N (as numbered in the output), no mix
    #[arg(long, value_name = "N", value_parser = parse_track)]
    track: Option<usize>,
    /// Also write every rendering to DIR as a WAV file, to listen to it
    #[arg(long, value_name = "DIR")]
    out: Option<PathBuf>,
    /// Play as this machine does (its settings' sounds, tones, buses and master chain)
    /// instead of a fresh machine
    #[arg(long)]
    machine: bool,
    /// Play every drum track with this built-in drum preset, or `soundfont` for the
    /// SoundFont's kits (default: what a new song plays)
    #[arg(long, value_name = "NAME")]
    drums: Option<String>,
    /// Look for --drums in this file of drum presets instead of the built-in ones
    #[arg(long, value_name = "FILE", requires = "drums")]
    drum_presets: Option<PathBuf>,
}

fn parse_seconds(text: &str) -> Result<f32, String> {
    text.parse()
        .ok()
        .filter(|s: &f32| s.is_finite() && *s > 0.0)
        .ok_or_else(|| format!("`{text}` is not a length in seconds"))
}

fn parse_track(text: &str) -> Result<usize, String> {
    text.parse()
        .ok()
        .filter(|&t: &usize| t > 0)
        .ok_or_else(|| format!("`{text}` is not a track number"))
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
    let choice = DrumChoice {
        name: args.drums.clone(),
        presets: match &args.drum_presets {
            Some(path) => {
                let text = std::fs::read_to_string(path)
                    .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
                serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?
            }
            None => DrumPreset::built_in().to_vec(),
        },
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
            if args.mix_only
                || (args.drums_only && !drums)
                || args.track.is_some_and(|only| only != track + 1)
            {
                continue;
            }
            let mut only = song.clone();
            for other in 0..only.track_count() {
                let _ = only
                    .set_track_mute(TrackIndex::new(other), other != track)
                    .map_err(|e| e.to_string())?;
            }
            let (left, right, label) = render(
                &only,
                &bank,
                machine.as_ref(),
                &choice,
                args.seconds,
                Some(track),
                &|buses| buses,
            )?;
            print_line(&format!("{:>2} {name}", track + 1), &label, &left, &right);
            if let Some(dir) = &args.out {
                write_out(dir, &format!("{:02}-{name}", track + 1), &left, &right)?;
            }
        }
        if args.track.is_some() {
            continue;
        }
        let (left, right, _) = render(
            &song,
            &bank,
            machine.as_ref(),
            &choice,
            args.seconds,
            None,
            &|buses| buses,
        )?;
        print_line("   the whole mix", "", &left, &right);
        if let Some(dir) = &args.out {
            write_out(dir, "mix", &left, &right)?;
        }
        // As the app's automatic song loudness plays it: measured without the master's
        // chain, then the gain before it.
        let (left, right, _) = render(
            &song,
            &bank,
            machine.as_ref(),
            &choice,
            args.seconds,
            None,
            &|buses| gscore_audio::BusChoices {
                master: None,
                ..buses
            },
        )?;
        let measured = gscore_audio::integrated_loudness(&left, &right, RATE)
            .map_or(crate::app::Loudness::Silent, crate::app::Loudness::Lufs);
        let gain = crate::app::loudness_gain_for(measured);
        let (left, right, _) = render(
            &song,
            &bank,
            machine.as_ref(),
            &choice,
            args.seconds,
            None,
            &|buses| gscore_audio::BusChoices {
                loudness_db: gain,
                ..buses
            },
        )?;
        print_line(
            "   the whole mix, levelled",
            &format!("song loudness gain {gain:+.1} dB"),
            &left,
            &right,
        );
        if let Some(dir) = &args.out {
            write_out(dir, "mix-levelled", &left, &right)?;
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

/// Which drum preset to play, and the presets to find it in.
struct DrumChoice {
    name: Option<String>,
    presets: Vec<DrumPreset>,
}

/// Each drum track of `song` and the preset it plays (`None`: the SoundFont's kit).
fn drum_presets(
    song: &Song,
    name: Option<&str>,
    presets: &[DrumPreset],
) -> Result<Vec<(usize, Option<DrumPreset>)>, String> {
    let named = match name {
        None | Some("soundfont") => None,
        Some(name) => Some(
            presets
                .iter()
                .find(|preset| preset.name == name)
                .ok_or_else(|| format!("there is no drum preset `{name}`"))?,
        ),
    };
    let tracks = (0..song.track_count()).filter_map(|track| {
        let sound = song.track_sound(TrackIndex::new(track))?;
        let preset = match (name, named) {
            (None, _) => gscore_play::RecordedKit::for_program(sound.program)
                .and_then(DrumPreset::default_of),
            (_, named) => named,
        };
        sound.percussion.then(|| (track, preset.cloned()))
    });
    Ok(tracks.collect())
}

/// `song` rendered as a fresh machine plays it, and what plays `track`.
fn render(
    song: &Song,
    bank: &gscore_audio::SoundBank,
    machine: Option<&Settings>,
    drums: &DrumChoice,
    seconds: Option<f32>,
    track: Option<usize>,
    buses: &dyn Fn(gscore_audio::BusChoices) -> gscore_audio::BusChoices,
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
    let presets = drum_presets(song, drums.name.as_deref(), &drums.presets)?;
    let mut rooms = BTreeMap::new();
    let mut parts = BTreeMap::new();
    let mut tones = BTreeMap::new();
    let mut kits = Vec::new();
    for (track, preset) in &presets {
        let (track, start) = (*track, preset.as_ref());
        let room = crate::playback::DrumRoomChoice {
            room: start.map_or_else(crate::chain_settings::default_drum_room, |p| p.room.clone()),
            send: start.map_or(0, |p| p.room_send),
        };
        let _ = rooms.insert((track, 0), room);
        let Some(preset) = start else { continue };
        let all = crate::chain_settings::DrumPart::ALL.into_iter();
        let _ = parts.insert(
            (track, 0),
            all.map(|part| preset.part(part)).collect::<Vec<_>>(),
        );
        let mut tone = playback.tone(track, 0, StringKind::Steel);
        tone.chain = preset.bus.clone();
        let _ = tones.insert(track, tone);
        kits.extend(preset.recorded().map(|kit| {
            let humanize = gscore_play::Humanize::default();
            let kit = Some(kit);
            (track, gscore_play::DrumPlaying { kit, humanize })
        }));
    }
    playback.set_drum_rooms(rooms);
    playback.set_track_drum_parts(parts);
    playback.set_track_tones(&tones);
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
    // Each track's own sound only, whose engine key is the track.
    let rooms = playback.export_rooms().into_iter().map(|(_, room)| room);
    let rooms: Vec<_> = rooms.collect();
    let parts = playback.export_parts().into_iter();
    let parts: Vec<_> = parts
        .filter(|((_, sound), _)| *sound == 0)
        .map(|(_, part)| part)
        .collect();
    let mut wav = Vec::new();
    gscore_audio::write_wav_with(
        &mut wav,
        &sequence,
        bank,
        RATE,
        &gscore_audio::RenderChoices {
            models: &playback.string_models(),
            track_models: &track_models,
            chains: &chains,
            trims: &trims,
            rooms: &rooms,
            kits: &kits,
            parts: &parts,
            buses: &buses(playback.export_buses()),
        },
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
    let lufs = gscore_audio::integrated_loudness(left, right, RATE);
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
