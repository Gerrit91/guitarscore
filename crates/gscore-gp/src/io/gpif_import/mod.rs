//! Converting the GPIF XML of GP6 and GP7+ files into the song data: the song, master
//! bars and tracks here; beats in [`beats`], notes in [`notes`], value conversions in
//! [`helpers`].

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use std::collections::{BTreeMap, HashMap};

use crate::io::gpif::*;
use crate::io::primitive::{
    clamp_i16, low_i8, low_i16, low_u8, low_u16, round_f64_to_i8, round_f64_to_i16,
    round_f64_to_i32, truncate_f64_to_i32,
};
use crate::io::strip_points;
use crate::model::{
    beat::{Beat as SongBeat, LegatoEffect},
    chord::ChordDiagram,
    effects::*,
    enums::*,
    headers::{Marker, MeasureHeader},
    key_signature::*,
    measure::{Measure, PedalMark, SoundChange},
    midi::MidiChannel,
    note::Note as SongNote,
    song::*,
    track::{SoundEntry, Track as SongTrack},
};

/// A section's text: Guitar Pro puts it in a CDATA block on its own lines, whose newlines
/// and surrounding spaces are formatting; text written inline is the user's, spaces and
/// all.
fn section_text(text: &str) -> &str {
    if text.contains(['\n', '\r']) {
        text.trim()
    } else {
        text
    }
}

pub(crate) trait SongGpifOps {
    fn read_gpif(&mut self, gpif: &Gpif);
}

mod beats;
mod gp6_drums;
mod staves;
pub(crate) mod tempo;

/// The names of the fingers on a chord diagram.
pub(crate) const DIAGRAM_FINGERS: [(&str, Fingering); 5] = [
    ("Thumb", Fingering::Thumb),
    ("Index", Fingering::Index),
    ("Middle", Fingering::Middle),
    ("Ring", Fingering::Annular),
    ("Pinky", Fingering::Little),
];

/// The finger `name` on a chord diagram; `None` for a string without one.
fn diagram_finger(name: &str) -> Option<Fingering> {
    let own = DIAGRAM_FINGERS.iter().find(|(own, _)| *own == name);
    own.map(|(_, finger)| finger.clone())
}

/// The first fret a diagram shows, and its frets counted from the nut.
///
/// GuitarScore fix: Guitar Pro counts them from the diagram's base fret (0 is an open string
/// all the same), which left the grid of every shape up the neck empty. Files GuitarScore
/// wrote before count them from the nut; they lack `barsStates`, and no fret is below the
/// base.
fn diagram_frets(diagram: &Diagram) -> (u8, Vec<(u8, i8)>) {
    let base = diagram.base_fret.clamp(0, 99);
    let mut held = diagram.frets.iter().filter(|fret| fret.fret > 0);
    let from_nut = diagram.bars_states.is_none() && held.all(|fret| fret.fret >= base);
    let (first, added) = match base {
        0 => (0, 0),
        base if from_nut => (base, 0),
        base => (base.saturating_add(1), base),
    };
    let frets = diagram.frets.iter().filter_map(|own| {
        let fret = match own.fret {
            fret if fret > 0 => fret.saturating_add(added),
            fret => fret,
        };
        Some((u8::try_from(own.string).ok()?, i8::try_from(fret).ok()?))
    });
    (u8::try_from(first).unwrap_or(0), frets.collect())
}

/// The chord diagrams of a GP7 track's staves, by their id.
fn extract_diagrams(track: &Track) -> HashMap<i32, ChordDiagram> {
    let mut diagrams = HashMap::new();
    let mut properties = Vec::new();
    if let Some(props) = &track.properties {
        properties.push(&props.properties);
    }
    if let Some(staves) = &track.staves {
        for staff in &staves.staves {
            if let Some(props) = &staff.properties {
                properties.push(&props.properties);
            }
        }
    }
    for props in properties {
        for property in props {
            if property.name != "DiagramCollection" {
                continue;
            }
            let Some(items) = &property.items else {
                continue;
            };
            for item in &items.items {
                let Some(diagram) = &item.diagram else {
                    continue;
                };
                let (base_fret, frets) = diagram_frets(diagram);
                let positions = diagram.fingering.iter().flat_map(|own| &own.positions);
                let mut fingers: Vec<_> = positions
                    .filter_map(|own| {
                        let string = u8::try_from(own.string).ok()?;
                        Some((string, diagram_finger(&own.finger)?))
                    })
                    .collect();
                // Guitar Pro lists them by finger; by string, as they are written back.
                fingers.sort_by_key(|(string, _)| *string);
                let hidden = |name: &str| {
                    let mut shown = diagram.shown.iter();
                    shown.any(|own| own.name == name && own.value == "false")
                };
                diagrams.insert(
                    item.id,
                    ChordDiagram {
                        name: item.name.clone(),
                        string_count: u8::try_from(diagram.string_count).unwrap_or(0),
                        fret_count: u8::try_from(diagram.fret_count).unwrap_or(0),
                        base_fret,
                        frets,
                        show_fingers: !hidden("ShowFingering") && !fingers.is_empty(),
                        fingers,
                        // A chord typed by its name alone has a diagram without any string.
                        hide_grid: hidden("ShowDiagram") || diagram.frets.is_empty(),
                        hide_name: hidden("ShowName"),
                    },
                );
            }
        }
    }
    diagrams
}

#[cfg(test)]
mod design_tests;
#[cfg(test)]
mod display_tests;
#[cfg(test)]
mod effect_tests;
#[cfg(test)]
mod fidelity_tests;
mod helpers;
pub(crate) use helpers::dynamic_to_velocity;
#[cfg(test)]
mod lyrics_tests;
mod notes;
#[cfg(test)]
mod page_tests;
#[cfg(test)]
mod section_tests;
#[cfg(test)]
mod sounds_tests;
#[cfg(test)]
mod staves_tests;
#[cfg(test)]
mod tuning_tests;
#[cfg(test)]
mod vibrato_tests;

use beats::convert_beat;
pub(crate) use beats::{convert_trills, flip_note_strings, tremolo_text};
use helpers::*;
pub(crate) use helpers::{
    CHORUS_PROPERTY, REVERB_PROPERTY, SLASH_PROPERTY, SYMBOL_PROPERTY, build_note_bend,
    build_whammy_effect, extract_symbol,
};
pub(crate) use notes::finger_name;
use notes::{convert_note, slap_of};

// ---------------------------------------------------------------------------
// Main conversion
// ---------------------------------------------------------------------------

