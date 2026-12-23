//! Writing a sequence as a WAV file: the song rendered offline with a SoundFont, without an
//! audio device. Samples are written as 16-bit stereo PCM at 44.1 kHz.

use std::io::Write;
use std::ops::ControlFlow;

use gscore_guitar::{ChainSpec, StringModel};

use crate::chains::{ChainKnobs, prepare_chain};
use gscore_play::{PlayError, Sequence, StringKind};

use crate::synth::{BLOCK, SoundBank, SynthEngine};

/// The sample rate WAV export uses.
pub const WAV_SAMPLE_RATE: u32 = 44_100;
/// How long notes may ring out after the sequence's end.
const TAIL_SECONDS: u64 = 2;

/// How many blocks are rendered between two looks at [`RenderStep`]'s watcher: about a
/// tenth of a second of sound.
const WATCH_BLOCKS: u64 = 64;

/// How many bytes of samples are gathered before they are written.
const WRITE_BYTES: usize = 1 << 16;

/// What an offline render is doing, told to its watcher, which may stop it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderStep {
    /// So many frames of all of them are rendered.
    Rendering {
        /// Frames rendered.
        done: u64,
        /// Frames in all.
        total: u64,
    },
    /// Everything is rendered and is encoded now, which cannot say how far it is.
    Encoding,
}

/// Is told each [`RenderStep`]; breaking ends the render with [`PlayError::Cancelled`].
pub type Watch<'a> = &'a mut dyn FnMut(RenderStep) -> ControlFlow<()>;

/// What `write_wav` wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WavInfo {
    /// The sample rate.
    pub sample_rate: u32,
    /// Frames (samples per channel).
    pub frames: u64,
}

/// Renders `sequence` with `bank` and writes it as a WAV file to `writer`. The file ends a
/// little after the last note, so releases are not cut off.
pub fn write_wav(
    writer: impl Write,
    sequence: &Sequence,
    bank: &SoundBank,
) -> Result<WavInfo, PlayError> {
    write_wav_at(writer, sequence, bank, WAV_SAMPLE_RATE)
}

/// Like [`write_wav`] at a chosen sample rate.
pub fn write_wav_at(
    writer: impl Write,
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
) -> Result<WavInfo, PlayError> {
    write_wav_with(
        writer,
        sequence,
        bank,
        sample_rate,
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &BusChoices::default(),
    )
}

/// An effect chain to render with: the track (its index in the song), its blocks and their
/// knobs.
pub type ChainChoice = (usize, ChainSpec, ChainKnobs);

/// One part of a drum track's chain to render with: the track, the part, its mixing level
/// (0-127, 127 unity), its pan (0 left, 64 centre, 127 right), its room send (0-127), its
/// blocks and their knobs.
pub type PartChoice = (usize, usize, u8, u8, u8, ChainSpec, ChainKnobs);

/// One drum kit's room to render with: the track, the room's chain and knobs, and the
/// kit's own send into it (0-127).
pub type RoomChoice = (usize, ChainSpec, ChainKnobs, u8);

/// A mixer bus to render with: its chain, its knob values and its level.
#[derive(Debug, Clone)]
pub struct BusChoice {
    pub spec: ChainSpec,
    pub knobs: ChainKnobs,
    /// 0-127, 127 unity.
    pub level: u8,
    pub muted: bool,
}

/// A plugin instrument playing the song's track, rendered offline in an export.
#[derive(Clone)]
pub struct InstrumentChoice {
    pub track: usize,
    pub source: std::sync::Arc<dyn crate::InstrumentSource>,
}

impl std::fmt::Debug for InstrumentChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InstrumentChoice")
            .field("track", &self.track)
            .field("key", &self.source.key())
            .finish()
    }
}

