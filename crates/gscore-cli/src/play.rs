//! `midi`, `ports` and `play`: MIDI export and playback.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gscore_audio::{MidiOutPlayer, SynthPlayer, find_soundfont, midi_output_ports};
use gscore_model::{BeatIndex, BeatPosition, MeasureIndex, Song, TrackIndex, VoiceIndex};
use gscore_play::{PlayState, Player, Sequence, to_smf};

use crate::CliError;

/// How often `play` checks whether playback has finished.
const POLL: Duration = Duration::from_millis(50);
/// How long the synthesizer may take to load its SoundFont and open the device.
const LOADING: Duration = Duration::from_secs(60);
/// How long the last notes of the synthesizer ring out after the end.
const RING_OUT: Duration = Duration::from_millis(800);

/// The sequence of the 1-based `tracks` (all if empty).
fn sequence(song: &Song, tracks: &[usize]) -> Result<Sequence, CliError> {
    let selected: Option<Vec<TrackIndex>> = if tracks.is_empty() {
        None
    } else {
        Some(
            tracks
                .iter()
                .map(|&n| {
                    n.checked_sub(1)
                        .filter(|&i| i < song.track_count())
                        .map(TrackIndex::new)
                        .ok_or_else(|| {
                            CliError::Usage(format!(
                                "track {n} does not exist (the song has {})\n",
                                song.track_count()
                            ))
                        })
                })
                .collect::<Result<_, _>>()?,
        )
    };
    Sequence::new(song, selected.as_deref()).map_err(|e| CliError::Failed(e.to_string()))
}

/// Writes `input` as a Standard MIDI File to `output`.
pub(crate) fn export(input: &Path, output: &Path, tracks: &[usize]) -> Result<String, CliError> {
    if !output
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("mid") || ext.eq_ignore_ascii_case("midi"))
    {
        return Err(CliError::Usage(format!(
            "{} must end in .mid\n",
            output.display()
        )));
    }
    let song = crate::input::read_song(input)?.song;
    let sequence = sequence(&song, tracks)?;
    let file = to_smf(&sequence, &song).map_err(|e| CliError::Failed(e.to_string()))?;
    std::fs::write(output, file.bytes)
        .map_err(|e| CliError::Failed(format!("cannot write {}: {e}", output.display())))?;
    let mut out = format!(
        "Wrote {} ({} track(s), {} measure(s) played).\n",
        output.display(),
        sequence.tracks.len(),
        sequence.measures.len()
    );
    if sequence.skipped_notes > 0 {
        out.push_str(&format!(
            "{} note(s) left out: their pitch is invalid (see `gscore-cli info`).\n",
            sequence.skipped_notes
        ));
    }
    if file.lost_bends > 0 {
        out.push_str(&format!(
            "{} bend(s) or slide(s) left out: every MIDI channel was in use.\n",
            file.lost_bends
        ));
    }
    Ok(out)
}

/// Writes `input` as an audio file to `output`, in the format its extension names (WAV,
/// FLAC, MP3, Ogg Vorbis, M4A).
pub(crate) fn export_wav(
    input: &Path,
    output: &Path,
    tracks: &[usize],
    soundfont: Option<PathBuf>,
    modelled: bool,
) -> Result<String, CliError> {
    let format = output
        .extension()
        .and_then(|ext| ext.to_str())
        .and_then(gscore_audio::AudioFileFormat::from_extension)
        .ok_or_else(|| {
            CliError::Usage(format!(
                "{} must end in .wav, .flac, .mp3, .ogg or .m4a\n",
                output.display()
            ))
        })?;
    let soundfont = soundfont.or_else(find_soundfont).ok_or_else(|| {
        CliError::Failed(
            "no SoundFont found; pass --soundfont <file.sf2> or set GSCORE_SOUNDFONT\n".to_owned(),
        )
    })?;
    let song = crate::input::read_song(input)?.song;
    let mut sequence = sequence(&song, tracks)?;
    if modelled {
        sequence = sequence.with_modelled_guitars();
    }
    let bank =
        gscore_audio::SoundBank::open(&soundfont).map_err(|e| CliError::Failed(e.to_string()))?;
    let file = std::fs::File::create(output)
        .map_err(|e| CliError::Failed(format!("cannot write {}: {e}", output.display())))?;
    let mut writer = std::io::BufWriter::new(file);
    let buses = gscore_audio::BusChoices::default();
    let choices = gscore_audio::RenderChoices {
        models: &[],
        track_models: &[],
        chains: &[],
        trims: &[],
        rooms: &[],
        kits: &[],
        parts: &[],
        buses: &buses,
    };
    let info = gscore_audio::write_audio_file(
        format,
        &mut writer,
        &sequence,
        &bank,
        gscore_audio::WAV_SAMPLE_RATE,
        &choices,
        gscore_audio::StemPart::Tracks,
        &mut |_| std::ops::ControlFlow::Continue(()),
    )
    .map_err(|e| CliError::Failed(e.to_string()))?;
    let seconds = info.frames / u64::from(info.sample_rate.max(1));
    let mut out = format!(
        "Wrote {} ({}:{:02} from {} track(s), {} measure(s) played).\n",
        output.display(),
        seconds / 60,
        seconds % 60,
        sequence.tracks.len(),
        sequence.measures.len()
    );
    if sequence.skipped_notes > 0 {
        out.push_str(&format!(
            "{} note(s) left out: their pitch is invalid (see `gscore-cli info`).\n",
            sequence.skipped_notes
        ));
    }
    Ok(out)
}

