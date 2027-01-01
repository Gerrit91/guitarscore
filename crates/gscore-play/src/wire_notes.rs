//! The performance's part of the wire form (see `wire`): its tracks and notes, so an
//! engine in the browser's AudioWorklet can play strings, not only MIDI.

use gscore_model::{Fade, HarmonicKind, InstrumentKind, StrokeDirection, TrackIndex, TrackSound};

use crate::curve::Curve;
use crate::performance::{
    Attack, MAX_LANES, Performance, PerformanceLane, PerformanceLevelChange, PerformanceMixChange,
    PerformanceSoundChange, PerformanceTrack, PerformanceWahChange, PlayedNote, StringKind,
    TrackEngine,
};
use crate::pitch::{PitchShape, Wave};
use crate::tempo::TempoMap;
use crate::wire::{Reader, put_u16, put_u32, put_u64};

/// Caps sized by the input, so a damaged message cannot allocate without bound.
const MAX_TRACKS: usize = 1024;
const MAX_NOTES: usize = 4_000_000;
const MAX_NAME_BYTES: usize = 4096;
/// Most sound switches one track may carry on the wire.
const MAX_SOUND_CHANGES: usize = 65_536;
/// The smallest a note can be on the wire, to check a count against what is left.
const MIN_NOTE_BYTES: usize = 43;

/// Flags of a note, one bit each.
const PALM_MUTE: u8 = 1;
const DEAD: u8 = 2;
const LET_RING: u8 = 4;
const DAMPED: u8 = 8;
const GRACE: u8 = 16;
const BRUSHED: u8 = 32;

/// Appends the tracks and notes of `performance` (its skipped-note count too).
pub(crate) fn encode_performance(out: &mut Vec<u8>, performance: &Performance) {
    put_u32(
        out,
        u32::try_from(performance.tracks.len()).unwrap_or(u32::MAX),
    );
    for track in &performance.tracks {
        put_u32(out, u32::try_from(track.track.get()).unwrap_or(u32::MAX));
        let name = track.name.as_bytes();
        let name = name
            .get(..name.len().min(MAX_NAME_BYTES))
            .unwrap_or_default();
        put_u32(out, u32::try_from(name.len()).unwrap_or(0));
        out.extend_from_slice(name);
        let sound = track.sound;
        out.extend_from_slice(&[
            sound.program,
            sound.volume,
            sound.pan,
            sound.reverb,
            sound.chorus,
            u8::from(sound.percussion),
            match track.kind {
                InstrumentKind::Strings => 0,
                InstrumentKind::Drums => 1,
                InstrumentKind::Other => 2,
            },
            engine_code(track.engine),
            u8::try_from(track.strings.len()).unwrap_or(0),
        ]);
        out.extend(track.strings.iter().take(usize::from(u8::MAX)));
        // Its sounds: one lane for each the song switches to.
        put_u32(out, u32::try_from(track.lanes.len()).unwrap_or(u32::MAX));
        for lane in &track.lanes {
            put_u32(out, u32::try_from(lane.id).unwrap_or(u32::MAX));
            put_u32(out, u32::try_from(lane.sound_index).unwrap_or(u32::MAX));
            let sound = lane.sound;
            out.extend_from_slice(&[
                engine_code(lane.engine),
                sound.program,
                sound.volume,
                sound.pan,
                sound.reverb,
                sound.chorus,
                u8::from(sound.percussion),
            ]);
        }
        put_u32(out, u32::try_from(track.initial_lane).unwrap_or(0));
        // The sounds it switches to.
        put_u32(
            out,
            u32::try_from(track.sound_changes.len()).unwrap_or(u32::MAX),
        );
        for change in &track.sound_changes {
            put_u64(out, change.tick);
            put_u32(out, u32::try_from(change.lane).unwrap_or(u32::MAX));
            let sound = change.sound;
            out.extend_from_slice(&[
                sound.program,
                sound.volume,
                sound.pan,
                sound.reverb,
                sound.chorus,
                u8::from(sound.percussion),
            ]);
        }
        // Where its volume and pan change.
        let count = u32::try_from(track.mix_changes.len()).unwrap_or(u32::MAX);
        put_u32(out, count);
        for change in &track.mix_changes {
            put_u64(out, change.tick);
            out.extend_from_slice(&[change.volume, change.pan]);
        }
        // Where its dynamics change its level.
        let count = u32::try_from(track.level_changes.len()).unwrap_or(u32::MAX);
        put_u32(out, count);
        for change in &track.level_changes {
            put_u64(out, change.tick);
            out.push(change.level);
        }
        // Its wah signs.
        let count = u32::try_from(track.wah_changes.len()).unwrap_or(u32::MAX);
        put_u32(out, count);
        for change in &track.wah_changes {
            put_u64(out, change.tick);
            out.push(u8::from(change.wah == gscore_model::Wah::Open));
        }
    }
    put_u64(
        out,
        u64::try_from(performance.skipped_notes).unwrap_or(u64::MAX),
    );
    out.push(u8::from(performance.soloed));
    put_u32(
        out,
        u32::try_from(performance.notes.len()).unwrap_or(u32::MAX),
    );
    for note in &performance.notes {
        encode_note(out, note);
    }
}

