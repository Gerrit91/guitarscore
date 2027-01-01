//! Building a measure's columns: which beats start together, and what each column shows
//! on the tab (fret numbers and their ornaments, or a rest).

use std::collections::BTreeMap;

use gscore_model::{
    BeatKind, BeatView, Duration, Hand, MeasureView, NoteKind, NoteView, SlideKind, TimeSignature,
};

use super::{ColumnData, Item};
use crate::Context;
use crate::error::LayoutError;
use crate::glyph::Glyph;
use crate::ornaments::{self, ColumnMarks, Fret, FretText, NoteMarks};

/// Beats grouped by when they start, across voices, and where the measure ends.
pub(super) struct BeatStarts<'a> {
    /// `(voice, beat)` pairs by start time.
    pub(super) onsets: BTreeMap<Duration, Vec<(usize, BeatView<'a>)>>,
    /// Grace-note beats waiting before the regular beat at a voice's onset.
    pub(super) graces: BTreeMap<(usize, Duration), Vec<BeatView<'a>>>,
    /// The bar's length, or the longest voice if one is overfull.
    pub(super) end: Duration,
}

pub(super) fn beat_starts<'a>(
    measure: MeasureView<'a>,
    length: Duration,
) -> Result<BeatStarts<'a>, LayoutError> {
    let mut onsets: BTreeMap<Duration, Vec<(usize, BeatView<'a>)>> = BTreeMap::new();
    let mut graces: BTreeMap<(usize, Duration), Vec<BeatView<'a>>> = BTreeMap::new();
    let mut end = length;
    for voice in measure.voices() {
        let voice_index = voice.index().get();
        let mut at = Duration::new(0, 1)?;
        let mut pending: Vec<BeatView<'a>> = Vec::new();
        for beat in voice.beats() {
            if beat.kind() == BeatKind::Empty {
                continue;
            }
            // A grace beat is an ornament for the next beat and takes no time.
            if beat.is_grace() {
                pending.push(beat);
                continue;
            }
            onsets.entry(at).or_default().push((voice_index, beat));
            if !pending.is_empty() {
                graces
                    .entry((voice_index, at))
                    .or_default()
                    .append(&mut pending);
            }
            at = at.checked_add(beat.duration()?)?;
        }
        if !pending.is_empty() {
            // Grace notes at the end of the measure keep a column of their own, before the
            // barline.
            onsets.entry(at).or_default();
            graces
                .entry((voice_index, at))
                .or_default()
                .append(&mut pending);
        }
        end = end.max(at);
    }
    Ok(BeatStarts {
        onsets,
        graces,
        end,
    })
}