/// How stems are written, as in the app's window for them.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct StemOptions {
    /// The stems' sample rate: 44100, 48000, 88200 or 96000
    #[arg(long, value_name = "HZ", default_value_t = gscore_audio::WAV_SAMPLE_RATE, requires = "stems", conflicts_with = "output")]
    sample_rate: u32,
    /// The stems' bits per sample: 16, 24 or 32 (floating point)
    #[arg(
        long,
        value_name = "BITS",
        default_value_t = 16,
        requires = "stems",
        conflicts_with = "output"
    )]
    bit_depth: u16,
    /// Write the stems with one channel; the tracks' pan is left out
    #[arg(long, requires = "stems", conflicts_with = "output")]
    mono: bool,
    /// Leave the mixer's volume and pan out of the stems
    #[arg(long, requires = "stems", conflicts_with = "output")]
    no_mixer: bool,
    /// What the stems are called, with {song}, {track} and {number}
    #[arg(long, value_name = "PATTERN", default_value = gscore_audio::STEM_PATTERN, requires = "stems", conflicts_with = "output")]
    names: String,
}

impl StemOptions {
    fn format(&self) -> Result<gscore_audio::WavFormat, CliError> {
        if !gscore_audio::SAMPLE_RATES.contains(&self.sample_rate) {
            return Err(CliError::Usage(
                "--sample-rate must be 44100, 48000, 88200 or 96000\n".to_owned(),
            ));
        }
        let mut depths = gscore_audio::WavDepth::ALL.into_iter();
        let depth = depths.find(|depth| depth.bits() == self.bit_depth);
        let depth = depth
            .ok_or_else(|| CliError::Usage("--bit-depth must be 16, 24 or 32\n".to_owned()))?;
        Ok(gscore_audio::WavFormat {
            depth,
            mono: self.mono,
        })
    }
}

