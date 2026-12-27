//! Measures, beats, notes and their effects of a TuxGuitar song.

use super::model::{Header, MeasureInfo};
use super::*;

pub(super) fn measure(
    source: &TgMeasure,
    number: usize,
    track: usize,
    header: Option<&Header>,
    info: Option<&MeasureInfo>,
) -> Measure {
    let mut measure = Measure {
        number: info.map_or(number.saturating_add(1), |info| info.number),
        start: info.map_or(DURATION_QUARTER_TIME, |info| info.start),
        track_index: track,
        header_index: number,
        has_clef: true,
        ..Default::default()
    };
    if let Some(header) = header {
        measure.time_signature = header.time_signature.clone();
    }
    if let Some(info) = info {
        measure.key_signature = info.key_signature.clone();
    }
    if let Some(clef) = source.clef.as_deref() {
        measure.clef = clef_from(clef);
    }
    if let Some(key) = source.key_signature {
        measure.key_signature.key = low_i8(key);
    }
    measure.line_break = if header.is_some_and(|header| header.line_break) {
        LineBreak::Break
    } else {
        LineBreak::None
    };
    let voices = source
        .beats
        .iter()
        .map(|beat| beat.voices.len())
        .max()
        .unwrap_or(0)
        .min(2);
    for index in 0..voices {
        let mut voice = Voice::default();
        for beat in &source.beats {
            let Some(source_voice) = beat.voices.get(index) else {
                continue;
            };
            voice.beats.push(beat_of(beat, source_voice, index == 0));
        }
        measure.voices.push(voice);
    }
    measure
}

fn beat_of(source: &TgBeat, voice: &TgVoice, primary: bool) -> Beat {
    let mut beat = Beat {
        duration: duration_of(voice.duration.as_ref()),
        ..Default::default()
    };
    let empty = voice.empty.as_deref() == Some("true");
    beat.status = if empty || voice.note.is_empty() {
        BeatStatus::Rest
    } else {
        BeatStatus::Normal
    };
    if primary {
        if let Some(stroke) = &source.stroke {
            beat.effect.stroke = BeatStroke {
                direction: stroke_direction(stroke.direction.as_deref()),
                value: u16::try_from(stroke.value.unwrap_or(8).clamp(1, 128)).unwrap_or(8),
                swap: false,
                on_beat: true,
            };
        }
        beat.effect.pick_stroke = match source.pick_stroke.as_deref() {
            Some("up") => BeatStrokeDirection::Up,
            Some("down") => BeatStrokeDirection::Down,
            _ => BeatStrokeDirection::None,
        };
        if let Some(chord) = &source.chord {
            beat.chord_diagram = Some(chord_diagram(chord));
            beat.effect.chord = Some(legacy_chord(chord));
        }
        if let Some(text) = &source.text {
            beat.text.clone_from(text);
        }
    }
    for note in &voice.note {
        let (converted, slap) = note_of(note);
        if slap != SlapEffect::None {
            beat.effect.slap_effect = slap;
        }
        if let Some(tremolo) = &note.tremolo_bar {
            beat.effect.tremolo_bar = whammy(tremolo);
        }
        if note.fade_in.is_some() {
            beat.effect.fade_in = true;
        }
        beat.notes.push(converted);
    }
    beat
}

