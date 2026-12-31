//! Converting GPIF notes and their effects.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use super::*;

/// A GPIF finger name as the legacy model's fingering.
fn parse_finger(name: &str) -> Option<Fingering> {
    Some(match name {
        "P" => Fingering::Thumb,
        "I" => Fingering::Index,
        "M" => Fingering::Middle,
        "A" => Fingering::Annular,
        "C" => Fingering::Little,
        "Open" => Fingering::OpenString,
        _ => return None,
    })
}

/// The GPIF name of a finger, if it has one.
pub(crate) fn finger_name(finger: &Fingering) -> Option<&'static str> {
    Some(match finger {
        Fingering::Thumb => "P",
        Fingering::Index => "I",
        Fingering::Middle => "M",
        Fingering::Annular => "A",
        Fingering::Little => "C",
        Fingering::OpenString => "Open",
        Fingering::Open | Fingering::Unknown(_) => return None,
    })
}

/// The beat's tapping, slap or pop if a file marks it on a note (`Tapped`, `Slapped`,
/// `Popped`; Guitar Pro marks them on the beat, which is read too). GuitarScore addition.
pub(super) fn slap_of(g_note: &Note) -> SlapEffect {
    for prop in &g_note.properties.properties {
        match prop.name.as_str() {
            "Tapped" => return SlapEffect::Tapping,
            "Slapped" => return SlapEffect::Slapping,
            "Popped" => return SlapEffect::Popping,
            _ => {}
        }
    }
    SlapEffect::None
}