/// The mixer's buses, and each track's send into the compressor bus, to render with.
#[derive(Debug, Clone, Default)]
pub struct BusChoices {
    /// The reverb bus (an all-wet chain; the tracks' Reverb knobs are its sends).
    pub reverb: Option<BusChoice>,
    /// The compressor bus (usually a compressor driven hard, blended in under the dry
    /// tracks); each track's Comp send feeds it.
    pub compressor: Option<BusChoice>,
    /// The chorus bus: the tracks' Chorus values are its sends (they come with the
    /// sequence, so no list of sends is needed).
    pub chorus: Option<BusChoice>,
    /// The master's chain, after the tracks and buses.
    pub master: Option<BusChoice>,
    /// Each track's Comp send (its song index, 0-127).
    pub comp_sends: Vec<(usize, u8)>,
    /// The song's loudness gain (dB, 0: none), before the master's chain: what playback
    /// applies so every song plays about as loud (Settings › Audio I/O).
    pub loudness_db: f32,
    /// The tracks a plugin instrument plays (M24; the others keep their engine).
    pub instruments: Vec<InstrumentChoice>,
}

impl BusChoices {
    /// The buses' choices in [`crate::Bus::ALL`]'s order.
    fn in_order(&self) -> [Option<&BusChoice>; 3] {
        [&self.reverb, &self.compressor, &self.chorus].map(Option::as_ref)
    }
}

/// What a stem leaves in its file: the tracks' own sound, or only the mixer's buses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StemPart {
    /// The tracks' own sound (their chains, faders and pans); the caller passes the buses
    /// it wants with it (none for a plain track stem, all for the whole mix).
    Tracks,
    /// Only the buses' returns (the tracks' sends through them), without the dry tracks: a
    /// bus stem. The caller passes one bus's chain (and no master chain).
    Buses,
}

/// Like [`write_wav_with`], with the modelled strings of each listed kind sounding as its
/// model (the others keep their presets), each listed track with its own model, each listed
/// track through its effect chain (the others have none), each listed track's input trim
/// (in dB, before its chain), and the mixer's buses.
#[allow(clippy::too_many_arguments)]
pub fn write_wav_with(
    writer: impl Write,
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    models: &[(StringKind, StringModel)],
    track_models: &[(usize, StringModel)],
    chains: &[ChainChoice],
    trims: &[(usize, f32)],
    rooms: &[RoomChoice],
    parts: &[PartChoice],
    buses: &BusChoices,
) -> Result<WavInfo, PlayError> {
    write_wav_part_with(
        writer,
        sequence,
        bank,
        sample_rate,
        models,
        track_models,
        chains,
        trims,
        rooms,
        parts,
        buses,
        StemPart::Tracks,
    )
}

/// [`write_wav_with`] for a stem: `part` says whether the tracks' own sound is written
/// ([`StemPart::Tracks`], as the whole mix) or only the buses' returns
/// ([`StemPart::Buses`], a bus stem). Everything else is as there.
#[allow(clippy::too_many_arguments)]
pub fn write_wav_part_with(
    mut writer: impl Write,
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    models: &[(StringKind, StringModel)],
    track_models: &[(usize, StringModel)],
    chains: &[ChainChoice],
    trims: &[(usize, f32)],
    rooms: &[RoomChoice],
    parts: &[PartChoice],
    buses: &BusChoices,
    part: StemPart,
) -> Result<WavInfo, PlayError> {
    let choices = crate::loudness::RenderChoices {
        models,
        track_models,
        chains,
        trims,
        rooms,
        parts,
        buses,
    };
    write_wav_watched(
        &mut writer,
        sequence,
        bank,
        sample_rate,
        &choices,
        part,
        &mut |_| ControlFlow::Continue(()),
    )
}

/// [`write_wav_part_with`], telling `watch` how far it is.
///
/// Not generic over the writer: generic code is compiled in the calling crate, which a
/// debug build does not optimize, and this handles every sample of the song.
pub(crate) fn write_wav_watched(
    writer: &mut dyn Write,
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &crate::loudness::RenderChoices<'_>,
    part: StemPart,
    watch: Watch<'_>,
) -> Result<WavInfo, PlayError> {
    let mut file = WavFile::start(writer, frames_for(sequence, sample_rate)?, sample_rate)?;
    let written = render_part_with(
        sequence,
        bank,
        sample_rate,
        choices,
        part,
        Cores::Spare,
        watch,
        &mut |l, r| file.put(l, r),
    )?;
    file.finish()?;
    Ok(WavInfo {
        sample_rate,
        frames: written,
    })
}