/// Writes one WAV per track of the song into `folder` (stems, for mixing elsewhere).
pub(crate) fn export_stems(
    input: &Path,
    folder: &Path,
    tracks: &[usize],
    soundfont: Option<PathBuf>,
    modelled: bool,
    options: &StemOptions,
) -> Result<String, CliError> {
    let format = options.format()?;
    let soundfont = soundfont.or_else(find_soundfont).ok_or_else(|| {
        CliError::Failed(
            "no SoundFont found; pass --soundfont <file.sf2> or set GSCORE_SOUNDFONT\n".to_owned(),
        )
    })?;
    let bank =
        gscore_audio::SoundBank::open(&soundfont).map_err(|e| CliError::Failed(e.to_string()))?;
    let song = crate::input::read_song(input)?.song;
    std::fs::create_dir_all(folder)
        .map_err(|e| CliError::Failed(format!("cannot make {}: {e}", folder.display())))?;
    let base = input
        .file_stem()
        .map_or_else(|| "stems".to_owned(), |s| s.to_string_lossy().into_owned());
    // Every track goes into its stem, as in the app: the file's own mute and solo are
    // cleared first (a soloed track would otherwise silence every other stem).
    let mut song = song;
    for track in 0..song.track_count() {
        let at = TrackIndex::new(track);
        let _ = song.set_track_mute(at, false);
        let _ = song.set_track_solo(at, false);
    }
    let names = gscore_audio::stem_names(
        &song
            .tracks()
            .map(|track| track.name().to_owned())
            .collect::<Vec<_>>(),
    );
    let (chosen, names): (Vec<usize>, Vec<String>) = names
        .iter()
        .enumerate()
        .filter(|(track, _)| tracks.is_empty() || tracks.contains(&track.saturating_add(1)))
        .map(|(track, name)| {
            let name = gscore_audio::StemName {
                song: &base,
                track: name,
                number: track.saturating_add(1),
            };
            (track, name.with(&options.names))
        })
        .unzip();
    let names = gscore_audio::distinct_file_names(&names);
    let (volume, pan) = (
        options.no_mixer.then_some(127),
        (options.no_mixer || options.mono).then_some(64),
    );
    gscore_audio::side_by_side(chosen.len(), |index| {
        let (Some(&track), Some(name)) = (chosen.get(index), names.get(index)) else {
            return Ok(());
        };
        // One track alone, as the mix plays it (its fader, pan and sends).
        let mut only = song.clone();
        for other in 0..only.track_count() {
            if other != track {
                let _ = only.set_track_mute(TrackIndex::new(other), true);
            }
        }
        let mut sequence = sequence(&only, &[])?;
        if modelled {
            sequence = sequence.with_modelled_guitars();
        }
        let sequence = sequence.with_faders_at(volume, pan);
        let path = folder.join(format!("{name}.wav"));
        let file = std::fs::File::create(&path)
            .map_err(|e| CliError::Failed(format!("cannot write {}: {e}", path.display())))?;
        let mut writer = std::io::BufWriter::new(file);
        gscore_audio::write_wav_watched(
            &mut writer,
            &sequence,
            &bank,
            options.sample_rate,
            &gscore_audio::RenderChoices::plain(&gscore_audio::BusChoices::default()),
            gscore_audio::StemPart::Tracks,
            format,
            &mut |_| std::ops::ControlFlow::Continue(()),
        )
        .map_err(|e| CliError::Failed(e.to_string()))?;
        Ok(())
    })?;
    Ok(format!(
        "Wrote {} stem(s) into {}\n",
        chosen.len(),
        folder.display()
    ))
}

/// Lists native audio inputs without starting capture.
pub(crate) fn audio_inputs() -> Result<String, CliError> {
    let inputs = gscore_audio::input_devices().map_err(|e| CliError::Failed(e.to_string()))?;
    Ok(input_list(&inputs))
}

fn input_list(inputs: &[gscore_audio::InputDevice]) -> String {
    if inputs.is_empty() {
        return "No audio inputs found. Check your system's input devices.\n".to_owned();
    }
    let mut out = String::from("Audio inputs (name and ID):\n");
    for input in inputs {
        out.push_str(&format!("  {}\t{}\n", input.name, input.id));
    }
    out
}

/// Lists the MIDI output ports.
pub(crate) fn ports() -> Result<String, CliError> {
    let ports = midi_output_ports().map_err(|e| CliError::Failed(e.to_string()))?;
    if ports.is_empty() {
        return Ok(
            "No MIDI output ports. Start a synthesizer, for example:\n  fluidsynth -a pipewire -m alsa_seq <soundfont.sf2>\n"
                .to_owned(),
        );
    }
    let mut out = String::from("MIDI output ports:\n");
    for (number, port) in ports.iter().enumerate() {
        out.push_str(&format!("  {}: {port}\n", number.saturating_add(1)));
    }
    Ok(out)
}

/// What `play` was asked for.
#[derive(Debug)]
pub(crate) struct Options<'a> {
    /// A MIDI port (part of its name); `None` for the synthesizer.
    pub(crate) port: Option<&'a str>,
    /// The SoundFont; `None` to look for one.
    pub(crate) soundfont: Option<PathBuf>,
    /// The measure to start at, 1-based.
    pub(crate) from: usize,
    /// The tracks to play, 1-based (all if empty).
    pub(crate) tracks: &'a [usize],
    /// The tempo scale.
    pub(crate) speed: f32,
    /// Guitar and bass tracks played by the modelled strings (built-in synthesizer only).
    pub(crate) modelled: bool,
}