pub(super) fn convert_note(
    g_note: &Note,
    velocity: i16,
    is_grace_beat: bool,
    grace_on_beat: bool,
) -> SongNote {
    let mut s_note = SongNote {
        // A note's own velocity, where GuitarScore wrote one, else its beat's dynamic.
        velocity: g_note
            .gs_velocity
            .filter(|velocity| (1..=127).contains(velocity))
            .unwrap_or(velocity),
        kind: NoteType::Normal,
        ..Default::default()
    };

    let mut bend_origin: Option<f64> = None;
    let mut bend_middle: Option<f64> = None;
    let mut bend_dest: Option<f64> = None;
    let mut bend_origin_offset: Option<f64> = None;
    let mut bend_middle_offset_1: Option<f64> = None;
    let mut bend_middle_offset_2: Option<f64> = None;
    let mut written_bend: Option<WrittenBend> = None;
    let mut bend_dest_offset: Option<f64> = None;
    let mut harmonic_fret: Option<f64> = None;
    // GuitarScore addition: a `Bended` note whose shape does not move (every value 0), which
    // Guitar Pro writes and which has no effect; kept so a save does not lose the marker.
    let mut bended_flag = false;
    // GuitarScore addition: the whole bend shape from our own property, when the file has
    // one (it keeps bends GPIF's three points cannot).
    let mut bend_property: Option<(BendEffect, [i8; 3])> = None;
    // GuitarScore addition: a trill's speed, which GPIF has no field for.
    let mut trill_speed: Option<u16> = None;

    // GuitarScore addition: a GP6 drum note (kit element and variation, no fret).
    let property = |name: &str| {
        g_note
            .properties
            .properties
            .iter()
            .find(|prop| prop.name == name)
    };
    if let Some(element) = property("Element").and_then(|prop| prop.element)
        && let Some((articulation, string)) = gp6_drums::articulation(
            element,
            property("Variation")
                .and_then(|prop| prop.variation)
                .unwrap_or(0),
        )
    {
        s_note.value = articulation;
        s_note.string = string.saturating_add(1);
    }

    for prop in &g_note.properties.properties {
        match prop.name.as_str() {
            "Fret" => {
                if let Some(f) = prop.fret {
                    s_note.value = low_i16(f);
                }
            }
            "String" => {
                if let Some(s) = prop.string {
                    // GPIF stores string index 0-based; our internal legacy
                    // `Note::string` is 1-based (matches GP3/4/5 binary readers
                    // and the MSCZ / MusicXML converters). Shift on read so
                    // downstream code doesn't need to know the format quirk.
                    s_note.string = low_i8(s).saturating_add(1);
                }
            }
            "PalmMuted" if prop.enable.is_some() => {
                s_note.effect.palm_mute = true;
            }
            "Bended" if prop.enable.is_some() => bended_flag = true,
            "BendOriginValue" => {
                bend_origin = prop.float;
            }
            "BendDestinationValue" => {
                bend_dest = prop.float;
            }
            // GuitarScore fix: the middle and the offsets carry bend-and-release shapes.
            "BendMiddleValue" => bend_middle = prop.float,
            "BendOriginOffset" => bend_origin_offset = prop.float,
            "BendMiddleOffset1" => bend_middle_offset_1 = prop.float,
            "BendMiddleOffset2" => bend_middle_offset_2 = prop.float,
            "BendDestinationOffset" => bend_dest_offset = prop.float,
            "GuitarScoreBend" => {
                bend_property = prop.text.as_deref().and_then(|text| {
                    let (shape, stamp) = split_shape_stamp(text)?;
                    Some((parse_bend_shape(shape)?, stamp))
                });
            }
            "GuitarScoreTrill" => {
                trill_speed = prop
                    .number
                    .and_then(|number| u16::try_from(number).ok())
                    .filter(|value| (1..=64).contains(value));
            }
            "Slide" => {
                if let Some(flags) = prop.flags {
                    s_note.effect.slides = parse_slide_flags(flags);
                }
            }
            "HarmonicType" => {
                if let Some(htype) = &prop.htype {
                    s_note.effect.harmonic = Some(parse_harmonic_type(htype));
                }
            }
            "HarmonicFret" => {
                // Guitar Pro writes HarmonicFret before HarmonicType, so remember it and
                // apply it after the loop.
                harmonic_fret = prop.hfret;
            }
            // GuitarScore fix: GPIF marks both ends of a hammer-on/pull-off
            // (`HopoOrigin` on the first note, `HopoDestination` on the second), while the
            // legacy model has a single `hammer` flag that means "origin" (as GP3-5 store
            // it). Keeping only the origin keeps both formats identical and lets the ASCII
            // dump print one `h` per pair. An origin whose destination the file does not
            // mark is remembered once all notes are read (`keep_unmarked_ends`).
            "HopoOrigin" if prop.enable.is_some() => {
                s_note.effect.hammer = true;
            }
            "HopoDestination" => s_note.hopo_destination = prop.enable.is_some(),
            // GuitarScore additions.
            "LeftHandTapped" => s_note.effect.left_hand_tapped = true,
            "ShowStringNumber" => s_note.effect.show_string_number = true,
            "Dead" | "Muted" if prop.enable.is_some() => {
                s_note.kind = NoteType::Dead;
            }
            _ => {}
        }
    }

    // Bend
    if let (Some(orig), Some(dest)) = (bend_origin, bend_dest) {
        written_bend = Some(WrittenBend {
            origin: orig,
            middle: bend_middle,
            destination: dest,
            origin_offset: bend_origin_offset,
            middle_offset_1: bend_middle_offset_1,
            middle_offset_2: bend_middle_offset_2,
            destination_offset: bend_dest_offset,
        });
        s_note.effect.bend = written_bend.and_then(build_note_bend);
    }
    // GuitarScore addition: a `Bended` marker with no movement has no shape the model can
    // play or draw, but the file's marker is kept (a zero bend) so saving writes it back.
    if s_note.effect.bend.is_none() && bended_flag {
        s_note.effect.bend = Some(BendEffect {
            kind: BendType::Bend,
            points: vec![BendPoint {
                position: 0,
                value: 0,
                vibrato: false,
            }],
            ..BendEffect::default()
        });
    }
    // Our own property holds the exact shape and kind from a save of ours (Guitar Pro's
    // three points drop a many-point bend and the GP3-5 bend kind), as long as the file's
    // three points are still the ones we wrote beside it.
    if let Some((bend, stamp)) = bend_property
        && let (Some(origin), Some(destination)) = (bend_origin, bend_dest)
        && matches_stamp(stamp, origin, bend_middle, destination)
    {
        s_note.effect.bend = Some(BendEffect {
            written: written_bend,
            ..bend
        });
    }

    // Guitar Pro's property order puts HarmonicFret before HarmonicType.
    if let Some(hfret) = harmonic_fret
        && let Some(ref mut harmonic) = s_note.effect.harmonic
    {
        harmonic.fret = Some(round_f64_to_i8(hfret.trunc()));
    }

    // Tie
    if let Some(tie) = &g_note.tie {
        // GuitarScore addition: the file's own origin marker, kept (a tie another voice
        // ends cannot be paired up from the tied ends alone).
        s_note.tie_origin = tie.origin == "true";
        if tie.destination == "true" {
            s_note.kind = NoteType::Tie;
        }
    }

    // GuitarScore addition: Guitar Pro's opaque note properties, kept verbatim.
    s_note.x_properties = xproperties(g_note.x_properties.as_ref());

    // Vibrato. GPIF names the kind; keep wide so layout can draw its bigger wiggle.
    if let Some(vibrato) = &g_note.vibrato {
        s_note.effect.vibrato = true;
        s_note.effect.wide_vibrato = vibrato == "Wide";
    }

    // Let Ring
    if g_note.let_ring.is_some() {
        s_note.effect.let_ring = true;
    }

    // Ghost note
    if g_note.anti_accent.is_some() {
        s_note.effect.ghost_note = true;
    }

    // Accent bitmask
    if let Some(accent) = g_note.accent {
        if (accent & 0x01) != 0 {
            s_note.effect.staccato = true;
        }
        if (accent & 0x02) != 0 || (accent & 0x08) != 0 {
            s_note.effect.accentuated_note = true;
        }
        if (accent & 0x04) != 0 {
            s_note.effect.heavy_accentuated_note = true;
        }
    }

    // GuitarScore addition: fingering.
    if let Some(finger) = g_note.left_fingering.as_deref().and_then(parse_finger) {
        s_note.effect.left_hand_finger = finger;
    }
    if let Some(finger) = g_note.right_fingering.as_deref().and_then(parse_finger) {
        s_note.effect.right_hand_finger = finger;
    }

    // Ornament
    if let Some(orn) = &g_note.ornament {
        s_note.effect.ornament = Some(orn.clone());
    }

    // Trill
    if let Some(trill_fret) = g_note.trill {
        s_note.effect.trill = Some(TrillEffect {
            fret: low_i8(trill_fret),
            duration: trill_speed.map_or_else(Duration::default, |value| Duration {
                value,
                ..Duration::default()
            }),
        });
    }

    // Grace note
    if is_grace_beat {
        s_note.effect.grace = Some(GraceEffect {
            fret: low_i8(i32::from(s_note.value)),
            velocity: s_note.velocity,
            duration: 1,
            is_dead: s_note.kind == NoteType::Dead,
            is_on_beat: grace_on_beat,
            transition: if s_note.effect.hammer {
                GraceEffectTransition::Hammer
            } else if !s_note.effect.slides.is_empty() {
                GraceEffectTransition::Slide
            } else {
                GraceEffectTransition::None
            },
        });
    }

    // GuitarScore addition: the articulation and the written pitch, kept for the save
    // (the open string and the transposition are filled in once the track is read).
    s_note.gpif_articulation = g_note.instrument_articulation;
    let spelled = |name: &str| {
        property(name)
            .and_then(|prop| prop.pitch.as_ref())
            .map(|pitch| crate::model::note::SpelledPitch {
                step: pitch.step.clone(),
                accidental: pitch.accidental.clone().unwrap_or_default(),
                octave: pitch.octave,
            })
    };
    if let (Some(concert), Some(transposed)) = (spelled("ConcertPitch"), spelled("TransposedPitch"))
    {
        s_note.gpif_pitch = Some(Box::new(crate::model::note::KeptPitch {
            string: s_note.string,
            fret: s_note.value,
            open: None,
            transpose: 0,
            key: None,
            concert,
            transposed,
        }));
    }
    s_note
}