/// Writes several bus stems ([`StemPart::Buses`]) of `sequence` as WAV files, one to each of
/// `writers` with the choices at its place. The choices differ only in their buses, so the
/// tracks need computing only once for all of them (where the render can be spread over
/// cores; otherwise the stems are rendered one after another). `watch` is told how far all
/// of them are together.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_wav_bus_stems(
    writers: &mut [&mut dyn Write],
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &[crate::loudness::RenderChoices<'_>],
    watch: Watch<'_>,
) -> Result<(), PlayError> {
    let frames = frames_for(sequence, sample_rate)?;
    let cores = choices.first().and_then(|first| spread(sequence, first));
    let Some(cores) = cores else {
        let stems = writers.len() as u64;
        for (index, (writer, choices)) in writers.iter_mut().zip(choices).enumerate() {
            write_wav_watched(
                *writer,
                sequence,
                bank,
                sample_rate,
                choices,
                StemPart::Buses,
                &mut |step| match step {
                    RenderStep::Rendering { done, total } => watch(RenderStep::Rendering {
                        done: total.saturating_mul(index as u64).saturating_add(done),
                        total: total.saturating_mul(stems),
                    }),
                    RenderStep::Encoding => watch(step),
                },
            )?;
        }
        return Ok(());
    };
    let mut files = writers
        .iter_mut()
        .map(|writer| WavFile::start(*writer, frames, sample_rate))
        .collect::<Result<Vec<_>, _>>()?;
    render_spread(
        &std::sync::Arc::new(sequence.clone()),
        bank,
        sample_rate,
        choices,
        StemPart::Buses,
        cores,
        watch,
        &mut |file, l, r| files.get_mut(file).map_or(Ok(()), |file| file.put(l, r)),
    )?;
    files.into_iter().try_for_each(WavFile::finish)
}

/// A WAV file being written: its samples gathered into larger writes.
struct WavFile<'a> {
    writer: &'a mut dyn Write,
    bytes: Vec<u8>,
}

impl<'a> WavFile<'a> {
    /// Writes the header of a file of `frames` frames.
    fn start(writer: &'a mut dyn Write, frames: u64, sample_rate: u32) -> Result<Self, PlayError> {
        let data_bytes = frames
            .checked_mul(4)
            .and_then(|bytes| u32::try_from(bytes).ok())
            .ok_or_else(|| PlayError::Device("the song is too long for a WAV file".to_owned()))?;
        write_header(writer, sample_rate, data_bytes)?;
        Ok(WavFile {
            writer,
            bytes: Vec::with_capacity(WRITE_BYTES.saturating_add(4)),
        })
    }

    fn put(&mut self, left: f32, right: f32) -> Result<(), PlayError> {
        self.bytes.extend_from_slice(&sample(left).to_le_bytes());
        self.bytes.extend_from_slice(&sample(right).to_le_bytes());
        if self.bytes.len() >= WRITE_BYTES {
            self.writer.write_all(&self.bytes).map_err(cannot_write)?;
            self.bytes.clear();
        }
        Ok(())
    }

    fn finish(self) -> Result<(), PlayError> {
        self.writer
            .write_all(&self.bytes)
            .and_then(|()| self.writer.flush())
            .map_err(cannot_write)
    }
}

fn cannot_write(error: std::io::Error) -> PlayError {
    PlayError::Device(format!("cannot write the WAV file: {error}"))
}

/// The cores a render may use.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cores {
    /// Only the calling thread's (a measurement in the background).
    One,
    /// Every core but the few left to the window and playback (a file someone waits for).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Spare,
}

/// The strips an engine computes, by their places in the sequence.
#[derive(Debug, Clone, Copy)]
enum Strips<'a> {
    /// All of them, and everything after them.
    All,
    /// None: it adds up those of other engines, with everything after them.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Elsewhere,
    /// Those at `places`, without the buses and the master. `sends` are the buses the other
    /// engines run ([`crate::Bus::ALL`]'s order).
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    Share {
        places: &'a [usize],
        sends: [bool; 3],
    },
}