/// Plays `input` with the internal synth (or to a MIDI port) and returns when it has
/// finished. `--port` chooses MIDI; otherwise the SoundFont given or found is used, and
/// without one the first MIDI port.
pub(crate) fn play(input: &Path, options: &Options<'_>) -> Result<String, CliError> {
    let song = crate::input::read_song(input)?.song;
    let mut sequence = sequence(&song, options.tracks)?;
    if options.modelled {
        sequence = sequence.with_modelled_guitars();
    }
    let sequence = Arc::new(sequence);
    let start = start_tick(&song, &sequence, options.from)?;
    let title = if song.title().is_empty() {
        "the song"
    } else {
        song.title()
    };
    let failed = |e: gscore_play::PlayError| CliError::Failed(e.to_string());
    let port = options.port;
    let soundfont = match port {
        Some(_) => None,
        None => options.soundfont.clone().or_else(find_soundfont),
    };
    let speed = options.speed;
    let mut note = String::new();
    match soundfont {
        Some(soundfont) => {
            let mut player = SynthPlayer::start(&soundfont).map_err(failed)?;
            let started = Instant::now();
            while player.is_loading() && started.elapsed() < LOADING {
                std::thread::sleep(POLL);
            }
            if let Some(error) = player.error() {
                return Err(CliError::Failed(error));
            }
            eprintln!(
                "Playing {title} with {} on {} ...",
                soundfont.display(),
                player.device().unwrap_or_default()
            );
            run(&mut player, &sequence, start, speed, SynthPlayer::error)?;
            // The last notes ring out before the stream closes.
            std::thread::sleep(RING_OUT);
        }
        None => {
            let mut player = MidiOutPlayer::connect(port).map_err(failed)?;
            if port.is_none() {
                note = "No SoundFont found for the built-in synthesizer (see --soundfont), so \
                        the song went to a MIDI port.\n"
                    .to_owned();
            }
            eprintln!("Playing {title} on {} ...", player.port());
            run(&mut player, &sequence, start, speed, MidiOutPlayer::error)?;
        }
    }
    let mut out = format!("{note}Played {} measure(s).\n", sequence.measures.len());
    if sequence.degraded_pitch_bends > 0 {
        out.push_str(&format!(
            "{} bend(s) or slide(s) left out: every MIDI channel was in use.\n",
            sequence.degraded_pitch_bends
        ));
    }
    Ok(out)
}

/// The tick where measure `from` (1-based) is first played.
fn start_tick(song: &Song, sequence: &Sequence, from: usize) -> Result<u64, CliError> {
    let measure = from
        .checked_sub(1)
        .filter(|&m| m < song.measure_count())
        .ok_or_else(|| {
            CliError::Usage(format!(
                "measure {from} does not exist (the song has {})\n",
                song.measure_count()
            ))
        })?;
    let at = BeatPosition {
        staff: gscore_model::StaffIndex::new(0),
        track: TrackIndex::new(0),
        measure: MeasureIndex::new(measure),
        voice: VoiceIndex::new(0),
        beat: BeatIndex::new(0),
    };
    sequence.tick_of(song, at).ok_or_else(|| {
        CliError::Usage(format!(
            "measure {from} is never played (it lies behind a repeat ending)\n"
        ))
    })
}

/// Loads and plays `sequence` on `player`, returning when it has finished.
fn run<P: Player>(
    player: &mut P,
    sequence: &Arc<Sequence>,
    start: u64,
    speed: f32,
    error: impl Fn(&P) -> Option<String>,
) -> Result<(), CliError> {
    let failed = |e: gscore_play::PlayError| CliError::Failed(e.to_string());
    player.load(Arc::clone(sequence)).map_err(failed)?;
    player.set_tempo_scale(speed).map_err(failed)?;
    if start > 0 {
        player.seek(start).map_err(failed)?;
    }
    player.play().map_err(failed)?;

    // Wait for the player to start, then for it to finish.
    let started = Instant::now();
    while player.state() != PlayState::Playing && started.elapsed() < Duration::from_secs(2) {
        std::thread::sleep(POLL);
    }
    while player.state() == PlayState::Playing {
        std::thread::sleep(POLL);
    }
    match error(player) {
        Some(error) => Err(CliError::Failed(error)),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::input_list;
    use gscore_audio::InputDevice;

    #[test]
    fn empty_input_list_explains_what_to_check() {
        assert!(input_list(&[]).contains("No audio inputs found"));
    }

    #[test]
    fn identically_named_inputs_keep_their_ids_in_host_order() {
        let inputs = ["host:2", "host:1"].map(|id| InputDevice {
            name: "USB interface".to_owned(),
            id: id.to_owned(),
        });
        assert!(
            input_list(&inputs).ends_with("  USB interface\thost:2\n  USB interface\thost:1\n")
        );
    }
}