/// Reads what [`encode_performance`] wrote; `tempo` and `end` come from the sequence.
pub(crate) fn decode_performance(
    reader: &mut Reader<'_>,
    tempo: &TempoMap,
    end: u64,
) -> Result<Performance, String> {
    let damaged = |what: &str| format!("the playback sequence is damaged ({what})");
    let track_count = reader.u32()? as usize;
    if track_count > MAX_TRACKS || track_count > reader.remaining() {
        return Err(damaged("too many tracks"));
    }
    let mut tracks = Vec::with_capacity(track_count);
    for _ in 0..track_count {
        let track = TrackIndex::new(reader.u32()? as usize);
        let name_length = reader.u32()? as usize;
        if name_length > MAX_NAME_BYTES {
            return Err(damaged("track name"));
        }
        let name = String::from_utf8_lossy(reader.take(name_length)?).into_owned();
        let sound = TrackSound {
            program: reader.u8()?,
            volume: reader.u8()?,
            pan: reader.u8()?,
            reverb: reader.u8()?,
            chorus: reader.u8()?,
            percussion: reader.u8()? != 0,
        };
        let kind = match reader.u8()? {
            0 => InstrumentKind::Strings,
            1 => InstrumentKind::Drums,
            2 => InstrumentKind::Other,
            _ => return Err(damaged("instrument")),
        };
        let engine = engine_from(reader.u8()?).ok_or_else(|| damaged("engine"))?;
        let string_count = usize::from(reader.u8()?);
        let strings = reader.take(string_count)?.to_vec();
        let lane_count = reader.u32()? as usize;
        if lane_count > MAX_LANES || lane_count > reader.remaining() / 15 {
            return Err(damaged("lanes"));
        }
        let mut lanes = Vec::with_capacity(lane_count);
        for _ in 0..lane_count {
            let id = reader.u32()? as usize;
            let sound_index = reader.u32()? as usize;
            let [engine, program, volume, pan, reverb, chorus, percussion] = [(); 7]
                .map(|()| reader.u8())
                .into_iter()
                .collect::<Result<Vec<u8>, String>>()?
                .try_into()
                .map_err(|_| damaged("a lane"))?;
            lanes.push(PerformanceLane {
                id,
                sound_index,
                engine: engine_from(engine).ok_or_else(|| damaged("a lane's engine"))?,
                sound: TrackSound {
                    program,
                    volume,
                    pan,
                    reverb,
                    chorus,
                    percussion: percussion != 0,
                },
            });
        }
        if lanes.is_empty() {
            lanes.push(PerformanceLane {
                id: track.get(),
                sound_index: 0,
                engine,
                sound,
            });
        }
        let initial_lane = reader.u32()? as usize;
        let change_count = reader.u32()? as usize;
        if change_count > MAX_SOUND_CHANGES || change_count > reader.remaining() / 18 {
            return Err(damaged("sound changes"));
        }
        let mut sound_changes = Vec::with_capacity(change_count);
        for _ in 0..change_count {
            let tick = reader.u64()?;
            let lane = reader.u32()? as usize;
            let sound = TrackSound {
                program: reader.u8()?,
                volume: reader.u8()?,
                pan: reader.u8()?,
                reverb: reader.u8()?,
                chorus: reader.u8()?,
                percussion: reader.u8()? != 0,
            };
            sound_changes.push(PerformanceSoundChange { tick, lane, sound });
        }
        let mix_count = reader.u32()? as usize;
        if mix_count > reader.remaining() / 10 {
            return Err(damaged("volume and pan changes"));
        }
        let mut mix_changes = Vec::with_capacity(mix_count);
        for _ in 0..mix_count {
            mix_changes.push(PerformanceMixChange {
                tick: reader.u64()?,
                volume: reader.u8()?,
                pan: reader.u8()?,
            });
        }
        let level_count = reader.u32()? as usize;
        if level_count > reader.remaining() / 9 {
            return Err(damaged("dynamics"));
        }
        let mut level_changes = Vec::with_capacity(level_count);
        for _ in 0..level_count {
            level_changes.push(PerformanceLevelChange {
                tick: reader.u64()?,
                level: reader.u8()?,
            });
        }
        let wah_count = reader.u32()? as usize;
        if wah_count > reader.remaining() / 9 {
            return Err(damaged("wah signs"));
        }
        let mut wah_changes = Vec::with_capacity(wah_count);
        for _ in 0..wah_count {
            wah_changes.push(PerformanceWahChange {
                tick: reader.u64()?,
                wah: if reader.u8()? != 0 {
                    gscore_model::Wah::Open
                } else {
                    gscore_model::Wah::Closed
                },
            });
        }
        tracks.push(PerformanceTrack {
            track,
            name,
            sound,
            kind,
            strings,
            engine,
            lanes,
            initial_lane,
            sound_changes,
            mix_changes,
            level_changes,
            wah_changes,
        });
    }
    let skipped_notes = usize::try_from(reader.u64()?).unwrap_or(usize::MAX);
    let soloed = reader.u8()? != 0;
    let note_count = reader.u32()? as usize;
    if note_count > MAX_NOTES || note_count > reader.remaining() / MIN_NOTE_BYTES {
        return Err(damaged("too many notes"));
    }
    let mut notes = Vec::with_capacity(note_count);
    for _ in 0..note_count {
        let note = decode_note(reader)?;
        if note.track >= tracks.len() {
            return Err(damaged("a note's track"));
        }
        notes.push(note);
    }
    let mut performance = Performance {
        places: Vec::new(),
        soloed,
        silent: Vec::new(),
        tracks,
        notes,
        tempo: tempo.clone(),
        measures: Vec::new(),
        end,
        skipped_notes,
        by_start: Vec::new(),
        engine_notes: Vec::new(),
    };
    performance.index_by_start();
    performance.index_engine_notes();
    Ok(performance)
}