fn note_of(source: &TgNote) -> (Note, SlapEffect) {
    let mut note = Note {
        string: low_i8(source.string.unwrap_or(0)),
        value: low_i16(source.value.unwrap_or(0)),
        velocity: clamp_i16(source.velocity.unwrap_or(i32::from(DEFAULT_VELOCITY))),
        kind: if source.tied_note.as_deref() == Some("true") {
            NoteType::Tie
        } else if source.dead_note.is_some() {
            NoteType::Dead
        } else {
            NoteType::Normal
        },
        ..Default::default()
    };
    note.effect.vibrato = source.vibrato.is_some();
    if source.slide.is_some() {
        note.effect.slides.push(SlideType::ShiftSlideTo);
    }
    note.effect.hammer = source.hammer.is_some();
    note.effect.ghost_note = source.ghost_note.is_some();
    note.effect.accentuated_note = source.accentuated_note.is_some();
    note.effect.heavy_accentuated_note = source.heavy_accentuated_note.is_some();
    note.effect.palm_mute = source.palm_mute.is_some();
    note.effect.staccato = source.staccato.is_some();
    note.effect.let_ring = source.let_ring.is_some();
    note.effect.bend = source.bend.as_ref().and_then(bend);
    note.effect.harmonic = source.harmonic.as_ref().and_then(harmonic);
    note.effect.grace = source.grace.as_ref().map(grace);
    note.effect.trill = source.trill.as_ref().and_then(trill);
    note.effect.tremolo_picking = source.tremolo_picking.as_ref().map(tremolo_picking);
    let slap = if source.tapping.is_some() {
        SlapEffect::Tapping
    } else if source.slapping.is_some() {
        SlapEffect::Slapping
    } else if source.popping.is_some() {
        SlapEffect::Popping
    } else {
        SlapEffect::None
    };
    (note, slap)
}

fn duration_of(source: Option<&TgDuration>) -> Duration {
    let mut duration = Duration::default();
    let Some(source) = source else {
        return duration;
    };
    duration.value = u16::try_from(source.value.unwrap_or(4).clamp(1, 64)).unwrap_or(4);
    duration.dotted = source.dotted.as_deref() == Some("dotted");
    duration.double_dotted = source.dotted.as_deref() == Some("doubleDotted");
    if let Some(division) = &source.division_type {
        duration.tuplet_enters = low_u8(division.enters.unwrap_or(1));
        duration.tuplet_times = low_u8(division.times.unwrap_or(1));
    }
    duration
}

fn bend(source: &TgPointList) -> Option<BendEffect> {
    let mut points: Vec<BendPoint> = source
        .points
        .iter()
        .map(|point| BendPoint {
            position: u8::try_from(point.position.unwrap_or(0).clamp(0, 12)).unwrap_or(0),
            value: low_i8(point.value.unwrap_or(0)),
            vibrato: false,
        })
        .collect();
    if points.is_empty() {
        return None;
    }
    points.sort_by_key(|point| point.position);
    let kind = bend_kind(&points);
    let highest = points
        .iter()
        .map(|point| i16::from(point.value))
        .max_by_key(|value| value.unsigned_abs())
        .unwrap_or(0);
    Some(BendEffect {
        kind,
        value: clamp_i16(i32::from(highest).saturating_mul(2)),
        points,
        ..BendEffect::default()
    })
}

/// The kind that matches a shape the way the GPIF reader infers it.
fn bend_kind(points: &[BendPoint]) -> BendType {
    let Some(first) = points.first() else {
        return BendType::None;
    };
    let last = points.last().unwrap_or(first);
    let middle = points
        .get(points.len().saturating_sub(1) / 2)
        .unwrap_or(first);
    if last.value > first.value {
        BendType::Bend
    } else if last.value < first.value {
        BendType::ReleaseUp
    } else if middle.value > first.value {
        BendType::BendRelease
    } else if middle.value < first.value {
        BendType::PrebendRelease
    } else {
        BendType::Prebend
    }
}

/// A whammy bar; TuxGuitar stores its values at twice the resolution of the legacy model.
fn whammy(source: &TgPointList) -> Option<BendEffect> {
    let mut points: Vec<BendPoint> = source
        .points
        .iter()
        .map(|point| BendPoint {
            position: u8::try_from(point.position.unwrap_or(0).clamp(0, 12)).unwrap_or(0),
            value: low_i8(point.value.unwrap_or(0).saturating_mul(2)),
            vibrato: false,
        })
        .collect();
    if points.is_empty() {
        return None;
    }
    points.sort_by_key(|point| point.position);
    Some(BendEffect {
        kind: BendType::Dip,
        points,
        ..BendEffect::default()
    })
}