impl Strips<'_> {
    fn is_share(self) -> bool {
        matches!(self, Strips::Share { .. })
    }

    /// Whether they need the chain, room or parts of `key`: a track of the song, or the key
    /// of one of its lanes (a sound the track switches to).
    fn wants(self, sequence: &Sequence, key: usize) -> bool {
        match self {
            Strips::All => true,
            Strips::Elsewhere => false,
            Strips::Share { places, .. } => places.iter().any(|&place| {
                let track = sequence.tracks.get(place);
                let lanes = sequence.performance.tracks.get(place);
                track.is_some_and(|track| track.track.get() == key)
                    || lanes.is_some_and(|track| track.lanes.iter().any(|lane| lane.id == key))
            }),
        }
    }
}

/// Whether some track sounds through a plugin (its instrument, its chain, a drum part's or
/// its kit's room).
#[cfg(not(target_arch = "wasm32"))]
fn tracks_use_plugins(choices: &crate::loudness::RenderChoices<'_>) -> bool {
    let external = |spec: &ChainSpec| {
        spec.blocks
            .iter()
            .flatten()
            .any(|block| matches!(block, gscore_guitar::BlockKind::External(_)))
    };
    !choices.buses.instruments.is_empty()
        || choices.chains.iter().any(|(_, spec, _)| external(spec))
        || choices.rooms.iter().any(|(_, spec, ..)| external(spec))
        || choices.parts.iter().any(|(.., spec, _)| external(spec))
}