impl SongGpifOps for Song {
    fn read_gpif(&mut self, gpif: &Gpif) {
        // 1. Metadata
        self.name = gpif.score.title.clone();
        self.subtitle = gpif.score.sub_title.clone();
        self.artist = gpif.score.artist.clone();
        self.album = gpif.score.album.clone();
        // GuitarScore fix: use the same fields as the GP3-5 reader (`writer` is the tab
        // author, `instructions` the instructions); `writer` used to receive the composer.
        self.words = gpif.score.words.clone();
        self.author = gpif.score.music.clone();
        if !gpif.score.words_and_music.is_empty() {
            if self.words.is_empty() {
                self.words = gpif.score.words_and_music.clone();
            }
            if self.author.is_empty() {
                self.author = gpif.score.words_and_music.clone();
            }
        }
        self.writer = gpif.score.tabber.clone();
        self.copyright = gpif.score.copyright.clone();
        self.instructions = gpif.score.instructions.clone();
        // GuitarScore addition: the words-and-music credit and the page header and footer
        // templates, kept so a save writes them back exactly.
        self.words_and_music = gpif.score.words_and_music.clone();
        self.first_page_header = gpif.score.first_page_header.clone();
        self.first_page_footer = gpif.score.first_page_footer.clone();
        self.page_header = gpif.score.page_header.clone();
        self.page_footer = gpif.score.page_footer.clone();
        // Notices
        self.score_systems_layout = gpif.score.score_systems_layout.clone();
        self.score_systems_default = gpif.score.score_systems_default.clone();
        self.multi_voice = gpif.score.multi_voice.trim().starts_with('1');
        // Every line as written, empty ones included (also the last: `lines()` would drop
        // it, so a note ending in an empty line lost a line on each save).
        if !gpif.score.notices.is_empty() {
            self.notice = gpif
                .score
                .notices
                .split('\n')
                .map(|line| line.strip_suffix('\r').unwrap_or(line).to_owned())
                .collect();
        }

        // 2. Tempo from MasterTrack automations
        self.gpif_tempo_text = None;
        self.hide_tempo = false;
        if let Some(automations) = &gpif.master_track.automations {
            for auto in &automations.automations {
                if auto.automation_type == "Tempo" && auto.bar == 0 {
                    // GuitarScore fix: a later change in the first bar is not the song's.
                    if auto.position > 0.0 {
                        continue;
                    }
                    // GuitarScore addition: the tempo's name (`<Text>`), kept as written,
                    // and whether it is shown.
                    let name = automation_name(auto);
                    if !name.is_empty() {
                        self.gpif_tempo_text = Some(name);
                    }
                    self.hide_tempo = is_hidden(auto);
                    // An unreadable tempo counts as 120 BPM.
                    self.tempo = automation_tempo(auto)
                        .map_or(120, |tempo| clamp_i16(truncate_f64_to_i32(tempo)));
                }
            }
        }

        // 2a. GuitarScore addition: the master volume and pan (`I01_VolumeAndPan`).
        self.master_volume_pan = gpif
            .master_track
            .rse
            .as_ref()
            .and_then(|rse| rse.master.as_ref())
            .and_then(|master| {
                master
                    .effects
                    .iter()
                    .find(|effect| effect.id == MASTER_VOLUME_PAN)
            })
            .and_then(|effect| effect.parameters.as_deref())
            .and_then(master_volume_pan);
        // GuitarScore addition: Guitar Pro's whole master effect chain, kept so a save
        // writes every effect back (only volume and pan are used).
        self.gpif_master_effects = gpif
            .master_track
            .rse
            .as_ref()
            .and_then(|rse| rse.master.as_ref())
            .map(|master| {
                master
                    .effects
                    .iter()
                    .map(|effect| MasterEffectInfo {
                        id: effect.id.clone(),
                        by_pass: effect.by_pass.is_some(),
                        parameters: effect.parameters.clone(),
                        bypassed_automations: effect.bypassed_automations.clone(),
                        automations: effect
                            .automations
                            .as_ref()
                            .map(|wrapper| {
                                wrapper
                                    .automations
                                    .iter()
                                    .map(|automation| MasterAutomation {
                                        automation_type: automation.automation_type.clone(),
                                        linear: automation.linear.as_deref() == Some("true"),
                                        bar: automation.bar,
                                        position: automation.position,
                                        visible: automation.visible.as_deref() != Some("false"),
                                        text: automation
                                            .text
                                            .as_deref()
                                            .map(str::trim)
                                            .filter(|text| !text.is_empty())
                                            .map(str::to_owned),
                                        value: automation
                                            .value
                                            .as_ref()
                                            .and_then(|value| value.items.first())
                                            .map(|value| value.trim().to_owned())
                                            .unwrap_or_default(),
                                    })
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        // GuitarScore addition: GP8's audio tracks and Guitar Pro's score views, kept
        // verbatim.
        self.gpif_audio_tracks = gpif.audio_tracks_raw.clone();
        self.gpif_score_views = gpif.score_views_raw.clone();
        self.gpif_assets = gpif.assets_raw.clone();
        self.gpif_backing_track = gpif.backing_track_raw.clone();
        self.backing_track_enabled = gpif.backing_track.as_ref().and_then(|track| {
            match track.enabled.as_deref().map(str::trim) {
                Some("true") => Some(true),
                Some("false") => Some(false),
                _ => None,
            }
        });
        self.backing_track_frame_padding = gpif
            .backing_track
            .as_ref()
            .and_then(|track| track.frame_padding)
            .unwrap_or(0);

        self.anacrusis = gpif.master_track.anacrusis.is_some();

        // 2b. SyncPoint anchors (GP8 audio sync): musical position → audio
        // frame offset into the embedded backing track.
        self.sync_points.clear();
        if let Some(automations) = &gpif.master_track.automations {
            for auto in &automations.automations {
                if auto.automation_type != "SyncPoint" {
                    continue;
                }
                let Some(value) = &auto.value else { continue };
                let Some(bar_index) = value.bar_index else {
                    continue;
                };
                self.sync_points.push(SyncPoint {
                    bar: auto.bar,
                    position: auto.position,
                    bar_index,
                    bar_occurrence: value.bar_occurrence.unwrap_or(0),
                    modified_tempo: value.modified_tempo,
                    original_tempo: value.original_tempo,
                    frame_offset: value.frame_offset,
                });
            }
        }

        // 3. Build lookup maps
        let lookup = staves::Lookup {
            bars: gpif.bars.bars.iter().map(|b| (b.id, b)).collect(),
            voices: gpif.voices.voices.iter().map(|v| (v.id, v)).collect(),
            beats: gpif.beats.beats.iter().map(|b| (b.id, b)).collect(),
            notes: gpif.notes.notes.iter().map(|n| (n.id, n)).collect(),
            rhythms: gpif.rhythms.rhythms.iter().map(|r| (r.id, r)).collect(),
        };

        // 4. Measure Headers (MasterBars) — also collects per-track bar IDs
        self.measure_headers.clear();
        // A master bar lists one bar per staff: each track's staves take consecutive places
        // (`staves`). By track, by staff, by measure.
        let first_staff = staves::first_staves(&gpif.tracks.tracks);
        let staff_counts: Vec<usize> = gpif.tracks.tracks.iter().map(staves::staff_count).collect();
        let mut track_bar_ids: Vec<Vec<Vec<i32>>> = staff_counts
            .iter()
            .map(|&count| vec![Vec::new(); count])
            .collect();

        for (mh_idx, mb) in gpif.master_bars.master_bars.iter().enumerate() {
            let mut mh = MeasureHeader {
                number: u16::try_from(mh_idx.saturating_add(1)).unwrap_or(u16::MAX),
                ..Default::default()
            };

            // GuitarScore fix: the measure's feel (`<TripletFeel>`) was dropped.
            mh.triplet_feel = mb
                .triplet_feel
                .as_deref()
                .map_or(TripletFeel::None, TripletFeel::from_gpif_name);
            if mh_idx == 0 {
                self.triplet_feel = mh.triplet_feel.clone();
            }

            // Time signature
            if let Some((numerator, denominator)) = mb.time.split_once('/')
                && !denominator.contains('/')
            {
                // Values that do not fit are truncated, as before.
                mh.time_signature.numerator = low_i8(numerator.parse().unwrap_or(4));
                mh.time_signature.denominator.value = low_u16(denominator.parse().unwrap_or(4));
            }

            // Key signature
            if let Some(key) = &mb.key {
                mh.key_signature.key = low_i8(key.accidental_count);
                mh.key_signature.is_minor = key.mode == "Minor";
                mh.key_as_sharps = match key.transpose_as.as_deref() {
                    Some("Sharps") => Some((mh.key_signature.key, true)),
                    Some("Flats") => Some((mh.key_signature.key, false)),
                    _ => None,
                };
            }

            // Tempo at this bar (a change later in the bar goes on its beat, see `tempo`;
            // one at the very end is kept on the header, as written).
            if let Some(automations) = &gpif.master_track.automations {
                for auto in &automations.automations {
                    if auto.automation_type != "Tempo"
                        || usize::try_from(auto.bar).ok() != Some(mh_idx)
                    {
                        continue;
                    }
                    let Some(tempo) = automation_tempo(auto).map(truncate_f64_to_i32) else {
                        continue;
                    };
                    if auto.position >= 1.0 {
                        mh.end_tempos.push((auto.position, clamp_i16(tempo)));
                    } else if auto.position <= 0.0 {
                        mh.tempo = tempo;
                        mh.tempo_mark = automation_mark(auto);
                        mh.gradual_tempo = is_gradual(auto);
                        // The first bar's name and mark are the song's.
                        if mh_idx > 0 {
                            mh.tempo_name = automation_name(auto);
                            mh.hide_tempo = is_hidden(auto);
                        }
                    } else {
                        // Kept with its exact position so the save writes it back even
                        // where no beat starts (a ritardando that does not line up).
                        mh.push_mid_tempo(
                            (auto.position, clamp_i16(tempo), is_gradual(auto)),
                            (
                                automation_mark(auto),
                                is_hidden(auto),
                                automation_name(auto),
                            ),
                        );
                    }
                }
            }

            // Repeat
            if let Some(repeat) = &mb.repeat {
                mh.repeat_open = repeat.start == "true";
                if repeat.end == "true" {
                    // GPIF counts plays (2 for a plain repeat); the model counts repeats
                    // (jumps back), as GP3-5 do after reading.
                    mh.repeat_close = repeat.count.saturating_sub(1).clamp(1, 127) as i8;
                }
            }

            // Alternate endings (volta)
            if let Some(alt_str) = &mb.alternate_endings {
                let mut bitmask: u8 = 0;
                for tok in alt_str.split_whitespace() {
                    if let Ok(n) = tok.parse::<u8>()
                        && n > 0
                        && n <= 8
                    {
                        bitmask |= 1_u8 << n.saturating_sub(1);
                    }
                }
                mh.repeat_alternative = bitmask;
            }

            // Double bar
            mh.double_bar = mb.double_bar.is_some();

            // Marker (Section)
            if let Some(section) = &mb.section {
                // GuitarScore fix: Guitar Pro writes the text inside a CDATA block on its
                // own lines (`<Text>\n<![CDATA[Chorus]]>\n</Text>`), so the reader used to
                // keep the newlines around the title. When the text is written on lines,
                // strip that formatting (and the spaces around it). Text written inline
                // (our own export, and a GP3-5 title a save turned into one) keeps the
                // spaces the user typed.
                let text = section
                    .text
                    .as_deref()
                    .map(section_text)
                    .filter(|text| !text.trim().is_empty());
                let letter = section
                    .letter
                    .as_deref()
                    .map(section_text)
                    .filter(|letter| !letter.trim().is_empty());
                // GuitarScore writes a color with a section that has no name (GP3-5 have
                // such): it stays without one.
                let unnamed = if section.gs_color.is_some() {
                    ""
                } else {
                    "Section"
                };
                let title = text.or(letter).unwrap_or(unnamed);
                // GP6/7 GPIF XML does not include the marker color; GuitarScore writes one
                // in its own attribute.
                mh.marker = Some(Marker {
                    title: title.to_string(),
                    color: section.gs_color.unwrap_or(Marker::DEFAULT_COLOR),
                    // Kept as written, an empty one too (Guitar Pro writes one on every
                    // section).
                    letter: section
                        .letter
                        .as_deref()
                        .map(|letter| letter.trim().to_owned()),
                    ..Marker::default()
                });
            }

            // Fermatas
            if let Some(fermatas_w) = &mb.fermatas {
                for f in &fermatas_w.fermatas {
                    let ftype = f.fermata_type.as_deref().unwrap_or("Medium").to_string();
                    let offset = f.offset.as_deref().unwrap_or("").to_string();
                    let length = f.length.as_deref().unwrap_or("").trim().to_string();
                    mh.fermatas.push((ftype, offset, length));
                }
            }

            // Free time
            mh.free_time = mb.free_time.is_some();

            // GuitarScore addition: Guitar Pro's layout properties (the design mode's
            // song-wide bar scale, beaming rules) are kept, so a save does not lose them.
            mh.x_properties = xproperties(mb.x_properties.as_ref());

            // Directions
            // GuitarScore fix: every target and jump is kept (was one, the target winning).
            if let Some(dirs) = &mb.directions {
                for name in dirs.targets.iter().chain(&dirs.jumps) {
                    if let Some(sign) = parse_direction_sign(name.trim())
                        && !mh.directions.contains(&sign)
                    {
                        mh.directions.push(sign);
                    }
                }
            }

            // Per-track bar IDs
            let bar_ids = parse_ids(&mb.bars);
            for (track_ids, &first) in track_bar_ids.iter_mut().zip(&first_staff) {
                for (offset, ids) in track_ids.iter_mut().enumerate() {
                    // A missing entry is an empty bar, so the staff's later bars stay in place.
                    let at = first.saturating_add(offset);
                    ids.push(bar_ids.get(at).copied().unwrap_or(-1));
                }
            }

            self.measure_headers.push(mh);
        }

        // A damaged file can point a tempo automation past the last bar; keep it so a save
        // writes it back instead of dropping it.
        self.orphan_tempos.clear();
        if let Some(automations) = &gpif.master_track.automations {
            for auto in &automations.automations {
                if auto.automation_type != "Tempo" {
                    continue;
                }
                let bar = usize::try_from(auto.bar).ok();
                if bar.is_some_and(|bar| bar < self.measure_headers.len()) {
                    continue;
                }
                let Some(tempo) = automation_tempo(auto) else {
                    continue;
                };
                self.orphan_tempos.push((
                    auto.bar,
                    auto.position,
                    clamp_i16(truncate_f64_to_i32(tempo)),
                ));
            }
        }

        // 5. Tracks
        self.tracks.clear();

        for (t_idx, g_track) in gpif.tracks.tracks.iter().enumerate() {
            let mut track = SongTrack {
                name: g_track.name.clone(),
                short_name: g_track.short_name.clone(),
                number: i32::try_from(t_idx.saturating_add(1)).unwrap_or(i32::MAX),
                ..Default::default()
            };

            // GuitarScore addition: the GP7 elements kept verbatim (the RSE sound and the
            // audio engine choice), so saving does not lose what Guitar Pro wrote there.
            if let Some(raw) = gpif.track_raw.get(t_idx) {
                track.gpif_sounds = raw.sounds.clone();
                track.gpif_audio_engine = raw.audio_engine.clone();
                track.gpif_playback = raw.playback.clone();
                // Both are settings of the track (GP5 has them too); the writer puts them back.
                let mut take = |name: &str| {
                    let before = track.gpif_playback.len();
                    track
                        .gpif_playback
                        .retain(|element| !element.trim_start().starts_with(name));
                    track.gpif_playback.len() < before
                };
                let (let_ring, brush) = (take("<LetRingThroughout"), take("<AutoBrush"));
                track.settings.auto_let_ring = let_ring;
                track.settings.auto_brush = brush;
                track.gpif_instrument_set = raw.instrument_set.clone();
                track.gpif_channel_strip = raw.channel_strip.clone();
            }

            // Color
            if let Some(color_str) = &g_track.color {
                let rgb: Vec<i32> = color_str
                    .split_whitespace()
                    .filter_map(|s| s.parse().ok())
                    .collect();
                if let [r, g, b] = rgb[..] {
                    track.color = r
                        .wrapping_mul(65536)
                        .wrapping_add(g.wrapping_mul(256))
                        .wrapping_add(b);
                }
            }

            // Tuning: GP6 track-level properties, GP7 staves
            // GuitarScore fix: `..Default::default()` above fills `strings` with E standard,
            // so the emptiness checks below never fired and the file's tuning was ignored.
            track.strings = Vec::new();
            let mut capo = None;
            let mut sends = (None, None);
            if let Some(props) = &g_track.properties {
                sends = extract_sends(&props.properties);
                track.strings = extract_tuning(&props.properties);
                track.tuning_label = extract_tuning_label(&props.properties);
                capo = extract_capo(&props.properties);
                track.symbol = extract_symbol(&props.properties);
                if let Some(slash) = extract_slash(&props.properties) {
                    track.settings.slash = slash;
                }
            }
            let diagrams = extract_diagrams(g_track);
            let mut numbered: Vec<(i32, ChordDiagram)> = diagrams
                .iter()
                .map(|(id, diagram)| (*id, diagram.clone()))
                .collect();
            numbered.sort_by_key(|(id, _)| *id);
            track.gpif_diagram_ids = numbered;
            if let Some(staves) = &g_track.staves
                && let Some(props) = staves
                    .staves
                    .first()
                    .and_then(|staff| staff.properties.as_ref())
                && let Some(slash) = extract_slash(&props.properties)
            {
                track.settings.slash = slash;
            }
            if (track.strings.is_empty() || capo.is_none())
                && let Some(staves) = &g_track.staves
            {
                for staff in &staves.staves {
                    if let Some(props) = &staff.properties {
                        if track.strings.is_empty() {
                            track.strings = extract_tuning(&props.properties);
                            track.tuning_label = extract_tuning_label(&props.properties);
                        }
                        if capo.is_none() {
                            capo = extract_capo(&props.properties);
                        }
                        if !track.strings.is_empty() && capo.is_some() {
                            break;
                        }
                    }
                }
            }
            if let Some(capo) = capo {
                track.offset = capo;
            }
            if track.strings.is_empty() {
                // GuitarScore: keep placeholder strings (the code base indexes them), but
                // record that the file has no tuning so it is neither shown nor written.
                track.strings = vec![(1, 64), (2, 59), (3, 55), (4, 50), (5, 45), (6, 40)];
                track.has_tuning = false;
            }

            // GuitarScore addition: the number of frets and the parts of the first staff's
            // properties GuitarScore does not model, from the first staff (GP7) or the
            // track's properties (GP6).
            let first_properties = g_track
                .staves
                .as_ref()
                .and_then(|staves| staves.staves.first())
                .and_then(|staff| staff.properties.as_ref())
                .map(|properties| properties.properties.as_slice())
                .or_else(|| {
                    g_track
                        .properties
                        .as_ref()
                        .map(|properties| properties.properties.as_slice())
                });
            let first_name = g_track
                .staves
                .as_ref()
                .and_then(|staves| staves.staves.first())
                .and_then(|staff| staff.properties.as_ref())
                .and_then(|properties| properties.name.as_deref())
                .or_else(|| {
                    g_track
                        .properties
                        .as_ref()
                        .and_then(|properties| properties.name.as_deref())
                });
            let libraries = gpif.staff_libraries.get(t_idx).cloned().unwrap_or_default();
            track.fret_count = first_properties
                .and_then(staves::extract_fret_count)
                .unwrap_or(24);
            track.staff_kept = staves::kept_staff(
                first_properties.unwrap_or(&[]),
                first_name,
                libraries.first().cloned().unwrap_or_default(),
            );

            // MIDI
            let mut channels = None;
            if let Some(gm) = &g_track.general_midi {
                if let Some(ch) = gm.primary_channel {
                    channels = Some((ch, gm.secondary_channel));
                    track.percussion_track = ch == 9;
                }
                track.midi_program_gpif = gm.program;
                if let Some(port) = gm.port {
                    track.port = low_u8(port);
                }
            }
            // GP7: the MIDI port and channels live in `<MidiConnection>` (or the older
            // `<MIDISettings>`); GP6 uses `<GeneralMidi>`.
            if g_track.general_midi.is_none()
                && let Some(connection) = g_track
                    .midi_connection
                    .as_ref()
                    .or(g_track.midi_settings.as_ref())
            {
                if let Some(ch) = connection.primary_channel {
                    channels = Some((ch, connection.secondary_channel));
                    track.percussion_track = ch == 9;
                }
                if let Some(port) = connection.port {
                    track.port = low_u8(port);
                }
            }
            // GuitarScore fix: the track's entry in the channel table is `port * 16 +
            // channel`, as in GP3-5 (the port was left out, so tracks on different ports
            // shared an entry); the entry keeps both channels the file names.
            let mut channel_pair = None;
            if let Some((primary, secondary)) = channels {
                // A negative channel wraps to a huge index, which writing refuses.
                track.channel_index = usize::try_from(primary)
                    .ok()
                    .filter(|&channel| channel < 16)
                    .map_or(usize::MAX, |channel| {
                        usize::from(track.port)
                            .saturating_mul(16)
                            .saturating_add(channel)
                    });
                channel_pair = Some((low_u8(primary), secondary.map(low_u8)));
            }

            // GP7: whether the track is soloed or muted.
            if let Some(state) = g_track.playback_state.as_deref() {
                let state = state.trim();
                track.solo = state == "Solo";
                track.mute = state == "Mute";
            }

            // GuitarScore: GP7 names the program in the track's first sound instead.
            if track.midi_program_gpif.is_none() {
                track.midi_program_gpif = g_track
                    .sounds
                    .as_ref()
                    .and_then(|s| s.sounds.first())
                    .and_then(|sound| sound.midi.as_ref())
                    .and_then(|midi| midi.program);
            }

            // GuitarScore addition: the track's sounds, as GP7 keeps them. The first is
            // the track's own sound; the others are the ones the song switches to.
            if let Some(sounds) = &g_track.sounds {
                track.sound_entries = sounds
                    .sounds
                    .iter()
                    .map(|sound| SoundEntry {
                        name: sound.name.clone().unwrap_or_default().trim().to_owned(),
                        path: sound.path.clone().unwrap_or_default().trim().to_owned(),
                        role: sound
                            .role
                            .clone()
                            .map(|role| role.trim().to_owned())
                            .filter(|role| !role.is_empty()),
                        program: sound.midi.as_ref().and_then(|midi| midi.program),
                    })
                    .collect();
            }

            // GuitarScore: instrument type and name (GP7). Drum kits are percussion even
            // when their MIDI channel is not 10 (GP7 stores channels elsewhere).
            if let Some(set) = &g_track.instrument_set {
                track.instrument_type = set.kind.clone();
                track.instrument_name = set.name.clone();
                if set.kind.as_deref() == Some("drumKit") {
                    track.percussion_track = true;
                }
            }

            // Transpose
            if let Some(tr) = &g_track.transpose {
                track.transpose_chromatic = tr.chromatic.unwrap_or(0);
                track.transpose_octave = tr.octave.unwrap_or(0);
                track.transpose_set = true;
            } else if let Some(semitones) = g_track
                .part_sounding
                .as_ref()
                .and_then(|sounding| sounding.transposition)
            {
                // GP6 has both in one number.
                track.transpose_chromatic = semitones % 12;
                track.transpose_octave = semitones / 12;
                track.transpose_set = true;
            }
            self.page_setup.concert_tone |= g_track.concert_tone == Some(true);
            if let Some(percent) = g_track.line_space {
                self.page_setup.line_space = percent;
            }

            // GP7: the mixer volume and pan are parameters of the RSE channel strip.
            let (volume, pan) = g_track
                .rse
                .as_ref()
                .and_then(|rse| rse.channel_strip.as_ref())
                .and_then(|strip| strip.parameters.as_deref())
                .map(mixer_from_parameters)
                .unwrap_or((None, None));
            apply_track_mix(&mut self.channels, track.channel_index, volume, pan);
            apply_track_sends(&mut self.channels, track.channel_index, sends);
            if let Some((primary, secondary)) = channel_pair
                && let Some(entry) = self.channels.get_mut(track.channel_index)
            {
                entry.channel = primary;
                entry.effect_channel = secondary.unwrap_or(primary);
            }

            // Every staff's bars, the first staff's on the track itself.
            let bar_ids = track_bar_ids.get(t_idx).map_or(&[][..], Vec::as_slice);
            let first_ids = bar_ids.first().map_or(&[][..], Vec::as_slice);
            track.measures =
                staves::measures(&lookup, &self.measure_headers, t_idx, first_ids, &diagrams);
            track.staves = staves::further_staves(
                &lookup,
                &self.measure_headers,
                t_idx,
                g_track,
                bar_ids,
                &diagrams,
                &libraries,
            );
            // GuitarScore addition: which kinds a track shows is said outside the GPIF, if at all
            // (`Content/PartConfiguration`); a grand staff is a keyboard's then.
            if !track.staves.is_empty() {
                track.settings.tablature = false;
            }
            track.bars_per_system = g_track.bars_per_system.filter(|bars| *bars > 0);
            // GuitarScore addition: the track's bars-per-line layout as written, and its
            // bypassed automations, so a save writes them back.
            track.gpif_systems_layout = g_track.systems_layout.clone();
            track.gpif_systems_default = g_track.systems_default.clone();
            track.gpif_bypassed_automations = g_track
                .rse
                .as_ref()
                .and_then(|rse| rse.channel_strip.as_ref())
                .and_then(|strip| strip.bypassed_automations.clone());
            apply_breaks(
                &mut track.measures,
                g_track.systems_layout.as_deref(),
                g_track.page_breaks.as_deref(),
            );
            // GuitarScore addition: a track's sound changes during the song are kept on
            // their bar. Those that name one of the track's sounds become switches, the
            // edited form the app shows, the score labels and a save writes; the rest stay
            // as raw changes, written back as read.
            for (bar, changes) in track_sound_changes(g_track, &self.measure_headers) {
                let (switches, raw): (Vec<_>, Vec<_>) = changes
                    .into_iter()
                    .map(|change| {
                        match crate::model::sound_of_automation(&track.sound_entries, &change.value)
                        {
                            Some(sound) => Ok(crate::model::SoundSwitch {
                                position: change.position,
                                sound,
                                value: Some(change.value),
                            }),
                            None => Err(change),
                        }
                    })
                    .partition(Result::is_ok);
                if let Some(measure) = track.measures.get_mut(bar) {
                    measure.sound_changes = raw.into_iter().filter_map(Result::err).collect();
                    measure.sound_switches = switches.into_iter().filter_map(Result::ok).collect();
                }
            }
            for (bar, marks) in track_pedals(g_track) {
                if let Some(measure) = track.measures.get_mut(bar) {
                    measure.pedals = marks;
                }
            }
            // GuitarScore addition: its volume and pan changes, on their bars.
            let strip = track.gpif_channel_strip.as_deref().unwrap_or_default();
            for (bar, point) in strip_points::points_of(strip) {
                if let Some(measure) = track.measures.get_mut(bar) {
                    measure.mix_points.push(point);
                }
            }
            self.tracks.push(track);
        }
        // GuitarScore fix: GPIF numbers strings from the lowest; the legacy model's string 1
        // is the highest (as its tuning list is, see `extract_tuning`).
        keep_read_against(&mut self.tracks, &self.measure_headers);
        flip_note_strings(&mut self.tracks);
        spread_shared_strings(&mut self.tracks);
        convert_trills(&mut self.tracks, false);
        // GuitarScore addition: tempo changes inside a bar go on their beats.
        let mid_bar: Vec<tempo::MidTempo> = gpif
            .master_track
            .automations
            .iter()
            .flat_map(|automations| &automations.automations)
            .filter(|auto| auto.automation_type == "Tempo" && auto.position > 0.0)
            .filter_map(|auto| {
                let tempo = automation_tempo(auto)?;
                Some(tempo::MidTempo {
                    bar: usize::try_from(auto.bar).ok()?,
                    position: f64::from(auto.position),
                    tempo: u16::try_from(truncate_f64_to_i32(tempo)).ok()?,
                    mark: automation_mark(auto),
                    gradual: is_gradual(auto),
                    hidden: is_hidden(auto),
                    name: automation_name(auto),
                })
            })
            .collect();
        tempo::place_mid_bar_tempos(self, &mid_bar);
        self.tempo_name = self.gpif_tempo_text.clone().unwrap_or_default();
        // GuitarScore: a grace beat becomes a grace note attached to its main note where
        // nothing is lost, as the editor works with attached grace notes. Writing turns
        // them back into grace beats (`Song::with_grace_beats`).
        self.fold_grace_beats();
        // The lyric lines as typed, from the first track that has any text.
        for (index, g_track) in gpif.tracks.tracks.iter().enumerate() {
            let Some(lyrics) = &g_track.lyrics else {
                continue;
            };
            let lines: Vec<(u8, u16, String)> = lyrics
                .lines
                .iter()
                .enumerate()
                .filter(|(_, line)| !line.text.trim().is_empty())
                .filter_map(|(number, line)| {
                    Some((
                        u8::try_from(number).ok()?,
                        u16::try_from(line.offset.max(0)).ok()?.saturating_add(1),
                        crate::io::lyric::lyric_text(&line.text),
                    ))
                })
                .collect();
            if lines.is_empty() {
                continue;
            }
            if self.lyrics.lines.is_empty() {
                self.lyrics.lines = lines;
                self.lyrics.track_choice = u8::try_from(index).unwrap_or(0);
            } else if let Some(track) = self.tracks.get_mut(index) {
                // GuitarScore addition: another track's typed lines are kept on it.
                track.gpif_lyrics = lines;
            }
        }
        // Without typed lines, the syllables on the beats tell the lyric track.
        if self.lyrics.lines.is_empty()
            && let Some(track) = self.tracks.iter().position(|track| {
                track.measures.iter().any(|measure| {
                    measure.voices.iter().any(|voice| {
                        voice
                            .beats
                            .iter()
                            .any(|beat| beat.lyrics.iter().any(|line| !line.is_empty()))
                    })
                })
            })
        {
            self.lyrics.track_choice = u8::try_from(track).unwrap_or(0);
        }
    }
}

/// The id of the master effect that holds the master volume and pan.
pub(crate) const MASTER_VOLUME_PAN: &str = "I01_VolumeAndPan";

/// GuitarScore addition: a track's sound changes, by bar, from its `Sound` automations:
/// the RSE sound it switches to and where in the bar. A hostile bar index or position is
/// dropped rather than written back somewhere else.
fn track_sound_changes(track: &Track, headers: &[MeasureHeader]) -> Vec<(usize, Vec<SoundChange>)> {
    let mut by_bar: Vec<(usize, Vec<SoundChange>)> = Vec::new();
    for wrapper in &track.automations {
        for automation in &wrapper.automations {
            if automation.automation_type != "Sound" {
                continue;
            }
            let Ok(bar) = usize::try_from(automation.bar) else {
                continue;
            };
            let Some(value) = automation
                .value
                .as_ref()
                .and_then(|value| value.items.first())
            else {
                continue;
            };
            let value = value.trim();
            if value.is_empty() || !automation.position.is_finite() {
                continue;
            }
            let change = SoundChange {
                position: crate::io::sound_places::fraction(automation.position, headers.get(bar)),
                value: value.to_owned(),
            };
            match by_bar.iter_mut().find(|(known, _)| *known == bar) {
                Some((_, changes)) => changes.push(change),
                None => by_bar.push((bar, vec![change])),
            }
        }
    }
    by_bar
}

/// The sustain pedal marks a track's automations write, by the bar they are in. The second
/// number of a mark's value says what the pedal does: 1 down, 3 up (2 holds it, which it
/// does anyway).
fn track_pedals(track: &Track) -> BTreeMap<usize, Vec<PedalMark>> {
    let mut by_bar: BTreeMap<usize, Vec<PedalMark>> = BTreeMap::new();
    let automations = track.automations.iter().flat_map(|list| &list.automations);
    for automation in automations.filter(|found| found.automation_type == "SustainPedal") {
        let value = automation.value.as_ref().and_then(|v| v.items.first());
        let down = match value.and_then(|value| value.split_whitespace().nth(1)) {
            Some("1") => true,
            Some("3") => false,
            _ => continue,
        };
        let Ok(bar) = usize::try_from(automation.bar) else {
            continue;
        };
        if automation.position.is_finite() {
            by_bar.entry(bar).or_default().push(PedalMark {
                position: automation.position.clamp(0.0, 1.0),
                down,
            });
        }
    }
    for marks in by_bar.values_mut() {
        // Up before down at one place: the pedal is pressed anew.
        marks.sort_by(|a, b| {
            let place = a.position.total_cmp(&b.position);
            place.then(a.down.cmp(&b.down))
        });
    }
    by_bar
}

/// The master volume and pan from `I01_VolumeAndPan`'s parameters (`volume pan`, each 0.0
/// to 1.0), or `None` if they are not two finite numbers.
fn master_volume_pan(text: &str) -> Option<(f32, f32)> {
    let mut values = text
        .split_whitespace()
        .map(|part| part.parse::<f32>().ok().filter(|v| v.is_finite()));
    let volume = values.next()??;
    let pan = values.next()??;
    Some((volume.clamp(0.0, 1.0), pan.clamp(0.0, 1.0)))
}

/// The mixer values in an RSE `<ChannelStrip><Parameters>` list: `(volume, pan)` as MIDI
/// values. Index 11 is the balance and index 12 the volume, each 0.0 to 1.0 (checked
/// against Guitar Pro 7 files and alphaTab's GPIF importer).
fn mixer_from_parameters(text: &str) -> (Option<i8>, Option<i8>) {
    let mut volume = None;
    let mut pan = None;
    for (index, part) in text.split_whitespace().enumerate() {
        if index != 11 && index != 12 {
            continue;
        }
        let Some(value) = part.parse::<f64>().ok().filter(|v| v.is_finite()) else {
            continue;
        };
        let midi = round_f64_to_i8(value.clamp(0.0, 1.0) * 127.0).clamp(0, 127);
        if index == 11 {
            pan = Some(midi);
        } else {
            volume = Some(midi);
        }
    }
    (volume, pan)
}

/// Puts the GuitarScore reverb and chorus sends into the track's channel (which
/// [`apply_track_mix`] has created).
fn apply_track_sends(
    channels: &mut [MidiChannel],
    index: usize,
    (reverb, chorus): (Option<i8>, Option<i8>),
) {
    if let Some(channel) = channels.get_mut(index) {
        if let Some(reverb) = reverb {
            channel.reverb = reverb;
        }
        if let Some(chorus) = chorus {
            channel.chorus = chorus;
        }
    }
}

/// Most MIDI channels a GPIF track may name; a corrupt index is ignored instead of
/// allocating a huge channel table. Guitar Pro has 4 ports of 16; a song may hold more
/// tracks than that.
const MAX_MIX_CHANNELS: usize = 256;

/// Puts the track's GP7 mixer values into the channel it plays on, creating the channel
/// entry when the file has none (GP7 files do not store a channel table).
fn apply_track_mix(
    channels: &mut Vec<MidiChannel>,
    index: usize,
    volume: Option<i8>,
    pan: Option<i8>,
) {
    if index >= MAX_MIX_CHANNELS {
        return;
    }
    while channels.len() <= index {
        channels.push(MidiChannel::default());
    }
    if let Some(channel) = channels.get_mut(index) {
        if let Some(volume) = volume {
            channel.volume = volume;
        }
        if let Some(pan) = pan {
            channel.balance = pan;
        }
    }
}

/// GuitarScore addition: Guitar Pro's systems layout (bars per line, `"4 4 3"`) as a line
/// break at the first bar of every line after the first, so the page is broken where
/// Guitar Pro breaks it; and the GuitarScore page breaks. Odd counts (0, unreadable) end
/// the list; when it runs out before the last bar, the rest is laid out freely.
fn apply_breaks(measures: &mut [Measure], systems: Option<&str>, pages: Option<&str>) {
    let mut at = 0_usize;
    for count in systems.unwrap_or_default().split_whitespace() {
        let Some(count) = count.parse::<usize>().ok().filter(|count| *count > 0) else {
            break;
        };
        at = at.saturating_add(count);
        match measures.get_mut(at) {
            Some(measure) => measure.line_break = LineBreak::Break,
            None => break,
        }
    }
    for index in pages.unwrap_or_default().split_whitespace() {
        if let Some(measure) = index
            .parse::<usize>()
            .ok()
            .filter(|index| *index > 0)
            .and_then(|index| measures.get_mut(index))
        {
            measure.line_break = LineBreak::Page;
        }
    }
}

/// GuitarScore addition: notes the open string and the transposition each kept pitch was
/// read against (strings still counted as GPIF counts them, the lowest first), so a save
/// writes the file's own spelling back only while they are unchanged.
fn keep_read_against(tracks: &mut [SongTrack], headers: &[MeasureHeader]) {
    for track in tracks {
        let transpose = track.notation_transpose();
        // Our older saves did not say how a string instrument is written, and
        // wrote its notes at pitch.
        let at_pitch = !track.transpose_set && transpose != 0;
        let drums = track.percussion_track;
        for staff in track.staves_mut() {
            for (index, measure) in staff.measures.iter_mut().enumerate() {
                let key = headers.get(index).map(|header| header.key_signature.key);
                for note in measure
                    .voices
                    .iter_mut()
                    .flat_map(|voice| &mut voice.beats)
                    .flat_map(|beat| &mut beat.notes)
                {
                    if let Some(kept) = note.gpif_pitch.as_deref_mut() {
                        // A drum has no open string, so its pitch counts on a drum track only.
                        kept.open = gpif_open_pitch(staff.strings, kept.string).filter(|_| !drums);
                        let own = at_pitch && kept.transposed == kept.concert;
                        kept.transpose = if own { 0 } else { transpose };
                        // A drum's pitch is the same in every key: it has no spelling.
                        kept.key = key.filter(|_| !drums);
                        // The older formats' way to say it, for a save to one of them.
                        let spelled = |swapped| {
                            crate::model::note::SpelledPitch::in_key(
                                kept.concert.midi(),
                                key.unwrap_or(0),
                                swapped,
                            )
                        };
                        note.swap_accidentals = !drums
                            && spelled(false) != kept.concert
                            && spelled(true) == kept.concert;
                    }
                }
            }
        }
    }
}

/// GuitarScore addition: the open pitch of GPIF string `string` (1 is the lowest) of a
/// staff whose `strings` start at the highest.
pub(crate) fn gpif_open_pitch(strings: &[(i8, i8)], string: i8) -> Option<i16> {
    let index = usize::try_from(string).ok()?.checked_sub(1)?;
    strings
        .iter()
        .rev()
        .nth(index)
        .map(|(_, pitch)| i16::from(*pitch))
}

/// GuitarScore fix: Guitar Pro lets two notes of one beat share a string: drum hits, whose
/// string means nothing, and a keyboard staff's held (tied) note beside a new one. The
/// model keeps one note per string (copy, paste and every edit find a note by its string),
/// so such a note moves to a free string: a drum hit to the lowest one, a pitched note to
/// one where it has the same pitch (its fret worked out again, its kept spelling with it).
/// A tied note keeps the string its pitch had in the beat before, so its tie holds. A beat
/// with more notes than free strings keeps the rest as they are.
fn spread_shared_strings(tracks: &mut [SongTrack]) {
    for track in tracks.iter_mut() {
        let drums = track.percussion_track;
        for staff in track.staves_mut() {
            let strings = staff.strings.to_vec();
            for voice in 0..staff
                .measures
                .iter()
                .map(|measure| measure.voices.len())
                .max()
                .unwrap_or(0)
            {
                // The notes of the voice's last beat, for ties.
                let mut before: Vec<Placed> = Vec::new();
                for measure in staff.measures.iter_mut() {
                    let Some(voice) = measure.voices.get_mut(voice) else {
                        continue;
                    };
                    for beat in &mut voice.beats {
                        if drums {
                            spread_hits(&mut beat.notes, &strings);
                        } else {
                            before = spread_pitched(&mut beat.notes, &strings, &before);
                        }
                    }
                }
            }
        }
    }
}

/// The open pitch of string `number` (1 is the highest).
fn open_of(strings: &[(i8, i8)], number: i8) -> Option<i32> {
    strings
        .iter()
        .find(|(string, _)| *string == number)
        .map(|(_, pitch)| i32::from(*pitch))
}

/// [`spread_shared_strings`] for a drum beat: a hit on a string an earlier hit holds moves
/// to the lowest string no other hit of the beat uses.
fn spread_hits(notes: &mut [crate::model::note::Note], strings: &[(i8, i8)]) {
    let count = i8::try_from(strings.len()).unwrap_or(i8::MAX).max(1);
    let read: Vec<i8> = notes.iter().map(|note| note.string).collect();
    let mut held: Vec<i8> = Vec::with_capacity(read.len());
    for (index, note) in notes.iter_mut().enumerate() {
        if held.contains(&note.string) {
            let later = read.get(index.saturating_add(1)..).unwrap_or_default();
            if let Some(free) =
                (1..=count).find(|string| !held.contains(string) && !later.contains(string))
            {
                note.string = free;
            }
        }
        held.push(note.string);
    }
}

/// Where [`spread_pitched`] put a note.
#[derive(Clone, Copy)]
struct Placed {
    pitch: i32,
    /// Its string in the file.
    written: i8,
    /// Its string now.
    string: i8,
}

/// [`spread_shared_strings`] for a pitched beat; `before` holds the notes of the voice's
/// beat before. Returns this beat's.
fn spread_pitched(
    notes: &mut [crate::model::note::Note],
    strings: &[(i8, i8)],
    before: &[Placed],
) -> Vec<Placed> {
    let written: Vec<i8> = notes.iter().map(|note| note.string).collect();
    // Each note's pitch and the string it gets.
    let mut plan: Vec<(Option<i32>, Option<i8>)> = notes
        .iter()
        .map(|note| {
            let pitch = open_of(strings, note.string)
                .map(|open| open.saturating_add(i32::from(note.value)));
            (pitch, None)
        })
        .collect();
    let taken = |plan: &[(Option<i32>, Option<i8>)], string: i8| {
        plan.iter().any(|(_, placed)| *placed == Some(string))
    };
    // Tied notes first, where the note they hold went.
    for (index, note) in notes.iter().enumerate() {
        let Some(pitch) = plan
            .get(index)
            .and_then(|(pitch, _)| *pitch)
            .filter(|_| note.kind == NoteType::Tie)
        else {
            continue;
        };
        let held = before
            .iter()
            .find(|held| held.pitch == pitch && held.written == note.string);
        if let Some(want) = held.map(|held| held.string)
            && !taken(&plan, want)
            && let Some(slot) = plan.get_mut(index)
        {
            slot.1 = Some(want);
        }
    }
    // The others on their own string while it is free.
    for (index, note) in notes.iter().enumerate() {
        let free = !taken(&plan, note.string);
        if let Some(slot) = plan.get_mut(index)
            && slot.1.is_none()
            && free
        {
            slot.1 = Some(note.string);
        }
    }
    // The rest on a free string where they keep their pitch, nearest their own.
    for (index, note) in notes.iter().enumerate() {
        let Some((Some(pitch), None)) = plan.get(index).copied() else {
            continue;
        };
        let own = note.string;
        let free = strings
            .iter()
            .filter(|(string, open)| {
                !taken(&plan, *string) && (0..=36).contains(&pitch.saturating_sub(i32::from(*open)))
            })
            .min_by_key(|(string, _)| i32::from(*string).saturating_sub(i32::from(own)).abs())
            .map_or(own, |(string, _)| *string);
        if let Some(slot) = plan.get_mut(index) {
            slot.1 = Some(free);
        }
    }
    let count = i8::try_from(strings.len()).unwrap_or(i8::MAX);
    for (note, plan) in notes.iter_mut().zip(&plan) {
        let (Some(pitch), Some(string)) = *plan else {
            continue;
        };
        if string == note.string {
            continue;
        }
        let Some(open) = open_of(strings, string) else {
            continue;
        };
        note.string = string;
        note.value = i16::try_from(pitch.saturating_sub(open)).unwrap_or(note.value);
        if let Some(kept) = note.gpif_pitch.as_deref_mut() {
            // GPIF counts strings from the lowest.
            kept.string = count.saturating_add(1).saturating_sub(string);
            kept.fret = note.value;
            kept.open = i16::try_from(open).ok();
        }
    }
    notes
        .iter()
        .zip(&plan)
        .zip(written)
        .filter_map(|((note, (pitch, _)), written)| {
            Some(Placed {
                pitch: (*pitch)?,
                written,
                string: note.string,
            })
        })
        .collect()
}

#[cfg(test)]
mod shared_string_tests {
    use super::spread_pitched;
    use crate::model::NoteType;
    use crate::model::note::Note;

    /// A bass-like staff: strings 1 (G2, 43) to 4 (E1, 28).
    const STRINGS: [(i8, i8); 4] = [(1, 43), (2, 38), (3, 33), (4, 28)];

    fn note(string: i8, fret: i16, kind: NoteType) -> Note {
        Note {
            string,
            value: fret,
            kind,
            ..Note::default()
        }
    }

    fn pitch(note: &Note) -> i32 {
        let open = STRINGS
            .iter()
            .find(|(string, _)| *string == note.string)
            .map_or(0, |(_, open)| i32::from(*open));
        open.saturating_add(i32::from(note.value))
    }

    #[test]
    fn a_held_note_beside_new_ones_on_its_string_keeps_its_pitch_and_its_tie() {
        // As a keyboard staff written by Guitar Pro: a held A (string 3, fret 2) tied over
        // three beats while new notes come on the same string.
        let mut beats = vec![
            vec![note(3, 2, NoteType::Normal)],
            vec![note(3, 4, NoteType::Normal), note(3, 2, NoteType::Tie)],
            vec![note(3, 5, NoteType::Normal), note(3, 2, NoteType::Tie)],
            vec![note(3, 2, NoteType::Tie), note(3, 9, NoteType::Normal)],
        ];
        let heard: Vec<Vec<i32>> = beats
            .iter()
            .map(|beat| beat.iter().map(pitch).collect())
            .collect();
        let mut before = Vec::new();
        for beat in &mut beats {
            before = spread_pitched(beat, &STRINGS, &before);
        }
        for (beat, pitches) in beats.iter().zip(&heard) {
            // Every pitch stays, one note per string.
            assert_eq!(&beat.iter().map(pitch).collect::<Vec<_>>(), pitches);
            let mut strings: Vec<i8> = beat.iter().map(|note| note.string).collect();
            strings.dedup();
            assert_eq!(strings.len(), beat.len(), "{beat:?}");
        }
        // The held A stays on string 3 throughout, so its tie holds.
        for beat in &beats {
            let held = beat.iter().find(|note| pitch(note) == 35).expect("the A");
            assert_eq!(held.string, 3);
        }
    }
}