fn harmonic(source: &TgHarmonic) -> Option<HarmonicEffect> {
    let kind = match source.kind.as_deref()? {
        "natural" => HarmonicType::Natural,
        "artificial" => HarmonicType::Artificial,
        "pinch" => HarmonicType::Pinch,
        "semi" => HarmonicType::Semi,
        "tapped" => HarmonicType::Tapped,
        _ => return None,
    };
    Some(HarmonicEffect {
        kind,
        fret: source
            .data
            .and_then(|data| i8::try_from(data).ok())
            .filter(|fret| *fret > 0),
        ..HarmonicEffect::default()
    })
}

fn grace(source: &TgGrace) -> GraceEffect {
    GraceEffect {
        fret: low_i8(source.fret.unwrap_or(0)),
        duration: u8::try_from(source.duration.unwrap_or(32).clamp(1, 128)).unwrap_or(32),
        velocity: clamp_i16(source.dynamic.unwrap_or(i32::from(DEFAULT_VELOCITY))),
        is_dead: source.dead.as_deref() == Some("true"),
        is_on_beat: source.on_beat.as_deref() == Some("true"),
        transition: match source.transition.as_deref() {
            Some("slide") => GraceEffectTransition::Slide,
            Some("bend") => GraceEffectTransition::Bend,
            Some("hammer") => GraceEffectTransition::Hammer,
            _ => GraceEffectTransition::None,
        },
    }
}

fn trill(source: &TgTrill) -> Option<TrillEffect> {
    Some(TrillEffect {
        fret: low_i8(source.fret?),
        duration: Duration {
            value: u16::try_from(source.duration.unwrap_or(16).clamp(1, 64)).unwrap_or(16),
            ..Duration::default()
        },
    })
}

fn tremolo_picking(source: &TgTremoloPicking) -> TremoloPickingEffect {
    TremoloPickingEffect {
        duration: Duration {
            value: u16::try_from(source.duration.unwrap_or(8).clamp(1, 64)).unwrap_or(8),
            ..Duration::default()
        },
    }
}

fn chord_diagram(source: &TgChord) -> ChordDiagram {
    let count = source.strings.len();
    ChordDiagram {
        name: text(source.name.clone()),
        string_count: u8::try_from(count).unwrap_or(0),
        fret_count: 5,
        base_fret: u8::try_from(source.first_fret.unwrap_or(0).clamp(0, 255)).unwrap_or(0),
        // TG lists the highest string first; the model's string 0 is the lowest.
        frets: source
            .strings
            .iter()
            .enumerate()
            .filter_map(|(index, fret)| {
                let fret = fret.trim();
                let value = if fret.is_empty() {
                    -1
                } else {
                    i8::try_from(fret.parse::<i32>().ok()?).ok()?
                };
                Some((
                    u8::try_from(count.saturating_sub(index).saturating_sub(1)).ok()?,
                    value,
                ))
            })
            .collect(),
        ..ChordDiagram::default()
    }
}

fn legacy_chord(source: &TgChord) -> Chord {
    Chord {
        length: u8::try_from(source.strings.len()).unwrap_or(0),
        name: text(source.name.clone()),
        first_fret: Some(u8::try_from(source.first_fret.unwrap_or(0).clamp(0, 255)).unwrap_or(0)),
        strings: source
            .strings
            .iter()
            .map(|fret| {
                let fret = fret.trim();
                if fret.is_empty() {
                    -1
                } else {
                    low_i8(fret.parse::<i32>().unwrap_or(0))
                }
            })
            .collect(),
        new_format: Some(false),
        ..Chord::default()
    }
}

fn clef_from(clef: &str) -> MeasureClef {
    match clef {
        "bass" => MeasureClef::Bass,
        "tenor" => MeasureClef::Tenor,
        "alto" => MeasureClef::Alto,
        _ => MeasureClef::Treble,
    }
}

fn stroke_direction(direction: Option<&str>) -> BeatStrokeDirection {
    match direction {
        Some("up") => BeatStrokeDirection::Up,
        Some("down") => BeatStrokeDirection::Down,
        _ => BeatStrokeDirection::None,
    }
}