/// An engine set up with `choices` for `strips`, playing `sequence` from its start, and how
/// many frames its sound is held back (plugins hand theirs back late).
fn engine_for(
    sequence: &std::sync::Arc<Sequence>,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &crate::loudness::RenderChoices<'_>,
    part: StemPart,
    strips: Strips<'_>,
) -> Result<(SynthEngine, u64), PlayError> {
    let crate::loudness::RenderChoices {
        models,
        track_models,
        chains,
        trims,
        rooms,
        parts,
        buses,
    } = *choices;
    let mut engine = SynthEngine::new(bank, sample_rate)?;
    engine.set_dry(part == StemPart::Tracks);
    let wanted = |key: usize| strips.wants(sequence, key);
    for &(kind, model) in models {
        engine.set_string_model(kind, model);
    }
    for &(track, model) in track_models {
        engine.set_track_model(track, Some(model));
    }
    // A plugin hands its track's sound back late; the mixer holds every other strip back
    // by as much. The file starts that much after the song does, so the frames the mix
    // was held back are dropped at the front (and rendered at the end instead).
    let mut held_back = 0u32;
    let mut chain_latency: Vec<(usize, u32)> = Vec::new();
    let mut instrument_latency: Vec<(usize, u32)> = Vec::new();
    for (track, spec, knobs) in chains {
        if let Some(mut chain) = prepare_chain(spec, knobs, sample_rate) {
            if !wanted(*track) {
                // Its strokes still take their turns at the recorded air, which the tracks
                // share, so every engine must know of them.
                #[cfg(not(target_arch = "wasm32"))]
                engine.set_air(*track, chain.hears_air());
                continue;
            }
            held_back = held_back.max(chain.latency());
            chain_latency.push((*track, chain.latency()));
            // Rendered faster than real time: a plugin in a host process waits for its
            // sound instead of keeping a device's pace.
            chain.set_offline(true);
            let _ = engine.set_chain(*track, Some(chain), *knobs);
        }
    }
    // A plugin instrument's sound is late as well (its host's pipeline and its own), on
    // top of its track's chain.
    for choice in buses.instruments.iter().filter(|own| wanted(own.track)) {
        let Some(instrument) = choice.source.instance(sample_rate) else {
            continue;
        };
        let mut player = crate::Player::new(instrument);
        player.set_offline(true);
        let chain = chain_latency
            .iter()
            .find(|(track, _)| *track == choice.track)
            .map_or(0, |(_, latency)| *latency);
        let late = chain.saturating_add(player.latency());
        held_back = held_back.max(late);
        instrument_latency.push((choice.track, player.latency()));
        let _ = engine.set_instrument(choice.track, Some(player));
    }
    for &(track, db) in trims {
        engine.set_trim(track, db);
    }
    // Each kit's one short shared room, and the kit's own send into it.
    for (track, spec, knobs, send) in rooms.iter().filter(|(track, ..)| wanted(*track)) {
        if let Some(chain) = prepare_chain(spec, knobs, sample_rate) {
            let _ = engine.set_track_room(*track, Some(chain));
        }
        engine.set_track_room_settings(*track, *knobs);
        engine.set_track_room_send(*track, *send);
    }
    // A drum part's plugin holds its kit (and so the mix) back as the mixer does: the
    // kit waits for its latest part, after its chain and instrument.
    let mut part_latency: Vec<(usize, u32)> = Vec::new();
    for (track, part, level, pan, room, spec, knobs) in
        parts.iter().filter(|(track, ..)| wanted(*track))
    {
        if let Some(mut chain) = prepare_chain(spec, knobs, sample_rate) {
            chain.set_offline(true);
            let late = chain.latency();
            match part_latency.iter_mut().find(|(kit, _)| kit == track) {
                Some((_, latest)) => *latest = (*latest).max(late),
                None => part_latency.push((*track, late)),
            }
            let _ = engine.set_part_chain(*track, *part, Some(chain), *knobs);
        }
        engine.set_part_level(*track, *part, *level);
        engine.set_part_pan(*track, *part, *pan);
        engine.set_part_room(*track, *part, *room);
    }
    for &(kit, late) in &part_latency {
        let own = |list: &[(usize, u32)]| {
            list.iter()
                .find(|(track, _)| *track == kit)
                .map_or(0, |(_, latency)| *latency)
        };
        held_back = held_back.max(
            own(&chain_latency)
                .saturating_add(own(&instrument_latency))
                .saturating_add(late),
        );
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Strips::Share { sends, .. } = strips {
        engine.set_buses_elsewhere(sends);
    }
    // A bus's plugin returns late: the mix waits for the latest bus too.
    let mut bus_latency = 0u32;
    for (bus, choice) in crate::Bus::ALL.into_iter().zip(buses.in_order()) {
        let Some(choice) = choice.filter(|_| !strips.is_share()) else {
            continue;
        };
        if let Some(mut chain) = prepare_chain(&choice.spec, &choice.knobs, sample_rate) {
            chain.set_offline(true);
            bus_latency = bus_latency.max(chain.latency());
            engine.set_bus(bus, Some(chain));
        }
        engine.set_bus_settings(bus, choice.knobs, choice.level, choice.muted);
    }
    // The mixer makes up a track's latency only so far: the other strips are held back
    // by at most this much, so no more is dropped (the rest is the late track's own).
    let max_compensation = u32::try_from(crate::compensation::MAX_COMPENSATION).unwrap_or(u32::MAX);
    held_back = held_back
        .min(max_compensation)
        .saturating_add(bus_latency.min(max_compensation));
    if let Some(choice) = buses.master.as_ref().filter(|_| !strips.is_share())
        && let Some(chain) = prepare_chain(&choice.spec, &choice.knobs, sample_rate)
    {
        // The master chain is after every strip: its plugin's latency holds the whole
        // mix back as well.
        held_back = held_back.saturating_add(chain.latency());
        let _ = engine.set_master_chain(Some(chain), choice.knobs);
    }
    for &(track, value) in &buses.comp_sends {
        engine.set_comp_send(track, value);
    }
    // The song's loudness gain, from the first frame on (no glide in a file).
    engine.set_loudness_gain(buses.loudness_db, false);
    engine.load(std::sync::Arc::clone(sequence));
    engine.play();
    Ok((engine, u64::from(held_back)))
}

/// Renders `sequence` offline with `choices` and hands every frame (left, right) to
/// `out`, from the song's first frame to a little after its last note. An error from
/// `out` ends the render, as `watch` can. Returns how many frames were handed over. The
/// frames are the same however many `cores` it takes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_part_with(
    sequence: &Sequence,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &crate::loudness::RenderChoices<'_>,
    part: StemPart,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] cores: Cores,
    watch: Watch<'_>,
    out: &mut dyn FnMut(f32, f32) -> Result<(), PlayError>,
) -> Result<u64, PlayError> {
    let frames = frames_for(sequence, sample_rate)?;
    let sequence = std::sync::Arc::new(sequence.clone());
    #[cfg(not(target_arch = "wasm32"))]
    if cores == Cores::Spare
        && let Some(spare) = spread(&sequence, choices)
    {
        return render_spread(
            &sequence,
            bank,
            sample_rate,
            std::slice::from_ref(choices),
            part,
            spare,
            watch,
            &mut |_, l, r| out(l, r),
        );
    }
    let (mut engine, held_back) =
        engine_for(&sequence, bank, sample_rate, choices, part, Strips::All)?;
    let mut file = Frames::new(frames, held_back);
    let mut left = [0.0_f32; BLOCK];
    let mut right = [0.0_f32; BLOCK];
    #[cfg(not(target_arch = "wasm32"))]
    let mut turn = None;
    while let Some(count) = file.next_block() {
        #[cfg(not(target_arch = "wasm32"))]
        if cores == Cores::Spare && file.blocks.is_multiple_of(WATCH_BLOCKS) {
            // Given back before the next is taken: another render may wait for it.
            drop(turn.take());
            turn = Some(crate::cores::Turn::take());
        }
        let left = left.get_mut(..count).unwrap_or_default();
        let right = right.get_mut(..count).unwrap_or_default();
        file.report(watch)?;
        engine.render(left, right);
        file.take(left, right, out)?;
    }
    Ok(file.written)
}