const ENGINES: [TrackEngine; 7] = [
    TrackEngine::SoundFont,
    TrackEngine::Modelled(StringKind::Nylon),
    TrackEngine::Modelled(StringKind::Steel),
    TrackEngine::Modelled(StringKind::Electric),
    TrackEngine::Modelled(StringKind::Bass),
    // A browser has no MIDI ports; it plays such a track with the SoundFont synth.
    TrackEngine::MidiOut,
    // A browser has no plugins either: the SoundFont synth plays it.
    TrackEngine::Plugin,
];

fn engine_code(engine: TrackEngine) -> u8 {
    ENGINES
        .iter()
        .position(|&known| known == engine)
        .and_then(|index| u8::try_from(index).ok())
        .unwrap_or(0)
}

fn engine_from(code: u8) -> Option<TrackEngine> {
    ENGINES.get(usize::from(code)).copied()
}

fn encode_note(out: &mut Vec<u8>, note: &PlayedNote) {
    put_u32(out, u32::try_from(note.track).unwrap_or(u32::MAX));
    put_u32(out, u32::try_from(note.lane).unwrap_or(u32::MAX));
    out.extend_from_slice(&[
        note.string,
        u8::from(note.fret.is_some()),
        note.fret.unwrap_or(0),
        note.key,
        note.velocity,
    ]);
    put_u64(out, note.start);
    put_u64(out, note.end);
    put_u64(out, note.written_end);
    put_u64(out, note.onset);
    let flags = [
        (note.palm_mute, PALM_MUTE),
        (note.dead, DEAD),
        (note.let_ring, LET_RING),
        (note.damped, DAMPED),
        (note.grace, GRACE),
        (note.brushed, BRUSHED),
    ]
    .iter()
    .filter(|(set, _)| *set)
    .fold(0, |flags, (_, bit)| flags | bit);
    out.extend_from_slice(&[
        attack_code(note.attack),
        match note.stroke {
            None => 0,
            Some(StrokeDirection::Up) => 1,
            Some(StrokeDirection::Down) => 2,
        },
        flags,
        harmonic_code(note.harmonic),
        match note.fade {
            None => 0,
            Some(Fade::In) => 1,
            Some(Fade::Out) => 2,
            Some(Fade::Swell) => 3,
        },
    ]);
    match note.pitch {
        None => out.push(0),
        Some(shape) => {
            out.push(1);
            encode_shape(out, &shape);
        }
    }
}

