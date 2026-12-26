//! Writing GPIF beats.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use super::*;

// ---------------------------------------------------------------------------
// Beat export
// ---------------------------------------------------------------------------

/// One beat as GPIF XML: the beat, its rhythm and its notes.
pub(super) struct BeatExport {
    pub(super) beat_xml: String,
    pub(super) rhythm_xml: String,
    pub(super) note_xmls: Vec<String>,
}

pub(super) fn build_beat_xml(
    beat: &Beat,
    instrument: (&instrument::Instrument, instrument::PitchContext<'_>),
    (beat_id, rhythm_id): (i32, i32),
    chord_id: Option<i32>,
    next_note_id: &mut i32,
    prev_velocity: &mut i16,
    // For a string: whether a tie starts from its note, and whether a hammer-on or
    // pull-off lands on it.
    links: impl Fn(i8) -> (bool, bool),
) -> GpResult<BeatExport> {
    let mut note_xmls: Vec<String> = Vec::new();
    let mut note_ids: Vec<i32> = Vec::new();

    let is_grace_beat = beat.grace;

    // Determine beat velocity (from first note)
    let beat_velocity = beat
        .notes
        .first()
        .map(|n| n.velocity)
        .unwrap_or(*prev_velocity);
    // What a reader gives each note from the beat's dynamic.
    let read_velocity = gpif_import::dynamic_to_velocity(velocity_to_dynamic(beat_velocity));

    // Build note XMLs
    if beat.status == BeatStatus::Normal {
        for note in &beat.notes {
            let note_id = next_id(next_note_id)?;
            note_ids.push(note_id);
            note_xmls.push(build_note_xml(
                note,
                instrument,
                note_id,
                links(note.string),
                beat.effect.slap_effect == SlapEffect::Tapping,
                read_velocity,
            ));
        }
    }

    let mut bxml = format!("<Beat id=\"{beat_id}\">");

    // Grace notes marker
    if is_grace_beat {
        let on_beat = beat
            .notes
            .first()
            .and_then(|n| n.effect.grace.as_ref())
            .map(|g| g.is_on_beat)
            .unwrap_or(false);
        if on_beat {
            bxml.push_str("<GraceNotes>OnBeat</GraceNotes>");
        } else {
            bxml.push_str("<GraceNotes>BeforeBeat</GraceNotes>");
        }
    }

    // Notes reference
    if !note_ids.is_empty() {
        let ids_str: Vec<String> = note_ids.iter().map(|id| id.to_string()).collect();
        bxml.push_str(&format!("<Notes>{}</Notes>", ids_str.join(" ")));
    }

    // GuitarScore fix: the dynamic on every beat, as Guitar Pro writes it (it was written
    // only where it changed, and what Guitar Pro makes of a beat without one is unknown).
    // A rest keeps the dynamic it was read with (it has no notes to carry one).
    match beat
        .kept
        .rest_dynamic
        .as_deref()
        .filter(|_| beat.notes.is_empty())
    {
        Some(dynamic) => bxml.push_str(&format!("<Dynamic>{}</Dynamic>", escape_xml(dynamic))),
        None => bxml.push_str(&format!(
            "<Dynamic>{}</Dynamic>",
            velocity_to_dynamic(beat_velocity)
        )),
    }
    *prev_velocity = beat_velocity;
    // GuitarScore addition: what nothing here uses yet, as Guitar Pro wrote it.
    let kept = &beat.kept;
    if let Some(hairpin) = &kept.hairpin {
        bxml.push_str(&format!("<Hairpin>{}</Hairpin>", escape_xml(hairpin)));
    }
    if let Some(wah) = &kept.wah {
        bxml.push_str(&format!("<Wah>{}</Wah>", escape_xml(wah)));
    }
    if let Some(variation) = &kept.variation {
        bxml.push_str(&format!("<Variation>{}</Variation>", escape_xml(variation)));
    }
    if kept.whammy_extend {
        bxml.push_str("<WhammyExtend />");
    }

    // Free text
    if !beat.text.is_empty() {
        bxml.push_str(&format!("<FreeText>{}</FreeText>", escape_xml(&beat.text)));
    }
    // Lyric syllables, one `<Line>` per lyric line (GP6/GP7).
    if beat.lyrics.iter().any(|line| !line.is_empty()) {
        bxml.push_str("<Lyrics>");
        for line in &beat.lyrics {
            bxml.push_str(&format!("<Line>{}</Line>", escape_xml(line)));
        }
        bxml.push_str("</Lyrics>");
    }
    // The chord diagram shown at this beat, by its id in the track's collection; a
    // reference whose diagram is missing is written back exactly as it was read.
    if let Some(id) = chord_id {
        bxml.push_str(&format!("<Chord>{id}</Chord>"));
    } else if let Some(reference) = &kept.chord_reference {
        bxml.push_str(&format!("<Chord>{}</Chord>", escape_xml(reference)));
    }
    if kept.placeholder {
        bxml.push_str("<PlaceHolder />");
    }
    if let Some(timer) = &kept.timer {
        bxml.push_str(&format!("<Timer>{}</Timer>", escape_xml(timer)));
    }
    if let Some(golpe) = &kept.golpe {
        bxml.push_str(&format!("<Golpe>{}</Golpe>", escape_xml(golpe)));
    }
    if kept.slashed {
        bxml.push_str("<Slashed />");
    }
    // Stem directions and their two "user defined" markers, exactly as written.
    if let Some(direction) = &kept.stem_orientation {
        bxml.push_str(&format!(
            "<TransposedPitchStemOrientation>{}</TransposedPitchStemOrientation>",
            escape_xml(direction)
        ));
    }
    if kept.stem_orientation_user_defined {
        bxml.push_str("<TransposedPitchStemOrientationUserDefined />");
    }
    if let Some(direction) = &kept.user_stem_orientation {
        bxml.push_str(&format!(
            "<UserTransposedPitchStemOrientation>{}</UserTransposedPitchStemOrientation>",
            escape_xml(direction)
        ));
    }
    if let Some(direction) = &kept.concert_stem_orientation {
        bxml.push_str(&format!(
            "<ConcertPitchStemOrientation>{}</ConcertPitchStemOrientation>",
            escape_xml(direction)
        ));
    }

    // Octave sign
    let ottavia = match beat.octave {
        Octave::Ottava => Some("8va"),
        Octave::OttavaBassa => Some("8vb"),
        Octave::Quindicesima => Some("15ma"),
        Octave::QuindicesimaBassa => Some("15mb"),
        Octave::None => None,
    };
    if let Some(ottavia) = ottavia {
        bxml.push_str(&format!("<Ottavia>{ottavia}</Ottavia>"));
    }

    // Fade in, fade out, volume swell (one of them).
    if beat.effect.fade_in {
        bxml.push_str("<Fadding>FadeIn</Fadding>");
    } else if beat.effect.fade_out {
        bxml.push_str("<Fadding>FadeOut</Fadding>");
    } else if beat.effect.volume_swell {
        bxml.push_str("<Fadding>VolumeSwell</Fadding>");
    }
    match beat.effect.arpeggio {
        BeatStrokeDirection::Down => bxml.push_str("<Arpeggio>Down</Arpeggio>"),
        BeatStrokeDirection::Up => bxml.push_str("<Arpeggio>Up</Arpeggio>"),
        BeatStrokeDirection::None => {}
    }
    if beat.effect.dead_slapped {
        bxml.push_str("<DeadSlapped />");
    }
    // Tremolo picking: the beat's speed in GPIF (the first picked note's).
    if let Some(tremolo) = beat
        .notes
        .iter()
        .find_map(|note| note.effect.tremolo_picking.as_ref())
    {
        bxml.push_str(&format!(
            "<Tremolo>{}</Tremolo>",
            gpif_import::tremolo_text(tremolo.duration.value)
        ));
    }

    // Beat-level legato (GP6/GP7 `<Legato>`).
    let legato = beat.effect.legato;
    if legato.origin || legato.destination {
        bxml.push_str(&format!(
            "<Legato origin=\"{}\" destination=\"{}\" />",
            legato.origin, legato.destination
        ));
    }

    // Tremolo bar. GuitarScore fix: written as GP7's <Whammy> with origin, middle and
    // destination (the importer reads it back); the legacy <Tremolo> only held the
    // destination, so a dip (down and back up) was lost.
    if let Some(trem) = &beat.effect.tremolo_bar
        && let (Some(first), Some(last)) = (trem.points.first(), trem.points.last())
    {
        // Two points are a straight line: its middle is half way.
        let half_way = BendPoint {
            position: first.position.midpoint(last.position),
            value: first.value.midpoint(last.value),
            vibrato: false,
        };
        let middle = match trem.points.as_slice() {
            [_, _] => &half_way,
            points => points.get(points.len() / 2).unwrap_or(first),
        };
        let value = |p: &BendPoint| f64::from(p.value) * f64::from(GP_BEND_SEMITONE);
        let offset =
            |p: &BendPoint| f64::from(p.position) * 100.0 / f64::from(BEND_EFFECT_MAX_POSITION);
        bxml.push_str(&format!(
            "<Whammy originValue=\"{:.6}\" middleValue=\"{:.6}\" destinationValue=\"{:.6}\" \
             originOffset=\"{:.6}\" middleOffset1=\"{:.6}\" middleOffset2=\"{:.6}\" \
             destinationOffset=\"{:.6}\"/>",
            value(first),
            value(middle),
            value(last),
            offset(first),
            offset(middle),
            offset(middle),
            offset(last),
        ));
    } else if beat.kept.flat_whammy {
        // GuitarScore addition: a whammy that does not move, as Guitar Pro wrote it.
        bxml.push_str(
            "<Whammy originValue=\"0.000000\" middleValue=\"0.000000\" \
             destinationValue=\"0.000000\" originOffset=\"0.000000\" \
             middleOffset1=\"50.000000\" middleOffset2=\"50.000000\" \
             destinationOffset=\"100.000000\"/>",
        );
    }

    // Beat properties (Brush, Rasgueado, PickStroke, VibratoWTremBar)
    let has_brush = !matches!(beat.effect.stroke.direction, BeatStrokeDirection::None);
    let has_pick = !matches!(beat.effect.pick_stroke, BeatStrokeDirection::None);
    let has_rasg = beat.effect.has_rasgueado;
    let has_vibrato = beat.effect.vibrato;
    let has_arpeggio = !matches!(beat.effect.arpeggio, BeatStrokeDirection::None);
    // GuitarScore addition: the design mode's offset of this beat's column.
    let spacing = beat.spacing;
    let own_grace = beat.grace && beat.kept.own_grace;
    // GuitarScore addition: GPIF's `<Whammy>` holds only three points, but a GP3-5 tremolo
    // bar can have many. The whole shape goes in a property of our own so our own save
    // keeps it; Guitar Pro still reads the three-point approximation.
    let whammy_shape = beat
        .effect
        .tremolo_bar
        .as_ref()
        .filter(|bar| bar.points.len() > 1)
        .map(|bar| {
            let shape = bar
                .points
                .iter()
                .map(|point| format!("{}:{}", point.position, point.value))
                .collect::<Vec<_>>()
                .join(" ");
            // With the three values `<Whammy>` gets (as written above), so a whammy changed
            // in Guitar Pro is not overridden by this copy (see `split_shape_stamp`).
            let value = |point: Option<&BendPoint>| point.map_or(0, |point| point.value);
            let middle = match bar.points.as_slice() {
                [first, last] => first.value.midpoint(last.value),
                points => value(points.get(points.len() / 2)),
            };
            format!(
                "{shape} @ {} {} {}",
                value(bar.points.first()),
                middle,
                value(bar.points.last())
            )
        });
    // Slap or pop: a beat property in Guitar Pro's files (tapping is on the notes).
    let slap = match beat.effect.slap_effect {
        SlapEffect::Slapping => Some("Slapped"),
        SlapEffect::Popping => Some("Popped"),
        SlapEffect::Tapping | SlapEffect::None => None,
    };

    if has_brush
        || has_pick
        || has_rasg
        || has_vibrato
        || has_arpeggio
        || spacing.is_some()
        || own_grace
        || slap.is_some()
        || whammy_shape.is_some()
        || kept.barre_fret.is_some()
        || kept.barre_string.is_some()
    {
        bxml.push_str("<Properties>");
        if let Some(fret) = kept.barre_fret {
            bxml.push_str(&format!(
                "<Property name=\"BarreFret\"><Fret>{fret}</Fret></Property>"
            ));
        }
        if let Some(string) = kept.barre_string {
            bxml.push_str(&format!(
                "<Property name=\"BarreString\"><String>{string}</String></Property>"
            ));
        }
        if has_brush {
            let dir = if matches!(beat.effect.stroke.direction, BeatStrokeDirection::Down) {
                "Down"
            } else {
                "Up"
            };
            bxml.push_str(&format!(
                "<Property name=\"Brush\"><Direction>{dir}</Direction></Property>"
            ));
            // GuitarScore addition: the strum's speed and timing (Guitar Pro keeps only
            // the direction).
            let speed = if beat.effect.stroke.value == 0 {
                32
            } else {
                beat.effect.stroke.value
            };
            let timing = if beat.effect.stroke.on_beat {
                "on"
            } else {
                "before"
            };
            bxml.push_str(&format!(
                "<Property name=\"GuitarScoreBrush\"><Duration>{speed}</Duration>\
                 <Text>{timing}</Text></Property>"
            ));
        }
        if has_arpeggio {
            // GuitarScore addition: a rolled chord's speed and timing, next to the
            // standard Arpeggio direction written above.
            let speed = if beat.effect.arpeggio_speed == 0 {
                8
            } else {
                beat.effect.arpeggio_speed
            };
            let timing = if beat.effect.arpeggio_on_beat {
                "on"
            } else {
                "before"
            };
            bxml.push_str(&format!(
                "<Property name=\"GuitarScoreArpeggio\"><Duration>{speed}</Duration>\
                 <Text>{timing}</Text></Property>"
            ));
        }
        if has_pick {
            let dir = if matches!(beat.effect.pick_stroke, BeatStrokeDirection::Down) {
                "Down"
            } else {
                "Up"
            };
            bxml.push_str(&format!(
                "<Property name=\"PickStroke\"><Direction>{dir}</Direction></Property>"
            ));
        }
        if has_rasg {
            match &beat.kept.rasgueado {
                Some(pattern) => bxml.push_str(&format!(
                    "<Property name=\"Rasgueado\"><Rasgueado>{}</Rasgueado></Property>",
                    escape_xml(pattern)
                )),
                None => bxml.push_str("<Property name=\"Rasgueado\"><Enable /></Property>"),
            }
        }
        if let Some(slap) = slap {
            bxml.push_str(&format!("<Property name=\"{slap}\"><Enable /></Property>"));
        }
        if has_vibrato {
            let strength = if beat.effect.wide_vibrato {
                "Wide"
            } else {
                "Slight"
            };
            bxml.push_str(&format!(
                "<Property name=\"VibratoWTremBar\"><Strength>{strength}</Strength></Property>"
            ));
        }
        if let Some(spacing) = spacing {
            bxml.push_str(&format!(
                "<Property name=\"GuitarScoreSpacing\"><Float>{spacing:.4}</Float></Property>"
            ));
        }
        if own_grace {
            bxml.push_str("<Property name=\"GuitarScoreGraceBeat\"><Enable /></Property>");
        }
        if let Some(shape) = &whammy_shape {
            bxml.push_str(&format!(
                "<Property name=\"GuitarScoreWhammy\"><Text>{}</Text></Property>",
                escape_xml(shape)
            ));
        }
        bxml.push_str("</Properties>");
    }

    // GuitarScore addition: Guitar Pro's own beat layout properties, written back as they
    // were read.
    bxml.push_str(&xproperties_xml(&beat.x_properties));

    // Rhythm reference
    bxml.push_str(&format!("<Rhythm ref=\"{rhythm_id}\"/>"));

    bxml.push_str("</Beat>");

    // Rhythm XML
    let dur = &beat.duration;
    let mut rxml = format!(
        "<Rhythm id=\"{rhythm_id}\"><NoteValue>{}</NoteValue>",
        note_value_str(dur.value)
    );
    if dur.dotted {
        rxml.push_str("<AugmentationDot count=\"1\"/>");
    } else if dur.double_dotted {
        rxml.push_str("<AugmentationDot count=\"2\"/>");
    }
    if dur.tuplet_enters != 1 || dur.tuplet_times != 1 {
        rxml.push_str(&format!(
            "<PrimaryTuplet num=\"{}\" den=\"{}\"/>",
            dur.tuplet_enters, dur.tuplet_times
        ));
    }
    rxml.push_str("</Rhythm>");

    Ok(BeatExport {
        beat_xml: bxml,
        rhythm_xml: rxml,
        note_xmls,
    })
}