/// On how many cores to spread a render of `sequence`; `None` leaves it to one engine.
#[cfg(not(target_arch = "wasm32"))]
fn spread(sequence: &Sequence, choices: &crate::loudness::RenderChoices<'_>) -> Option<usize> {
    let spare = crate::cores::spare();
    // One track is one engine's work, and tracks past the mixer's strips have none.
    let tracks = (2..=crate::mixer::MAX_STRIPS).contains(&sequence.tracks.len());
    (spare > 1 && tracks && !tracks_use_plugins(choices)).then_some(spare)
}

/// [`render_part_with`] by several engines, each for some of the tracks, on `cores` cores:
/// a mix for each of `choices`, which differ only in what comes after the tracks. `out`
/// takes the frames with their mix's place. Returns how many each mix has.
#[cfg(not(target_arch = "wasm32"))]
#[allow(clippy::too_many_arguments)]
fn render_spread(
    sequence: &std::sync::Arc<Sequence>,
    bank: &SoundBank,
    sample_rate: u32,
    choices: &[crate::loudness::RenderChoices<'_>],
    part: StemPart,
    cores: usize,
    watch: Watch<'_>,
    out: &mut dyn FnMut(usize, f32, f32) -> Result<(), PlayError>,
) -> Result<u64, PlayError> {
    let Some(first) = choices.first() else {
        return Ok(0);
    };
    let frames = frames_for(sequence, sample_rate)?;
    let mut sends = [false; 3];
    let mut lasts = Vec::with_capacity(choices.len());
    let mut files = Vec::with_capacity(choices.len());
    for choices in choices {
        for (sends, bus) in sends.iter_mut().zip(choices.buses.in_order()) {
            *sends |= bus.is_some();
        }
        let (last, held_back) = engine_for(
            sequence,
            bank,
            sample_rate,
            choices,
            part,
            Strips::Elsewhere,
        )?;
        lasts.push(last);
        files.push(Frames::new(frames, held_back));
    }
    // A mix held back less than another is over sooner; its further frames are not kept.
    let total = files.iter().map(|file| file.total).max().unwrap_or(0);
    crate::synth::render_shared(
        &mut lasts,
        &|places| {
            let strips = Strips::Share { places, sends };
            engine_for(sequence, bank, sample_rate, first, part, strips).map(|(engine, _)| engine)
        },
        total,
        cores,
        &mut |mix, left, right| {
            let Some(file) = files.get_mut(mix) else {
                return Ok(());
            };
            if mix == 0 {
                file.report(watch)?;
            }
            file.take(left, right, &mut |l, r| out(mix, l, r))
        },
    )?;
    Ok(files.first().map_or(0, |file| file.written))
}

/// The frames of a render on their way into its file.
#[derive(Debug)]
struct Frames {
    /// The file's frames, and with those the mix is held back (a plugin's latency):
    /// rendered at the end, not written at the front, so the file starts with the song.
    frames: u64,
    held_back: u64,
    total: u64,
    rendered: u64,
    written: u64,
    blocks: u64,
}

impl Frames {
    fn new(frames: u64, held_back: u64) -> Self {
        Frames {
            frames,
            held_back,
            total: frames.saturating_add(held_back),
            rendered: 0,
            written: 0,
            blocks: 0,
        }
    }

    /// How many frames to render next; `None` once all are.
    fn next_block(&self) -> Option<usize> {
        let left = self.total.saturating_sub(self.rendered);
        usize::try_from(left.min(BLOCK as u64))
            .ok()
            .filter(|count| *count > 0)
    }

    /// Tells `watch` now and then how far it is.
    fn report(&self, watch: Watch<'_>) -> Result<(), PlayError> {
        let step = RenderStep::Rendering {
            done: self.rendered,
            total: self.total,
        };
        if self.blocks.is_multiple_of(WATCH_BLOCKS) && watch(step).is_break() {
            return Err(PlayError::Cancelled);
        }
        Ok(())
    }

    /// Takes the next rendered block and hands `out` what belongs into the file.
    fn take(
        &mut self,
        left: &[f32],
        right: &[f32],
        out: &mut dyn FnMut(f32, f32) -> Result<(), PlayError>,
    ) -> Result<(), PlayError> {
        self.blocks = self.blocks.saturating_add(1);
        for (&l, &r) in left.iter().zip(right) {
            if self.rendered >= self.held_back && self.written < self.frames {
                out(l, r)?;
                self.written = self.written.saturating_add(1);
            }
            self.rendered = self.rendered.saturating_add(1);
        }
        Ok(())
    }
}

/// How many frames the rendered song takes, tail included.
fn frames_for(sequence: &Sequence, sample_rate: u32) -> Result<u64, PlayError> {
    if !(16_000..=192_000).contains(&sample_rate) {
        return Err(PlayError::Device(format!(
            "sample rate {sample_rate} is not usable"
        )));
    }
    let micros = u128::from(sequence.micros());
    let body = micros
        .saturating_mul(u128::from(sample_rate))
        .checked_div(1_000_000)
        .unwrap_or(0);
    let tail = u128::from(sample_rate).saturating_mul(u128::from(TAIL_SECONDS));
    u64::try_from(body.saturating_add(tail))
        .map_err(|_| PlayError::Device("the song is too long for a WAV file".to_owned()))
}

/// The WAV (RIFF) header of 44 bytes.
fn write_header(
    writer: &mut dyn Write,
    sample_rate: u32,
    data_bytes: u32,
) -> Result<(), PlayError> {
    writer.write_all(b"RIFF").map_err(cannot_write)?;
    writer
        .write_all(&(36_u32.saturating_add(data_bytes)).to_le_bytes())
        .map_err(cannot_write)?;
    writer.write_all(b"WAVEfmt ").map_err(cannot_write)?;
    writer
        .write_all(&16_u32.to_le_bytes())
        .map_err(cannot_write)?;
    writer
        .write_all(&1_u16.to_le_bytes())
        .map_err(cannot_write)?; // PCM
    writer
        .write_all(&2_u16.to_le_bytes())
        .map_err(cannot_write)?; // stereo
    writer
        .write_all(&sample_rate.to_le_bytes())
        .map_err(cannot_write)?;
    writer
        .write_all(&sample_rate.saturating_mul(4).to_le_bytes())
        .map_err(cannot_write)?;
    writer
        .write_all(&4_u16.to_le_bytes())
        .map_err(cannot_write)?; // bytes per frame
    writer
        .write_all(&16_u16.to_le_bytes())
        .map_err(cannot_write)?; // bits per sample
    writer.write_all(b"data").map_err(cannot_write)?;
    writer
        .write_all(&data_bytes.to_le_bytes())
        .map_err(cannot_write)
}

/// A clamped sample as 16-bit PCM; NaN and infinities are silence.
fn sample(value: f32) -> i16 {
    if value.is_finite() {
        (value.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16
    } else {
        0
    }
}

#[cfg(test)]
#[path = "wav_tests.rs"]
mod tests;