fn decode_note(reader: &mut Reader<'_>) -> Result<PlayedNote, String> {
    let bad = |what: &str| format!("the playback sequence is damaged (a note's {what})");
    let track = reader.u32()? as usize;
    let lane = reader.u32()? as usize;
    let string = reader.u8()?;
    let has_fret = reader.u8()? != 0;
    let fret = reader.u8()?;
    let key = reader.u8()?;
    let velocity = reader.u8()?;
    let start = reader.u64()?;
    let end = reader.u64()?;
    let written_end = reader.u64()?;
    let onset = reader.u64()?;
    let attack = attack_from(reader.u8()?).ok_or_else(|| bad("attack"))?;
    let stroke = match reader.u8()? {
        0 => None,
        1 => Some(StrokeDirection::Up),
        2 => Some(StrokeDirection::Down),
        _ => return Err(bad("stroke")),
    };
    let flags = reader.u8()?;
    let harmonic = harmonic_from(reader.u8()?).ok_or_else(|| bad("harmonic"))?;
    let fade = match reader.u8()? {
        0 => None,
        1 => Some(Fade::In),
        2 => Some(Fade::Out),
        3 => Some(Fade::Swell),
        _ => return Err(bad("fade")),
    };
    let pitch = match reader.u8()? {
        0 => None,
        1 => Some(decode_shape(reader)?),
        _ => return Err(bad("pitch")),
    };
    Ok(PlayedNote {
        track,
        lane,
        string,
        fret: has_fret.then_some(fret),
        key,
        velocity,
        start,
        end,
        written_end,
        onset,
        attack,
        stroke,
        palm_mute: flags & PALM_MUTE != 0,
        dead: flags & DEAD != 0,
        harmonic,
        let_ring: flags & LET_RING != 0,
        damped: flags & DAMPED != 0,
        grace: flags & GRACE != 0,
        brushed: flags & BRUSHED != 0,
        pitch,
        fade,
    })
}

const ATTACKS: [Attack; 7] = [
    Attack::Picked,
    Attack::Legato,
    Attack::LeftHandTap,
    Attack::Tapped,
    Attack::Slapped,
    Attack::Popped,
    Attack::Scrape,
];

fn attack_code(attack: Attack) -> u8 {
    ATTACKS
        .iter()
        .position(|&known| known == attack)
        .and_then(|index| u8::try_from(index).ok())
        .unwrap_or(0)
}

fn attack_from(code: u8) -> Option<Attack> {
    ATTACKS.get(usize::from(code)).copied()
}

const HARMONICS: [HarmonicKind; 5] = [
    HarmonicKind::Natural,
    HarmonicKind::Artificial,
    HarmonicKind::Tapped,
    HarmonicKind::Pinch,
    HarmonicKind::Semi,
];

/// 0 for none, then 1 more than the kind's place in [`HARMONICS`].
fn harmonic_code(harmonic: Option<HarmonicKind>) -> u8 {
    harmonic
        .and_then(|kind| HARMONICS.iter().position(|&known| known == kind))
        .and_then(|index| u8::try_from(index.saturating_add(1)).ok())
        .unwrap_or(0)
}

fn harmonic_from(code: u8) -> Option<Option<HarmonicKind>> {
    match code.checked_sub(1) {
        None => Some(None),
        Some(index) => HARMONICS.get(usize::from(index)).copied().map(Some),
    }
}

fn encode_shape(out: &mut Vec<u8>, shape: &PitchShape) {
    put_u32(out, shape.start.cast_unsigned());
    put_u32(out, shape.target.cast_unsigned());
    put_u64(out, shape.ramp);
    put_u64(out, shape.hold);
    put_u64(out, shape.length);
    put_u64(out, shape.over);
    match shape.vibrato {
        None => out.push(0),
        Some(wave) => {
            out.push(1);
            put_u16(out, wave.depth_cents);
            put_u64(out, wave.period);
            put_u64(out, wave.length);
            put_u64(out, wave.from);
            put_u64(out, wave.until);
        }
    }
    for curve in [shape.bend, shape.whammy] {
        match curve {
            None => out.push(0),
            Some(curve) => {
                let points = curve.points();
                out.push(u8::try_from(points.len()).unwrap_or(0));
                for &(position, value) in points {
                    out.push(position);
                    out.push(value.cast_unsigned());
                }
            }
        }
    }
}

fn decode_shape(reader: &mut Reader<'_>) -> Result<PitchShape, String> {
    let start = reader.u32()?.cast_signed();
    let target = reader.u32()?.cast_signed();
    let ramp = reader.u64()?;
    let hold = reader.u64()?;
    let length = reader.u64()?;
    let over = reader.u64()?;
    let vibrato = match reader.u8()? {
        0 => None,
        1 => Some(Wave {
            depth_cents: reader.u16()?,
            period: reader.u64()?,
            length: reader.u64()?,
            from: reader.u64()?,
            until: reader.u64()?,
        }),
        _ => return Err("the playback sequence is damaged (a vibrato)".to_owned()),
    };
    let mut curves = [None, None];
    for slot in &mut curves {
        let count = usize::from(reader.u8()?);
        let bytes = reader.take(count.saturating_mul(2))?;
        *slot = Curve::from_fine(
            bytes
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[position, value]| (position, value.cast_signed())),
        );
    }
    let [bend, whammy] = curves;
    Ok(PitchShape {
        start,
        over,
        target,
        ramp,
        hold,
        vibrato,
        bend,
        whammy,
        length,
    })
}