/// The fret numbers of a column's beats; a rest if no beat has notes. `earlier_lines` marks
/// the staff lines an earlier column of the measure already draws a fret on (bit per line);
/// `first_column` marks the measure's first column. A tie continuation shows its fret in
/// parentheses when no tie curve can reach it: at the measure's first column, or when no
/// earlier note of this measure is on its string, and when it is part of a bent held note
/// or slides (the bend's hold line and the slide need the number). `beats` are `(voice,
/// beat)` pairs; `held` is how far each tied note is bent at its start.
pub(super) fn column_items(
    beats: &[(usize, BeatView<'_>)],
    held: &super::held_bends::HeldStarts,
    earlier_lines: u32,
    ctx: &Context<'_>,
    first_column: bool,
) -> Result<ColumnData, LayoutError> {
    let mut items = Vec::new();
    let mut marks = ColumnMarks::default();
    for &(_, beat) in beats {
        if let Some(legato) = beat.legato() {
            marks.legato_origin = marks.legato_origin || legato.origin;
            marks.legato_destination = marks.legato_destination || legato.destination;
        }
        if marks.whammy.is_none() {
            marks.whammy = beat.whammy_shape();
        }
        marks.add_vibrato(beat.vibrato());
        if beat.kind() == BeatKind::Normal {
            marks.pick = marks.pick.or(beat.pick_stroke());
            marks.brush = marks.brush.or(beat.brush_stroke());
            marks.slap = marks.slap.or(beat.slap());
            marks.fade = marks.fade.or(beat.fade());
            marks.arpeggio = marks.arpeggio.or(beat.arpeggio());
            marks.rasgueado |= beat.has_rasgueado();
            marks.wah = marks.wah.or(beat.wah());
            match beat.golpe() {
                Some(gscore_model::Golpe::Finger) => marks.golpe_finger = true,
                Some(gscore_model::Golpe::Thumb) => marks.golpe_thumb = true,
                None => {}
            }
        }
        marks.dead_slapped |= beat.is_dead_slapped();
        if is_slash(beat) {
            marks.slash = marks.slash.or(Some(beat.note_value()?.value()));
        }
    }
    for &(voice, beat) in beats
        .iter()
        .filter(|(_, b)| b.kind() == BeatKind::Normal && !b.is_dead_slapped())
    {
        let first_item = items.len();
        for note in beat.notes() {
            let held = note
                .string()
                .ok()
                .and_then(|string| held.get(&(voice, string.get())))
                .copied()
                .unwrap_or_default();
            let holds = held.value;
            // A note below its open string (a piano's or a voice's) has a negative number, and
            // one the model cannot read a `?`, so one odd note does not hide the whole track.
            let fret = || note.fret_text();
            let fret_value = note.fret().ok().map(|f| f.get());
            // Notes on strings the staff does not have are issues too; there is no line to
            // draw them on.
            let Some(line) = note
                .string()
                .ok()
                .map(|s| usize::from(s.get()).saturating_sub(1))
                .filter(|&line| line < ctx.staff.lines())
            else {
                continue;
            };
            // A tie continuation is not written in tablature when the tab's tie curve joins
            // it to an earlier note of the measure (that note shows the number); otherwise
            // its fret is written in parentheses so the tie stays visible.
            let (base, tie_destination) = match note.kind() {
                NoteKind::Normal => (fret(), false),
                NoteKind::Tie => {
                    let drawn = line < 32 && earlier_lines & (1_u32 << line) != 0;
                    // Shown after a bend (and holding one, bending or sliding itself).
                    let shown = holds != 0
                        || held.bent
                        || note.bend_shape().is_some()
                        || note.slides().next().is_some();
                    if first_column || !drawn || shown {
                        // The fret of the note it holds, whatever the file gives it.
                        let text = held.fret.map_or_else(fret, |f| f.to_string());
                        (format!("({text})"), true)
                    } else {
                        (String::new(), true)
                    }
                }
                NoteKind::Dead => ("x".to_owned(), false),
                NoteKind::Rest | NoteKind::Unknown => continue,
            };
            if tie_destination {
                // A tied note's vibrato goes on over it (the wiggle reaches over the ties).
                marks.add_vibrato(note.vibrato());
                let width = super::fret_text_width(&base, ctx.options.fret_size, ctx);
                // A tied note that releases a bend draws the release (see `Fret::draw_above`).
                // One that starts a bend of its own while it rings on, or goes on with the
                // bend of the note it is tied to, is part of a bend arrow (see
                // `MeasureLayout::bend_arrows`).
                // One that only holds the bent pitch keeps the arrow's hold line going. Its
                // slide out goes from the pitch it holds.
                let mut marks = NoteMarks::new();
                if note.bend_shape().is_some() {
                    marks.bend_from = bend_from(note);
                    marks.bend_to = bend_to(note);
                } else {
                    marks.bend_from = i16::from(holds);
                    marks.bend_to = i16::from(holds);
                }
                marks.bend = note.bend();
                marks.bend_top_at = bend_top_at(note);
                marks.bend_continues = marks.bend.is_some_and(|bend| {
                    bend.kind == gscore_model::BendKind::Up && marks.bend_from > 0
                });
                marks.slides = note.slides().collect();
                items.push(Item::Fret(Fret {
                    line,
                    voice,
                    text: FretText::plain(base),
                    width,
                    marks,
                    fret: fret_value,
                    tie_destination: true,
                    highlight: note.highlight(),
                }));
                continue;
            }
            let mut note_marks = NoteMarks::new();
            note_marks.hammer = note.is_hammer();
            note_marks.bend = note.bend();
            note_marks.bend_from = bend_from(note);
            note_marks.bend_to = bend_to(note);
            note_marks.bend_top_at = bend_top_at(note);
            note_marks.slides = note.slides().collect();
            note_marks.harmonic = note.harmonic();
            marks.add_vibrato(note.vibrato());
            note_marks.accent = note.accent();
            note_marks.staccato = note.is_staccato();
            note_marks.trill = note.trill();
            note_marks.ornament = note.ornament();
            note_marks.tremolo = note.tremolo_speed();
            note_marks.pick_slide = note
                .slides()
                .find(|slide| matches!(slide, SlideKind::PickSlideDown | SlideKind::PickSlideUp));
            note_marks.left_hand_tap = note.is_left_hand_tapped();
            note_marks.string_number = note
                .shows_string_number()
                .then(|| note.string().ok().map(|s| s.get()))
                .flatten();
            note_marks.finger_left = note.finger(Hand::Left).map(|f| f.sign(Hand::Left));
            note_marks.finger_right = note.finger(Hand::Right).map(|f| f.sign(Hand::Right));
            note_marks.palm_mute = note.is_palm_muted();
            note_marks.let_ring = note.is_let_ring();
            let mut text = ornaments::fret_text(&base, &note_marks);
            if note.is_ghost() {
                text = text.in_parentheses();
            }
            let width = text.width(ctx);
            items.push(Item::Fret(Fret {
                line,
                voice,
                text,
                width,
                marks: note_marks,
                fret: fret_value,
                tie_destination: false,
                highlight: note.highlight(),
            }));
        }
        // A slash stands for the notes: they keep only what is written over the staff.
        if beat.is_slashed() {
            for item in items.iter_mut().skip(first_item) {
                if let Item::Fret(fret) = item {
                    fret.text = FretText::default();
                    fret.width = 0.0;
                    fret.marks = NoteMarks {
                        accent: fret.marks.accent,
                        staccato: fret.marks.staccato,
                        palm_mute: fret.marks.palm_mute,
                        let_ring: fret.marks.let_ring,
                        ..NoteMarks::new()
                    };
                }
            }
        }
    }
    flatten_frames(&mut items, ctx);
    // With notation shown, rests are written there only, as in Guitar Pro. A dead slapped
    // beat writes a large cross instead of any rest.
    if items.is_empty()
        && !marks.dead_slapped
        && ctx.notation.is_none()
        && let Some(&(voice, rest)) = beats.iter().find(|(_, b)| b.kind() == BeatKind::Rest)
    {
        let value = rest.note_value()?;
        if let Some(glyph) = Glyph::rest(value.value()) {
            items.push(Item::Rest {
                glyph,
                dots: value.dots(),
                voice,
            });
        }
    }
    let text = beats
        .iter()
        .map(|(_, beat)| beat.text().trim())
        .find(|text| !text.is_empty())
        .map(str::to_owned);
    Ok(ColumnData {
        items,
        marks,
        notation: Vec::new(),
        slash: Vec::new(),
        graces: Vec::new(),
        grace_width: 0.0,
        beat: crate::notation::BeatSpot::START,
        tuplet: None,
        octave: None,
        chord: None,
        beats: Vec::new(),
        hairpin: None,
        barre: None,
        text,
        // Guitar Pro's design mode: the first moved beat of the column moves it.
        spacing: beats.iter().find_map(|(_, beat)| beat.spacing()),
    })
}

/// Whether the beat's notes are written as one slash.
/// Makes the harmonics' frames flat that have a plain number on the string their tips reach.
fn flatten_frames(items: &mut [Item], ctx: &Context<'_>) {
    let numbers: Vec<(usize, bool)> = items
        .iter()
        .filter_map(|item| match item {
            Item::Fret(fret) if !fret.text.is_empty() => {
                Some((fret.line, fret.text.framed.is_none()))
            }
            _ => None,
        })
        .collect();
    for item in items {
        if let Item::Fret(fret) = item
            && let Some(framed) = &mut fret.text.framed
        {
            let line = fret.line;
            let above = |&&(other, _): &&(usize, bool)| other.saturating_add(1) == line;
            let below = |&&(other, _): &&(usize, bool)| other == line.saturating_add(1);
            let (above, below) = (numbers.iter().find(above), numbers.iter().find(below));
            framed.next_to = (above.is_some(), below.is_some());
            let plain = |number: Option<&(usize, bool)>| number.is_some_and(|(_, plain)| *plain);
            // A triangle's foot stays clear of the string below.
            framed.flat = plain(above) || plain(below) && framed.frame == ornaments::Frame::Diamond;
            fret.width = fret.text.width(ctx);
        }
    }
}

fn is_slash(beat: BeatView<'_>) -> bool {
    beat.is_slashed() && beat.kind() == BeatKind::Normal && !beat.is_dead_slapped()
}

/// The beat notes are beamed within: a dotted quarter in compound meters (6/8, 9/8,
/// 12/8), a quarter otherwise.
pub(super) fn beat_length(signature: TimeSignature) -> Result<Duration, LayoutError> {
    let compound = signature.denominator() == 8
        && signature.numerator() > 3
        && signature.numerator().is_multiple_of(3);
    Ok(if compound {
        Duration::new(3, 8)?
    } else {
        Duration::new(1, 4)?
    })
}

/// A duration in whole notes, as a float for spacing.
pub(super) fn as_f64(duration: Duration) -> f64 {
    let denominator = duration.denominator() as f64;
    if denominator > 0.0 {
        duration.numerator() as f64 / denominator
    } else {
        0.0
    }
}

/// Where `note`'s bend first reaches its highest value, as a share of the note's length
/// (1 without a bend).
fn bend_top_at(note: NoteView<'_>) -> f32 {
    let Some(shape) = note.bend_shape() else {
        return 1.0;
    };
    let top = shape
        .points
        .iter()
        .map(|point| point.value)
        .max()
        .unwrap_or(0);
    shape
        .points
        .iter()
        .find(|point| point.value == top)
        .map_or(1.0, |point| {
            f32::from(point.position) / f32::from(gscore_model::BEND_MAX_POSITION)
        })
}

/// How far `note`'s bend is bent at the note's end, in quarter tones (0 without a bend).
fn bend_to(note: NoteView<'_>) -> i16 {
    note.bend_shape()
        .and_then(|shape| shape.points.last().map(|point| i16::from(point.value)))
        .unwrap_or(0)
}

/// How far `note`'s bend is bent at the note's start, in quarter tones (0 without a bend).
fn bend_from(note: NoteView<'_>) -> i16 {
    note.bend_shape()
        .and_then(|shape| shape.points.first().map(|point| i16::from(point.value)))
        .unwrap_or(0)
}
