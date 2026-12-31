//! Writing the song as GPIF XML (GP6 and GP7+): the song, master bars and tracks here;
//! beats in [`beats`], notes in [`notes`], value conversions in [`helpers`].

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::io::Beat;
use crate::io::Note;
use crate::io::Song;
use crate::io::*;
use crate::io::{FORTE, GP_BEND_SEMITONE, MIN_VELOCITY, VELOCITY_INCREMENT};
use fraction::ToPrimitive;

mod beats;
#[cfg(test)]
mod channel_strip_tests;
mod gm_sounds;
mod gm_sounds_rse;
mod helpers;
pub(crate) mod instrument;
mod notes;
#[cfg(test)]
mod repeat_tests;
mod share;
mod tempo;
#[cfg(test)]
mod text_tests;
mod ties;

use beats::*;
use helpers::*;
use notes::*;
use ties::TieOrigins;

/// One bar to write: its id, voices, simile mark, clef and Guitar Pro's layout properties.
struct BarXml {
    id: i32,
    voices: String,
    simile: Option<String>,
    clef: &'static str,
    /// The bar's octave sign (Guitar Pro's `clefOttava`), kept as written.
    ottava: Option<String>,
    properties: Vec<XProperty>,
}

/// The General MIDI name of `program` (0-based), as a sound is named after its program.
pub(crate) fn program_name(program: i32) -> &'static str {
    gm_sounds::gm_sound(program, false).name
}

pub(crate) trait SongGpifExportOps {
    /// Serialize this `Song` to a GPIF XML string (GP6 flavour).
    fn write_gpif_xml(&self) -> GpResult<String>;
}

// ---------------------------------------------------------------------------
// Main implementation
// ---------------------------------------------------------------------------

impl SongGpifExportOps for Song {
    fn write_gpif_xml(&self) -> GpResult<String> {
        // GuitarScore fix: GPIF numbers strings from the lowest; convert a copy.
        let mut flipped = self.clone();
        gpif_import::convert_trills(&mut flipped.tracks, true);
        gpif_import::flip_note_strings(&mut flipped.tracks);
        // More ports than Guitar Pro has only for more tracks than fit its four (each
        // port's drum channel aside).
        let full = flipped.tracks.len() > CHANNEL_TABLE.saturating_sub(MIDI_PORTS);
        flipped.fit_channels(if full { 16 } else { MIDI_PORTS });
        flipped.write_gpif_xml_in_gpif_string_order()
    }
}

/// The original `write_gpif_xml`; expects note strings already in GPIF order.
trait WriteGpifInGpifStringOrder {
    fn write_gpif_xml_in_gpif_string_order(&self) -> GpResult<String>;
}

impl WriteGpifInGpifStringOrder for Song {
    fn write_gpif_xml_in_gpif_string_order(&self) -> GpResult<String> {
        let mut xml = String::new();
        xml.push_str("<?xml version=\"1.0\" encoding=\"utf-8\"?><GPIF>");

        // Score. Free text goes in CDATA, as Guitar Pro writes it: Guitar Pro 7 shows
        // plain text in these fields but drops it when it saves the file again.
        xml.push_str("<Score>");
        xml.push_str(&format!("<Title>{}</Title>", cdata(&self.name)));
        xml.push_str(&format!("<SubTitle>{}</SubTitle>", cdata(&self.subtitle)));
        xml.push_str(&format!("<Artist>{}</Artist>", cdata(&self.artist)));
        xml.push_str(&format!("<Album>{}</Album>", cdata(&self.album)));
        xml.push_str(&format!("<Words>{}</Words>", cdata(&self.words)));
        xml.push_str(&format!("<Music>{}</Music>", cdata(&self.author)));
        // GuitarScore addition: the words-and-music credit as written.
        xml.push_str(&format!(
            "<WordsAndMusic>{}</WordsAndMusic>",
            cdata(&self.words_and_music)
        ));
        xml.push_str(&format!(
            "<Copyright>{}</Copyright>",
            cdata(&self.copyright)
        ));
        xml.push_str(&format!("<Tabber>{}</Tabber>", cdata(&self.writer)));
        xml.push_str(&format!(
            "<Instructions>{}</Instructions>",
            cdata(&self.instructions)
        ));
        let notices = self.notice.join("\n");
        xml.push_str(&format!("<Notices>{}</Notices>", cdata(&notices)));
        // GuitarScore addition: the page header and footer templates (HTML in CDATA), kept
        // so a save does not lose them; Guitar Pro writes them, empty ones included.
        for (name, template) in [
            ("FirstPageHeader", &self.first_page_header),
            ("FirstPageFooter", &self.first_page_footer),
            ("PageHeader", &self.page_header),
            ("PageFooter", &self.page_footer),
        ] {
            xml.push_str(&format!("<{name}>{}</{name}>", cdata(template)));
        }
        // The multitrack view's bars per line, as the file had them.
        if let Some(default) = &self.score_systems_default {
            xml.push_str(&format!(
                "<ScoreSystemsDefaultLayout>{}</ScoreSystemsDefaultLayout>",
                escape_xml(default)
            ));
        }
        if let Some(layout) = &self.score_systems_layout {
            xml.push_str(&format!(
                "<ScoreSystemsLayout>{}</ScoreSystemsLayout>",
                escape_xml(layout)
            ));
        }
        // Guitar Pro's own spelling, with the `>`.
        let multi_voice = if self.multi_voice { "1>" } else { "0>" };
        xml.push_str(&format!("<MultiVoice>{multi_voice}</MultiVoice>"));
        xml.push_str("</Score>");

        // MasterTrack
        let num_tracks = self.tracks.len();
        let track_ids: Vec<String> = (0..num_tracks).map(|i| i.to_string()).collect();
        xml.push_str("<MasterTrack>");
        if self.anacrusis {
            xml.push_str("<Anacrusis />");
        }
        xml.push_str(&format!("<Tracks>{}</Tracks>", track_ids.join(" ")));
        xml.push_str("<Automations>");
        self.write_tempo_automations(&mut xml);
        // GuitarScore addition: GP8's audio sync anchors, written back as read (they tie
        // the score to the embedded backing track).
        for sync in &self.sync_points {
            let mut value = format!(
                "<BarIndex>{}</BarIndex><BarOccurrence>{}</BarOccurrence>",
                sync.bar_index, sync.bar_occurrence
            );
            if let Some(tempo) = sync.modified_tempo {
                value.push_str(&format!("<ModifiedTempo>{tempo}</ModifiedTempo>"));
            }
            if let Some(tempo) = sync.original_tempo {
                value.push_str(&format!("<OriginalTempo>{tempo}</OriginalTempo>"));
            }
            if let Some(offset) = sync.frame_offset {
                value.push_str(&format!("<FrameOffset>{offset}</FrameOffset>"));
            }
            xml.push_str(&format!(
                "<Automation><Type>SyncPoint</Type><Linear>false</Linear><Bar>{}</Bar><Position>{}</Position><Visible>true</Visible><Value>{value}</Value></Automation>",
                sync.bar, sync.position
            ));
        }
        xml.push_str("</Automations>");
        // GuitarScore addition: Guitar Pro's master effect chain, every effect written back
        // as it was read; the volume and pan one comes from the model so a change is saved.
        let mut master_effects = String::new();
        for effect in &self.gpif_master_effects {
            let volume_pan = if effect.id == gpif_import::MASTER_VOLUME_PAN {
                self.master_volume_pan
            } else {
                None
            };
            master_effects.push_str(&master_effect_xml(effect, volume_pan));
        }
        if let Some((volume, pan)) = self.master_volume_pan
            && !self
                .gpif_master_effects
                .iter()
                .any(|effect| effect.id == gpif_import::MASTER_VOLUME_PAN)
        {
            master_effects.push_str(&format!(
                "<Effect id=\"{}\"><Parameters>{} {}</Parameters></Effect>",
                gpif_import::MASTER_VOLUME_PAN,
                volume.clamp(0.0, 1.0),
                pan.clamp(0.0, 1.0)
            ));
        }
        if !master_effects.is_empty() {
            xml.push_str(&format!("<RSE><Master>{master_effects}</Master></RSE>"));
        }
        xml.push_str("</MasterTrack>");
        // GuitarScore addition: GP8's backing-track timeline, kept verbatim.
        if let Some(backing_track) = &self.gpif_backing_track {
            xml.push_str(backing_track);
        }

        // Tracks
        xml.push_str("<Tracks>");
        // The chord diagrams of each track, in one collection per track (GPIF references
        // them by id from the beats).
        // Each track's diagrams with the ids the file gave them, a newly used one after
        // them; and whether any is new (then the staff's own collection is written anew).
        let numbered: Vec<(Vec<(i32, ChordDiagram)>, bool)> =
            self.tracks.iter().map(numbered_diagrams).collect();
        let track_diagrams: Vec<&[(i32, ChordDiagram)]> = numbered
            .iter()
            .map(|(diagrams, _)| diagrams.as_slice())
            .collect();
        for (t_idx, track) in self.tracks.iter().enumerate() {
            // GuitarScore addition: page breaks, which Guitar Pro does not have.
            let page_breaks: Vec<String> = track
                .measures
                .iter()
                .enumerate()
                .filter(|(index, measure)| *index > 0 && measure.line_break == LineBreak::Page)
                .map(|(index, _)| index.to_string())
                .collect();
            xml.push_str(&format!("<Track id=\"{t_idx}\""));
            if !page_breaks.is_empty() {
                xml.push_str(&format!(" gsPageBreaks=\"{}\"", page_breaks.join(" ")));
            }
            // GuitarScore addition: concert tone, on the first track for the song.
            if t_idx == 0 && self.page_setup.concert_tone {
                xml.push_str(" gsConcertTone=\"true\"");
            }
            if t_idx == 0 && self.page_setup.line_space != 0 {
                let percent = self.page_setup.line_space;
                xml.push_str(&format!(" gsLineSpace=\"{percent}\""));
            }
            // GuitarScore addition: the most bars per line.
            if let Some(bars) = track.bars_per_system {
                xml.push_str(&format!(" gsBarsPerSystem=\"{bars}\""));
            }
            xml.push('>');
            xml.push_str(&format!("<Name>{}</Name>", cdata(&track.name)));
            xml.push_str(&format!(
                "<ShortName>{}</ShortName>",
                cdata(&track.short_name)
            ));
            let r = (track.color >> 16) & 0xFF;
            let g = (track.color >> 8) & 0xFF;
            let b = track.color & 0xFF;
            xml.push_str(&format!("<Color>{r} {g} {b}</Color>"));
            // GuitarScore addition: line (and page) breaks as Guitar Pro's systems layout,
            // the bars of each line; without breaks Guitar Pro lays the track out itself.
            // An empty or unchanged layout is written back exactly as the file had it.
            let derived = systems_layout(&track.measures);
            let layout = match (&derived, &track.gpif_systems_layout) {
                (Some(derived), Some(original)) if derived == original => Some(original.clone()),
                (Some(derived), _) => Some(derived.clone()),
                // No break in the model: keep the file's own layout only when it has no
                // break either (an empty one, or one that just ends); otherwise the breaks
                // were removed and writing the old layout would put them back.
                (None, Some(original)) if !layout_implies_break(original, track.measures.len()) => {
                    Some(original.clone())
                }
                _ => None,
            };
            if let Some(layout) = layout {
                let default = track.gpif_systems_default.as_deref().unwrap_or("4");
                xml.push_str(&format!(
                    "<SystemsDefautLayout>{}</SystemsDefautLayout><SystemsLayout>{}</SystemsLayout>",
                    escape_xml(default),
                    escape_xml(&layout)
                ));
            }
            // GuitarScore addition: Guitar Pro's per-track playback settings (its icon,
            // palm-mute strength, playing style, ...), kept exactly as the file had them.
            let stringed = track.has_tuning && !track.percussion_track;
            if !track.gpif_playback.is_empty() {
                let mut use_one = track
                    .gpif_playback
                    .iter()
                    .any(|element| element.contains("UseOneChannelPerString"));
                for element in &track.gpif_playback {
                    // Guitar Pro writes this before the icon for every stringed track;
                    // older GuitarScore saves lack it, and its RSE guitar wants per-string
                    // channels.
                    if stringed && !use_one && element.trim_start().starts_with("<IconId") {
                        xml.push_str("<UseOneChannelPerString/>");
                        use_one = true;
                    }
                    xml.push_str(element);
                }
                if stringed && !use_one {
                    xml.push_str("<UseOneChannelPerString/>");
                }
            }
            // GuitarScore addition: a track without Guitar Pro's sound gets the playing
            // style and icon Guitar Pro gives its program (without them it shows a "?").
            if track.gpif_playback.is_empty() && track.gpif_sounds.is_none() {
                let sound = gm_sounds::gm_sound(track_program(self, track), track.percussion_track);
                xml.push_str(&format!("<PlayingStyle>{}</PlayingStyle>", sound.style));
                if stringed {
                    xml.push_str("<UseOneChannelPerString/>");
                }
                xml.push_str(&format!("<IconId>{}</IconId>", sound.icon));
            }
            // GuitarScore addition: the instrument and its articulation table, as read or
            // as Guitar Pro writes it (without the table Guitar Pro 7 shows no notes).
            xml.push_str(&instrument::Instrument::of(track, track_program(self, track)).set_xml);
            xml.push_str("<Properties>");
            if let Some(diagrams) = track_diagrams.get(t_idx)
                && !diagrams.is_empty()
            {
                xml.push_str(&diagram_collection_xml(diagrams));
            }
            // GuitarScore addition: the channel's reverb and chorus sends. GP7 has no
            // per-track send (its reverb is an RSE effect), so they are written as named
            // properties, and only when set, so untouched songs are written as before.
            let sends = self
                .channels
                .get(track.channel_index)
                .map_or((0, 0), |channel| (channel.reverb, channel.chorus));
            for (name, value) in [
                (gpif_import::REVERB_PROPERTY, sends.0),
                (gpif_import::CHORUS_PROPERTY, sends.1),
            ] {
                if value > 0 {
                    xml.push_str(&format!(
                        "<Property name=\"{name}\"><Number>{}</Number></Property>",
                        value.clamp(0, 127)
                    ));
                }
            }
            // GuitarScore addition: the app's instrument symbol, when the user chose one.
            if let Some(symbol) = track.symbol.as_deref() {
                xml.push_str(&format!(
                    "<Property name=\"{}\"><Text>{}</Text></Property>",
                    gpif_import::SYMBOL_PROPERTY,
                    escape_xml(symbol)
                ));
            }
            // GuitarScore addition: the slash-notation switch (GP7's PartConfiguration
            // bit only means its alternative staff style, so keep this separately).
            if track.settings.slash {
                xml.push_str(&format!(
                    "<Property name=\"{}\"><Number>1</Number></Property>",
                    gpif_import::SLASH_PROPERTY
                ));
            }
            // GuitarScore addition: the capo fret (GP6/GP7 store it as a staff property),
            // and the tuning (only a tuning the file had, see `Track::has_tuning`).
            xml.push_str(&staff_properties(
                &track.strings,
                track.has_tuning,
                track.tuning_label.as_deref(),
                track.offset,
            ));
            xml.push_str("</Properties>");
            // GuitarScore addition: a track with several staves (a piano's treble and bass)
            // lists each with its own capo and tuning; every track is written this way, as
            // Guitar Pro 7 writes it, also a one-staff one (whose staff block holds what
            // the model does not: the fret count, a partial capo, the tuning's name,
            // instrument and flats, and the chord and diagram libraries). The track-level
            // properties above stay for Guitar Pro 6.
            // The file's chord libraries as written, while they hold every diagram the beats
            // use; with a new one, the staff's diagram collection is written from the
            // numbering above (the other libraries refer to the same ids).
            let new_diagrams = numbered.get(t_idx).is_some_and(|(_, new)| *new);
            let libraries = |kept: &StaffKept, first: bool| -> Vec<String> {
                if !new_diagrams {
                    return kept.chord_libraries.clone();
                }
                let mut libraries: Vec<String> = kept
                    .chord_libraries
                    .iter()
                    .filter(|library| !library.contains("name=\"DiagramCollection\""))
                    .cloned()
                    .collect();
                if first && let Some(diagrams) = track_diagrams.get(t_idx) {
                    libraries.insert(0, diagram_collection_xml(diagrams));
                }
                libraries
            };
            xml.push_str("<Staves><Staff><Properties>");
            xml.push_str(&staff_block_properties(
                &track.strings,
                track.has_tuning,
                track.tuning_label.as_deref(),
                track.offset,
                track.fret_count,
                &track.staff_kept,
                &libraries(&track.staff_kept, true),
            ));
            xml.push_str("</Properties></Staff>");
            for staff in &track.staves {
                xml.push_str("<Staff><Properties>");
                xml.push_str(&staff_block_properties(
                    &staff.strings,
                    staff.has_tuning,
                    staff.tuning_label.as_deref(),
                    staff.offset,
                    staff.fret_count,
                    &staff.kept,
                    &libraries(&staff.kept, false),
                ));
                xml.push_str("</Properties></Staff>");
            }
            xml.push_str("</Staves>");
            // The track's sound: GP7 reads the program from `GeneralMidi` here and the
            // mixer from the RSE channel strip; GP3-5 keep both in the song's channel
            // table, so fall back to the channel (a save from those formats would
            // otherwise silently reset the program, volume and pan).
            let channel = self.channels.get(track.channel_index);
            let program = track_program(self, track);
            let volume = midi_value(channel.map(|channel| channel.volume), 104);
            let pan = midi_value(channel.map(|channel| channel.balance), 64);
            xml.push_str("<GeneralMidi>");
            xml.push_str(&format!("<Program>{program}</Program>"));
            xml.push_str(&format!("<Port>{}</Port>", track.port));
            let (primary, secondary) = midi_channels(channel, track);
            xml.push_str(&format!("<PrimaryChannel>{primary}</PrimaryChannel>"));
            xml.push_str(&format!("<SecondaryChannel>{secondary}</SecondaryChannel>"));
            xml.push_str("</GeneralMidi>");
            // Always, as Guitar Pro does: a guitar without it would be read as written at
            // pitch.
            let (chromatic, octave) = track.notation_transposition();
            xml.push_str(&format!(
                "<Transpose><Chromatic>{chromatic}</Chromatic><Octave>{octave}</Octave></Transpose>"
            ));
            // GuitarScore addition: the track's mixer and playback state in the places
            // Guitar Pro 7 reads them (volume and pan are RSE channel-strip parameters).
            // A GP7 file's whole strip is kept (its other 14 parameters and automation
            // points), with only its volume and pan updated; a track from another format
            // gets Guitar Pro's defaults.
            let channel_strip = track
                .gpif_channel_strip
                .as_deref()
                .map_or_else(
                    || {
                        let bypassed = track.gpif_bypassed_automations.as_ref().map_or_else(
                            String::new,
                            |bypassed| {
                                format!(
                                    "<ByPassedAutomations>{}</ByPassedAutomations>",
                                    escape_xml(bypassed)
                                )
                            },
                        );
                        format!(
                            "<ChannelStrip version=\"E56\"><Parameters>{}</Parameters>{}{bypassed}</ChannelStrip>",
                            rse_parameters(program, track.percussion_track, volume, pan),
                            rse_automations(volume, pan)
                        )
                    },
                    |raw| {
                        channel_strip_xml(raw, program, track.percussion_track, volume, pan)
                    },
                );
            let bars = track.measures.iter().enumerate();
            let points: Vec<(usize, MixPoint)> = bars
                .flat_map(|(bar, measure)| measure.mix_points.iter().map(move |p| (bar, *p)))
                .collect();
            xml.push_str("<RSE>");
            let strip = strip_points::with_points(channel_strip, &points);
            let bypassed = track.gpif_bypassed_automations.as_deref();
            let bypassed = bypassed.map(escape_xml);
            xml.push_str(&strip_points::with_bypassed(strip, bypassed.as_deref()));
            xml.push_str("</RSE>");
            // Guitar Pro writes a forced-sound element on every track; without it a track
            // can come back silent. A GP7 file's own element is kept in `gpif_playback`.
            if !track
                .gpif_playback
                .iter()
                .any(|element| element.contains("<ForcedSound"))
            {
                xml.push_str("<ForcedSound>-1</ForcedSound>");
            }
            // GuitarScore addition: the track's RSE sound and audio engine choice, kept
            // exactly as the file had them (`<Sounds>` holds CDATA and an open-ended effect
            // chain, so it is not modeled). New tracks have neither.
            // GuitarScore fix: a track from another format, or a new one, gets a sound
            // too (without one Guitar Pro 7 shows the instrument as unknown, plays nothing,
            // and can crash, as oxiguitar notes too): the sound Guitar Pro itself gives
            // the track's program when it converts a GP3-5 file. A MIDI-only sound
            // (`Midi/<program>`, as alphaTab writes it) left the instrument a "?".
            // A sound with only a patch (what older GuitarScore builds wrote, and what
            // Guitar Pro silently refuses to play) is completed from the same program data.
            let sound = gm_sounds::gm_sound(program, track.percussion_track);
            let bare = track
                .gpif_sounds
                .as_deref()
                .is_some_and(|sounds| bare_sound(sounds, sound));
            let generated = track.gpif_sounds.is_none() || bare;
            let sounds_xml = if let Some(sounds) = track.gpif_sounds.as_deref().filter(|_| !bare) {
                sounds_with_extra_sounds(
                    sounds,
                    &track.sound_entries,
                    program,
                    track.percussion_track,
                )
            } else {
                generated_sounds_xml(sound, program, track.percussion_track, &track.sound_entries)
            };
            xml.push_str(&sounds_xml);
            xml.push_str(&format!(
                "<MidiConnection><Port>{}</Port><PrimaryChannel>{}</PrimaryChannel><SecondaryChannel>{}</SecondaryChannel><ForeOneChannelPerString>false</ForeOneChannelPerString></MidiConnection>",
                track.port, primary, secondary
            ));
            let state = if track.solo {
                "Solo"
            } else if track.mute {
                "Mute"
            } else {
                "Default"
            };
            xml.push_str(&format!("<PlaybackState>{state}</PlaybackState>"));
            if let Some(engine) = track.gpif_audio_engine.as_deref() {
                xml.push_str(engine);
            } else if generated {
                xml.push_str("<AudioEngineState>RSE</AudioEngineState>");
            }
            // The lyric lines as typed, on the lyric track, as Guitar Pro keeps them (the
            // syllables are written on the beats as well).
            // Another track's typed lines (backing vocals) are written on it too.
            let lines = if usize::from(self.lyrics.track_choice) == t_idx {
                &self.lyrics.lines
            } else {
                &track.gpif_lyrics
            };
            if !lines.is_empty() {
                xml.push_str("<Lyrics dispatched=\"true\">");
                for number in 0..5_u8 {
                    let (start, text) = lines
                        .iter()
                        .find(|(line, _, _)| *line == number)
                        .map_or((0, ""), |(_, start, text)| {
                            (start.saturating_sub(1), text.as_str())
                        });
                    xml.push_str(&format!(
                        "<Line><Text>{}</Text><Offset>{start}</Offset></Line>",
                        cdata(text)
                    ));
                }
                xml.push_str("</Lyrics>");
            }
            // GuitarScore addition: the track's sound changes during the song, as Guitar
            // Pro's `Sound` automations on their bars (bar 0's included, as Guitar Pro
            // writes it). A save used to lose every sound change after the first bar.
            let mut sound_automations = String::new();
            let first_bar_has_sound = track.measures.first().is_some_and(|measure| {
                !measure.sound_changes.is_empty()
                    || measure
                        .sound_switches
                        .iter()
                        .any(|switch| switch.position <= 1e-4)
            });
            if generated && !first_bar_has_sound {
                // The track's own sound as its `<Sound>` is written.
                let value = match track.sound_entries.first() {
                    Some(own) => {
                        sound_as_written(own, program, track.percussion_track).automation_value()
                    }
                    None => format!("{};{};User", sound.path, sound.name),
                };
                sound_automations.push_str(&format!(
                    "<Automation><Type>Sound</Type><Linear>false</Linear><Bar>0</Bar>\
                     <Position>0</Position><Visible>true</Visible><Value>{}</Value></Automation>",
                    cdata(&value)
                ));
            }
            for (bar, measure) in track.measures.iter().enumerate() {
                let header = self.measure_headers.get(bar);
                for change in &measure.sound_changes {
                    sound_automations.push_str(&format!(
                        "<Automation><Type>Sound</Type><Linear>false</Linear><Bar>{bar}</Bar>\
                         <Position>{}</Position><Visible>true</Visible><Value>{}</Value></Automation>",
                        sound_places::quarters(change.position, header),
                        cdata(&change.value)
                    ));
                }
                // GuitarScore addition: switches the app added, unless the raw change at
                // the same spot already writes the same sound.
                for switch in &measure.sound_switches {
                    // As its `<Sound>` is written now, whatever it was called when read.
                    let value = match track.sound_entries.get(switch.sound) {
                        Some(entry) => sound_as_written(entry, program, track.percussion_track)
                            .automation_value(),
                        // The track's one sound, which has no entry.
                        None => format!("{};{};User", sound.path, sound.name),
                    };
                    let already = measure.sound_changes.iter().any(|change| {
                        (change.position - switch.position).abs() < 1e-4 && change.value == value
                    });
                    if already {
                        continue;
                    }
                    sound_automations.push_str(&format!(
                        "<Automation><Type>Sound</Type><Linear>false</Linear><Bar>{bar}</Bar>\
                         <Position>{}</Position><Visible>true</Visible><Value>{}</Value></Automation>",
                        sound_places::quarters(switch.position, header),
                        cdata(&value)
                    ));
                }
                for mark in &measure.pedals {
                    sound_automations.push_str(&format!(
                        "<Automation><Type>SustainPedal</Type><Linear>false</Linear>\
                         <Bar>{bar}</Bar><Position>{}</Position><Visible>true</Visible>\
                         <Value>0 {}</Value></Automation>",
                        mark.position,
                        if mark.down { 1 } else { 3 }
                    ));
                }
            }
            if !sound_automations.is_empty() {
                xml.push_str("<Automations>");
                xml.push_str(&sound_automations);
                xml.push_str("</Automations>");
            }
            xml.push_str("</Track>");
        }
        xml.push_str("</Tracks>");

        // Build all bars/voices/beats/notes/rhythms with sequential IDs
        let num_measures = self.measure_headers.len();

        let mut bars: Vec<BarXml> = Vec::new();
        let mut voices_xml: Vec<String> = Vec::new();
        let mut beats_xml: Vec<String> = Vec::new();
        let mut notes_xml: Vec<String> = Vec::new();
        let mut rhythms_xml: Vec<String> = Vec::new();

        let mut next_voice_id: i32 = 0;
        let mut next_beat_id: i32 = 0;
        let mut next_note_id: i32 = 0;
        let mut next_rhythm_id: i32 = 0;

        // A master bar lists one bar per staff, each track's staves in turn: the bar of
        // staff `s` of track `t` in measure `m` is number `(first_staff[t] + s) * measures + m`.
        let first_staff: Vec<usize> = self
            .tracks
            .iter()
            .scan(0_usize, |next, track| {
                let at = *next;
                *next = next.saturating_add(track.staves.len().saturating_add(1));
                Some(at)
            })
            .collect();
        for (t_idx, track) in self.tracks.iter().enumerate() {
            let first = first_staff.get(t_idx).copied().unwrap_or(0);
            let staves = std::iter::once(&track.measures)
                .chain(track.staves.iter().map(|staff| &staff.measures));
            let instrument = instrument::Instrument::of(track, track_program(self, track));
            let transpose = track.notation_transpose();
            let staff_strings = std::iter::once(track.strings.as_slice())
                .chain(track.staves.iter().map(|staff| staff.strings.as_slice()));
            for (s_idx, (measures, strings)) in staves.zip(staff_strings).enumerate() {
                // Velocity persists across all measures/voices of a staff
                let mut prev_velocity: i16 = FORTE;
                let origins = TieOrigins::of(measures);
                // By voice and string: whether the last note there starts a hammer-on or
                // pull-off (the next note on that string is where it goes).
                let mut hopo_from: std::collections::BTreeMap<(usize, i8), bool> =
                    std::collections::BTreeMap::new();

                for m_idx in 0..num_measures {
                    let bar_id = bar_id(first.saturating_add(s_idx), num_measures, m_idx)?;
                    let measure = measures.get(m_idx).ok_or_else(|| {
                        GpError::FormatError(format!(
                            "track {} has fewer measures than the song ({num_measures})",
                            t_idx.saturating_add(1)
                        ))
                    })?;
                    let mut voice_ids: Vec<String> = Vec::new();

                    for (v_idx, voice) in measure.voices.iter().enumerate() {
                        // GuitarScore fix: a voice holding only placeholder beats (as GP3-5
                        // store unused voices) is empty; writing the placeholders made them
                        // real beats.
                        if voice.beats.iter().all(|b| b.status == BeatStatus::Empty) {
                            voice_ids.push("-1".to_string());
                            continue;
                        }

                        let voice_id = next_id(&mut next_voice_id)?;
                        let mut beat_ids: Vec<i32> = Vec::new();

                        for (b_idx, beat) in voice
                            .beats
                            .iter()
                            .enumerate()
                            .filter(|(_, b)| b.status != BeatStatus::Empty)
                        {
                            let beat_id = next_id(&mut next_beat_id)?;
                            let rhythm_id = next_id(&mut next_rhythm_id)?;
                            beat_ids.push(beat_id);
                            let chord_id = beat.chord_diagram.as_ref().and_then(|chord| {
                                track_diagrams
                                    .get(t_idx)?
                                    .iter()
                                    .find(|(_, candidate)| candidate == chord)
                                    .map(|(id, _)| *id)
                            });

                            let destinations: Vec<i8> = beat
                                .notes
                                .iter()
                                .map(|note| note.string)
                                .filter(|string| {
                                    hopo_from.get(&(v_idx, *string)).copied().unwrap_or(false)
                                })
                                .collect();
                            if beat.status == BeatStatus::Rest {
                                hopo_from.retain(|(voice, _), _| *voice != v_idx);
                            }
                            for note in &beat.notes {
                                hopo_from.insert((v_idx, note.string), note.effect.hammer);
                            }
                            let pitch = instrument::PitchContext {
                                strings,
                                transpose,
                                percussion: track.percussion_track,
                                key: self
                                    .measure_headers
                                    .get(m_idx)
                                    .map_or(0, |header| header.key_signature.key),
                            };
                            let export = build_beat_xml(
                                beat,
                                (&instrument, pitch),
                                (beat_id, rhythm_id),
                                chord_id,
                                &mut next_note_id,
                                &mut prev_velocity,
                                |string| {
                                    (
                                        origins.starts(m_idx, v_idx, b_idx, string),
                                        destinations.contains(&string),
                                    )
                                },
                            )?;
                            beats_xml.push(export.beat_xml);
                            rhythms_xml.push(export.rhythm_xml);
                            notes_xml.extend(export.note_xmls);
                        }

                        let beat_ids_str: Vec<String> =
                            beat_ids.iter().map(|id| id.to_string()).collect();
                        voices_xml.push(format!(
                            "<Voice id=\"{voice_id}\"><Beats>{}</Beats></Voice>",
                            beat_ids_str.join(" ")
                        ));
                        voice_ids.push(voice_id.to_string());
                    }

                    // GuitarScore fix: a drum staff has the neutral (percussion) clef, as
                    // Guitar Pro writes it; it was written as a treble clef.
                    // A bar that names none (from GP3-5) has the one it is drawn in.
                    let usual = MeasureClef::for_strings(strings);
                    let clef = match if measure.has_clef {
                        &measure.clef
                    } else {
                        &usual
                    } {
                        _ if track.percussion_track => "Neutral",
                        MeasureClef::Bass => "F4",
                        MeasureClef::Alto => "C4",
                        MeasureClef::Tenor => "C3",
                        MeasureClef::Treble => "G2",
                    };
                    bars.push(BarXml {
                        id: bar_id,
                        voices: voice_ids.join(" "),
                        simile: measure.simile_mark.clone(),
                        clef,
                        ottava: measure.clef_ottava.clone(),
                        properties: measure.x_properties.clone(),
                    });
                }
            }
        }
        let staff_count = self
            .tracks
            .iter()
            .map(|track| track.staves.len().saturating_add(1))
            .sum::<usize>();

        // MasterBars
        xml.push_str("<MasterBars>");
        for (m_idx, mh) in self.measure_headers.iter().enumerate() {
            xml.push_str("<MasterBar>");
            xml.push_str(&format!(
                "<Time>{}/{}</Time>",
                mh.time_signature.numerator, mh.time_signature.denominator.value
            ));
            let mode = if mh.key_signature.is_minor {
                "Minor"
            } else {
                "Major"
            };
            xml.push_str(&format!(
                "<Key><AccidentalCount>{}</AccidentalCount><Mode>{mode}</Mode></Key>",
                mh.key_signature.key
            ));
            let bar_ids = (0..staff_count)
                .map(|staff| bar_id(staff, num_measures, m_idx).map(|id| id.to_string()))
                .collect::<GpResult<Vec<String>>>()?;
            xml.push_str(&format!("<Bars>{}</Bars>", bar_ids.join(" ")));

            if mh.repeat_open || mh.repeat_close > 0 {
                let start = if mh.repeat_open { "true" } else { "false" };
                let end = if mh.repeat_close > 0 { "true" } else { "false" };
                // The model counts repeats (jumps back); GPIF counts plays.
                let plays = i16::from(mh.repeat_close.max(1)).saturating_add(1);
                xml.push_str(&format!(
                    "<Repeat start=\"{start}\" end=\"{end}\" count=\"{plays}\"/>"
                ));
            }
            if mh.repeat_alternative > 0 {
                let mut endings: Vec<String> = Vec::new();
                for i in 0..8u8 {
                    if (mh.repeat_alternative >> i) & 1 != 0 {
                        endings.push(i.saturating_add(1).to_string());
                    }
                }
                xml.push_str(&format!(
                    "<AlternateEndings>{}</AlternateEndings>",
                    endings.join(" ")
                ));
            }
            if mh.double_bar {
                xml.push_str("<DoubleBar/>");
            }
            if let Some(marker) = &mh.marker {
                // GuitarScore fix: the section's letter, as Guitar Pro writes it (it was
                // left out).
                let letter = marker
                    .letter
                    .as_deref()
                    .map(|letter| format!("<Letter>{}</Letter>", escape_xml(letter)))
                    .unwrap_or_default();
                // GuitarScore addition: a color other than the default, in an attribute
                // Guitar Pro ignores (GP7 sections have no color).
                let color = if marker.color == Marker::DEFAULT_COLOR {
                    String::new()
                } else {
                    format!(" gsColor=\"{}\"", marker.color)
                };
                xml.push_str(&format!(
                    "<Section{color}>{letter}<Text>{}</Text></Section>",
                    escape_xml(&marker.title)
                ));
            }
            if !mh.fermatas.is_empty() {
                xml.push_str("<Fermatas>");
                for (ftype, offset, length) in &mh.fermatas {
                    let length = if length.is_empty() {
                        String::new()
                    } else {
                        format!("<Length>{}</Length>", escape_xml(length))
                    };
                    xml.push_str(&format!(
                        "<Fermata><Type>{ftype}</Type><Offset>{offset}</Offset>{length}</Fermata>"
                    ));
                }
                xml.push_str("</Fermatas>");
            }
            // GuitarScore fix: the measure's feel was not written.
            if let Some(feel) = mh.triplet_feel.gpif_name() {
                xml.push_str(&format!("<TripletFeel>{feel}</TripletFeel>"));
            }
            if mh.free_time {
                xml.push_str("<FreeTime/>");
            }
            // GuitarScore fix: codas, segnos and fine are targets (all were written as jumps),
            // and every sign of the bar is written.
            if !mh.directions.is_empty() {
                xml.push_str("<Directions>");
                for sign in mh.directions.iter().filter(|sign| sign.is_target()) {
                    xml.push_str(&format!("<Target>{}</Target>", direction_sign_str(sign)));
                }
                for sign in mh.directions.iter().filter(|sign| !sign.is_target()) {
                    xml.push_str(&format!("<Jump>{}</Jump>", direction_sign_str(sign)));
                }
                xml.push_str("</Directions>");
            }
            // GuitarScore addition: Guitar Pro's layout properties (the design mode's
            // song-wide bar width, beaming rules), written back as they were read.
            xml.push_str(&xproperties_xml(&mh.x_properties));
            xml.push_str("</MasterBar>");
        }
        xml.push_str("</MasterBars>");

        // Bars
        xml.push_str("<Bars>");
        // GuitarScore fix: the simile mark is stored, not parsed back out of a string (the
        // slicing could panic on a quote in the value), and it is escaped.
        for bar in &bars {
            xml.push_str(&format!("<Bar id=\"{}\"><Clef>{}</Clef>", bar.id, bar.clef));
            if let Some(ottava) = &bar.ottava {
                xml.push_str(&format!("<Ottavia>{}</Ottavia>", escape_xml(ottava)));
            }
            xml.push_str(&format!("<Voices>{}</Voices>", bar.voices));
            if let Some(simile) = &bar.simile {
                xml.push_str(&format!("<SimileMark>{}</SimileMark>", escape_xml(simile)));
            }
            // GuitarScore addition: Guitar Pro's layout properties (the design mode's bar
            // width), written back as they were read.
            xml.push_str(&xproperties_xml(&bar.properties));
            xml.push_str("</Bar>");
        }
        xml.push_str("</Bars>");

        // Voices
        xml.push_str("<Voices>");
        for v in &voices_xml {
            xml.push_str(v);
        }
        xml.push_str("</Voices>");

        // Beats
        xml.push_str("<Beats>");
        for b in &beats_xml {
            xml.push_str(b);
        }
        xml.push_str("</Beats>");

        // Notes
        xml.push_str("<Notes>");
        for n in &notes_xml {
            xml.push_str(n);
        }
        xml.push_str("</Notes>");

        // Rhythms
        xml.push_str("<Rhythms>");
        for r in &rhythms_xml {
            xml.push_str(r);
        }
        xml.push_str("</Rhythms>");

        // GuitarScore addition: GP8's backing-track assets, kept verbatim (their embedded
        // file is written into the archive beside this XML).
        if let Some(assets) = &self.gpif_assets {
            xml.push_str(assets);
        }
        // GuitarScore addition: Guitar Pro's score views, kept verbatim.
        if let Some(score_views) = &self.gpif_score_views {
            xml.push_str(score_views);
        }
        xml.push_str("</GPIF>");
        Ok(xml)
    }
}

/// The chord diagrams of a track's beats, each once, in beat order.
/// A track's diagrams numbered for writing: the file's, with their ids, then every diagram
/// a beat uses that the file did not have, with the next free ids. The flag tells whether
/// there is such a new one.
fn numbered_diagrams(track: &Track) -> (Vec<(i32, ChordDiagram)>, bool) {
    let mut numbered = track.gpif_diagram_ids.clone();
    let mut next = numbered
        .iter()
        .map(|(id, _)| *id)
        .max()
        .map_or(0, |id| id.saturating_add(1));
    let mut new = false;
    for diagram in collect_diagrams(track) {
        if !numbered.iter().any(|(_, known)| *known == diagram) {
            numbered.push((next, diagram));
            next = next.saturating_add(1);
            new = true;
        }
    }
    (numbered, new)
}

/// A `DiagramCollection` property holding `diagrams` with their ids.
fn diagram_collection_xml(diagrams: &[(i32, ChordDiagram)]) -> String {
    let mut xml = String::from("<Property name=\"DiagramCollection\"><Items>");
    for (id, diagram) in diagrams {
        xml.push_str(&format!(
            "<Item id=\"{id}\" name=\"{}\"><Diagram stringCount=\"{}\" \
             fretCount=\"{}\" baseFret=\"{}\">",
            escape_xml(&diagram.name),
            diagram.string_count,
            diagram.fret_count,
            diagram.base_fret
        ));
        for &(string, fret) in &diagram.frets {
            xml.push_str(&format!("<Fret string=\"{string}\" fret=\"{fret}\"/>"));
        }
        xml.push_str(&diagram_fingers_xml(diagram));
        xml.push_str("</Diagram></Item>");
    }
    xml.push_str("</Items></Property>");
    xml
}

/// The fingers of a diagram as Guitar Pro 7 writes them, every string with its position;
/// nothing for a diagram without fingers.
fn diagram_fingers_xml(diagram: &ChordDiagram) -> String {
    if diagram.fingers.is_empty() {
        return String::new();
    }
    let mut xml = String::from("<Fingering>");
    for string in 0..diagram.string_count {
        let own = diagram.fingers.iter().find(|(own, _)| *own == string);
        let name = own.and_then(|(_, finger)| {
            let names = &gpif_import::DIAGRAM_FINGERS;
            names.iter().find(|(_, own)| own == finger)
        });
        let fret = diagram.frets.iter().find(|(own, _)| *own == string);
        let fret = fret.map_or(-1, |(_, fret)| *fret);
        // Guitar Pro writes no fret as -1 in 32 bits without a sign.
        let fret = u32::try_from(fret).unwrap_or(u32::MAX);
        let name = name.map_or("None", |(name, _)| name);
        xml.push_str(&format!(
            "<Position finger=\"{name}\" fret=\"{fret}\" string=\"{string}\"/>"
        ));
    }
    xml.push_str("</Fingering>");
    for (name, shown) in [
        ("ShowName", true),
        ("ShowDiagram", true),
        ("ShowFingering", diagram.show_fingers),
    ] {
        xml.push_str(&format!(
            "<Property name=\"{name}\" type=\"bool\" value=\"{shown}\"/>"
        ));
    }
    xml
}

fn collect_diagrams(track: &Track) -> Vec<ChordDiagram> {
    let mut diagrams: Vec<ChordDiagram> = Vec::new();
    for measure in track.all_measures() {
        for voice in &measure.voices {
            for beat in &voice.beats {
                let Some(chord) = &beat.chord_diagram else {
                    continue;
                };
                if !diagrams.iter().any(|known| known == chord) {
                    diagrams.push(chord.clone());
                }
            }
        }
    }
    diagrams
}

/// GuitarScore addition: one master effect as GPIF: its bypass, parameters, bypassed
/// automations and automation points. `volume_pan`, on the volume and pan effect, replaces
/// its parameters and the bar-0 volume and pan automation with the model's values.
fn master_effect_xml(effect: &MasterEffectInfo, volume_pan: Option<(f32, f32)>) -> String {
    let mut xml = format!("<Effect id=\"{}\">", escape_xml(&effect.id));
    if effect.by_pass {
        xml.push_str("<ByPass />");
    }
    match (volume_pan, &effect.parameters) {
        (Some((volume, pan)), _) => xml.push_str(&format!(
            "<Parameters>{} {}</Parameters>",
            volume.clamp(0.0, 1.0),
            pan.clamp(0.0, 1.0)
        )),
        (None, Some(parameters)) => {
            xml.push_str(&format!(
                "<Parameters>{}</Parameters>",
                escape_xml(parameters)
            ));
        }
        (None, None) => {}
    }
    if let Some(bypassed) = &effect.bypassed_automations {
        xml.push_str(&format!(
            "<ByPassedAutomations>{}</ByPassedAutomations>",
            escape_xml(bypassed)
        ));
    }
    if !effect.automations.is_empty() {
        xml.push_str("<Automations>");
        for automation in &effect.automations {
            let value = match volume_pan {
                Some((volume, pan)) if automation.bar == 0 && automation.position <= 0.0 => {
                    match automation.automation_type.as_str() {
                        "DSPParam_00" => format!("{}", volume.clamp(0.0, 1.0)),
                        "DSPParam_01" => format!("{}", pan.clamp(0.0, 1.0)),
                        _ => automation.value.clone(),
                    }
                }
                _ => automation.value.clone(),
            };
            let text = automation
                .text
                .as_deref()
                .map(|text| format!("<Text>{}</Text>", cdata(text)))
                .unwrap_or_default();
            xml.push_str(&format!(
                "<Automation><Type>{}</Type><Linear>{}</Linear><Bar>{}</Bar><Position>{}</Position><Visible>{}</Visible>{text}<Value>{}</Value></Automation>",
                escape_xml(&automation.automation_type),
                automation.linear,
                automation.bar,
                automation.position,
                automation.visible,
                escape_xml(&value)
            ));
        }
        xml.push_str("</Automations>");
    }
    xml.push_str("</Effect>");
    xml
}

/// A MIDI value from the channel table, or `default` when the track has no channel.
fn midi_value(value: Option<i8>, default: u8) -> u8 {
    value
        .and_then(|value| u8::try_from(value).ok())
        .map_or(default, |value| value.min(127))
}

/// A GP7 file's own channel strip, with only its volume and pan parameters and bar-0
/// automations updated; the other 14 values and any later automation points stay as the file
/// had them.
fn channel_strip_xml(raw: &str, program: i32, percussion: bool, volume: u8, pan: u8) -> String {
    let mut out = raw.to_owned();
    let pan_value = f64::from(pan.min(127)) / 127.0;
    let volume_value = f64::from(volume.min(127)) / 127.0;
    let mut unchanged = false;
    if let Some(open) = out.find("<Parameters>") {
        let start = open.saturating_add("<Parameters>".len());
        if let Some(close) = out.get(start..).and_then(|rest| rest.find("</Parameters>")) {
            let text = out
                .get(start..start.saturating_add(close))
                .unwrap_or_default();
            let mut values: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
            if values.len() >= 13 {
                let original = |index: usize| {
                    values
                        .get(index)
                        .and_then(|value| value.parse::<f64>().ok())
                        .filter(|value| value.is_finite())
                        .map(|value| (value.clamp(0.0, 1.0) * 127.0).round())
                        .and_then(|value| value.to_u8())
                };
                unchanged = original(11) == Some(pan) && original(12) == Some(volume);
                if !unchanged {
                    if let Some(slot) = values.get_mut(11) {
                        *slot = format!("{pan_value:.3}");
                    }
                    if let Some(slot) = values.get_mut(12) {
                        *slot = format!("{volume_value:.3}");
                    }
                    out.replace_range(start..start.saturating_add(close), &values.join(" "));
                }
            } else {
                out.replace_range(
                    start..start.saturating_add(close),
                    &rse_parameters(program, percussion, volume, pan),
                );
            }
        }
    }
    if out.contains("<Automations>") {
        if !unchanged {
            let mut missing = String::new();
            if !set_automation(&mut out, "DSPParam_11", pan_value) {
                missing.push_str(&automation_xml("DSPParam_11", pan_value));
            }
            if !set_automation(&mut out, "DSPParam_12", volume_value) {
                missing.push_str(&automation_xml("DSPParam_12", volume_value));
            }
            if !missing.is_empty()
                && let Some(end) = out.find("</Automations>")
            {
                out.insert_str(end, &missing);
            }
        }
    } else if let Some(end) = out.rfind("</ChannelStrip>") {
        out.insert_str(end, &rse_automations(volume, pan));
    }
    out
}

/// Sets the first `<Value>` after `<Type>{kind}</Type>` in `xml`; false when that
/// automation is not there.
fn set_automation(xml: &mut String, kind: &str, value: f64) -> bool {
    let Some(at) = xml.find(&format!("<Type>{kind}</Type>")) else {
        return false;
    };
    let Some(open) = xml
        .get(at..)
        .and_then(|rest| rest.find("<Value>"))
        .map(|offset| at.saturating_add(offset).saturating_add("<Value>".len()))
    else {
        return false;
    };
    let Some(close) = xml.get(open..).and_then(|rest| rest.find("</Value>")) else {
        return false;
    };
    xml.replace_range(open..open.saturating_add(close), &format!("{value:.3}"));
    true
}

fn automation_xml(kind: &str, value: f64) -> String {
    format!(
        "<Automation><Type>{kind}</Type><Linear>false</Linear><Bar>0</Bar>\
         <Position>0</Position><Visible>false</Visible><Value>{value:.3}</Value></Automation>"
    )
}

/// The 16 RSE channel-strip parameters for `program` (Guitar Pro's own defaults for that
/// program) with index 11 (pan) and 12 (volume) from the track's mixer.
fn rse_parameters(program: i32, percussion: bool, volume: u8, pan: u8) -> String {
    let base = gm_sounds_rse::parameters(program, percussion);
    let mut values: Vec<String> = base.split_whitespace().map(str::to_owned).collect();
    if values.len() >= 13 {
        if let Some(slot) = values.get_mut(11) {
            *slot = format!("{:.3}", f64::from(pan.min(127)) / 127.0);
        }
        if let Some(slot) = values.get_mut(12) {
            *slot = format!("{:.3}", f64::from(volume.min(127)) / 127.0);
        }
        values.join(" ")
    } else {
        let mut parts = Vec::with_capacity(16);
        for index in 0..16 {
            let value = match index {
                9 => "0".to_owned(),
                11 => format!("{:.3}", f64::from(pan.min(127)) / 127.0),
                12 => format!("{:.3}", f64::from(volume.min(127)) / 127.0),
                _ => "0.5".to_owned(),
            };
            parts.push(value);
        }
        parts.join(" ")
    }
}

/// The channel strip's bar-0 pan and volume automations, as Guitar Pro writes them beside the
/// parameters. Its RSE mixer reads the automation, not the bare parameter, for the level.
fn rse_automations(volume: u8, pan: u8) -> String {
    let pan_value = f64::from(pan.min(127)) / 127.0;
    let volume_value = f64::from(volume.min(127)) / 127.0;
    format!(
        "<Automations>{}{}</Automations>",
        automation_xml("DSPParam_11", pan_value),
        automation_xml("DSPParam_12", volume_value)
    )
}

/// Whether `sounds` is a bare generated sound (only a patch, no pickup or effect data) for
/// `sound`'s preset: older GuitarScore builds wrote these, and Guitar Pro 7 accepts the file
/// but its RSE engine plays nothing.
fn bare_sound(sounds: &str, sound: &gm_sounds::GmSound) -> bool {
    !sounds.contains("<EffectChain>")
        && !sounds.contains("<Pickups>")
        && sounds.contains(&format!("<Path>{}</Path>", sound.path))
        && sounds.contains(&format!("<SoundbankPatch>{}</SoundbankPatch>", sound.patch))
        && sound_spans(sounds).len() == 1
        && bare_label_matches(sounds, sound)
}

/// Whether the sound's `<Label>` (if it has one) is the label of `sound`'s preset, as an
/// older GuitarScore build wrote it. A file with a label of its own (Guitar Pro's drum kit
/// says "Drum Kit", not "000 Drum Kit") is the file's sound and is kept verbatim.
fn bare_label_matches(sounds: &str, sound: &gm_sounds::GmSound) -> bool {
    let Some(after) = sounds.split("<Label>").nth(1) else {
        return true;
    };
    let Some(text) = after.split("</Label>").next() else {
        return false;
    };
    text.replace("<![CDATA[", "").replace("]]>", "").trim() == sound.label
}

/// The `<Sounds>` element Guitar Pro writes for `sound`: the preset plus the pickups and
/// effect chain its RSE engine needs (see [`gm_sounds_rse`]).
fn generated_sound_xml(sound: &gm_sounds::GmSound, program: i32, percussion: bool) -> String {
    let midi_program = if percussion { 0 } else { program };
    format!(
        "<Sounds><Sound><Name>{}</Name><Label>{}</Label><Path>{}</Path>\
         <Role>User</Role><MIDI><LSB>0</LSB><MSB>0</MSB><Program>{midi_program}</Program>\
         </MIDI><RSE><SoundbankPatch>{}</SoundbankPatch>{}</RSE></Sound></Sounds>",
        cdata(sound.name),
        cdata(sound.label),
        sound.path,
        sound.patch,
        gm_sounds_rse::rse(program, percussion)
    )
}

/// GuitarScore addition: the generated `<Sounds>` plus a `<Sound>` for each further sound
/// of the track (sound 0 is the generated one).
fn generated_sounds_xml(
    sound: &gm_sounds::GmSound,
    program: i32,
    percussion: bool,
    entries: &[SoundEntry],
) -> String {
    let base = match entries.first() {
        Some(entry) if !entries.is_empty() => {
            format!(
                "<Sounds>{}</Sounds>",
                extra_sound_xml(entry, program, percussion)
            )
        }
        _ => generated_sound_xml(sound, program, percussion),
    };
    if entries.len() <= 1 {
        return base;
    }
    let extra: String = entries
        .iter()
        .skip(1)
        .map(|entry| extra_sound_xml(entry, program, percussion))
        .collect();
    insert_before_closing(&base, &extra)
}

/// GuitarScore addition: a kept `<Sounds>` element written for the track's sounds as the
/// model has them. A sound the file has (same name, path and program) keeps its own
/// `<Sound>` with all its RSE data; a reprogrammed or added one is written anew; a deleted
/// one is left out.
///
/// GuitarScore fix: a renamed sound keeps its `<Sound>` too, with the new name in it. It
/// used to be written anew, which lost its patch, pickups and effect chain.
fn sounds_with_extra_sounds(
    raw: &str,
    entries: &[SoundEntry],
    program: i32,
    percussion: bool,
) -> String {
    let spans = sound_spans(raw);
    let (Some(&(first, _)), Some(&(_, last))) = (spans.first(), spans.last()) else {
        // No `<Sound>` to keep: the model's sounds go in as they are.
        let extra: String = entries
            .iter()
            .map(|entry| extra_sound_xml(entry, program, percussion))
            .collect();
        return insert_before_closing(raw, &extra);
    };
    if entries.is_empty() {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    out.push_str(raw.get(..first).unwrap_or_default());
    for (entry, kept) in entries.iter().zip(kept_sounds(raw, &spans, entries)) {
        match kept {
            Some(sound) => out.push_str(&sound_named(sound, &entry.name)),
            None => out.push_str(&extra_sound_xml(entry, program, percussion)),
        }
    }
    out.push_str(raw.get(last..).unwrap_or_default());
    out
}

/// The `<Sound>` of `raw` (its `spans`) each of `entries` has in the file, if any; no two
/// get the same one.
///
/// A renamed sound looks for the name the file has for it, and before the others: a sound
/// added since may have taken that name. What is left goes by the names of now. Of several
/// equal elements a sound takes the one in its own place.
fn kept_sounds<'a>(
    raw: &'a str,
    spans: &[(usize, usize)],
    entries: &[SoundEntry],
) -> Vec<Option<&'a str>> {
    let mut left: Vec<Option<&str>> = spans
        .iter()
        .map(|&(start, end)| raw.get(start..end))
        .collect();
    let mut take = |place: usize, name: &str, entry: &SoundEntry| -> Option<&'a str> {
        let fits =
            |sound: &Option<&str>| sound.is_some_and(|sound| sound_matches(sound, name, entry));
        let index = if left.get(place).is_some_and(fits) {
            place
        } else {
            left.iter().position(fits)?
        };
        left.get_mut(index)?.take()
    };
    let mut kept: Vec<Option<&str>> = entries
        .iter()
        .enumerate()
        .map(|(place, entry)| take(place, entry.renamed_from.as_deref()?, entry))
        .collect();
    for (place, (entry, slot)) in entries.iter().zip(&mut kept).enumerate() {
        if slot.is_none() {
            *slot = take(place, &entry.name, entry);
        }
    }
    kept
}

/// `sound` (one `<Sound>` element) with `name` as its `<Name>`, and as its `<Label>` when
/// that said the same as the old name; untouched when it has that name already.
fn sound_named(sound: &str, name: &str) -> String {
    let old = sound_value(sound, "Name").unwrap_or_default();
    if old == name {
        return sound.to_owned();
    }
    let mut out = sound.to_owned();
    if sound_value(sound, "Label").is_some_and(|label| label == old) {
        set_sound_value(&mut out, "Label", name);
    }
    if !set_sound_value(&mut out, "Name", name) {
        // The file's sound had no name.
        for empty in ["<Name/>", "<Name />"] {
            out = out.replacen(empty, "", 1);
        }
        let named = format!("<Sound><Name>{}</Name>", cdata(name));
        out = out.replacen("<Sound>", &named, 1);
    }
    out
}

/// Where the text of the first `<{tag}>` of `sound` is.
fn sound_value_span(sound: &str, tag: &str) -> Option<std::ops::Range<usize>> {
    let open = format!("<{tag}>");
    let start = sound.find(&open)?.saturating_add(open.len());
    let length = sound.get(start..)?.find(&format!("</{tag}>"))?;
    Some(start..start.saturating_add(length))
}

/// The text of the first `<{tag}>` of `sound`, without its CDATA marks.
fn sound_value(sound: &str, tag: &str) -> Option<String> {
    let text = sound.get(sound_value_span(sound, tag)?)?;
    Some(
        text.replace("<![CDATA[", "")
            .replace("]]>", "")
            .trim()
            .to_owned(),
    )
}

/// Writes `text` into the first `<{tag}>` of `sound`; false when it has none.
fn set_sound_value(sound: &mut String, tag: &str, text: &str) -> bool {
    let Some(span) = sound_value_span(sound, tag) else {
        return false;
    };
    sound.replace_range(span, &cdata(text));
    true
}

/// The byte ranges of each `<Sound>...</Sound>` in `raw`, in order.
fn sound_spans(raw: &str) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut from = 0;
    while let Some(start) = raw.get(from..).and_then(|rest| rest.find("<Sound>")) {
        let start = from.saturating_add(start);
        let Some(end) = raw.get(start..).and_then(|rest| rest.find("</Sound>")) else {
            break;
        };
        let end = start.saturating_add(end).saturating_add("</Sound>".len());
        spans.push((start, end));
        from = end;
    }
    spans
}

/// Whether `sound` (one `<Sound>` element) is called `name` and says `entry`'s path and
/// program.
fn sound_matches(sound: &str, name: &str, entry: &SoundEntry) -> bool {
    if sound_value(sound, "Name").unwrap_or_default() != name {
        return false;
    }
    if sound_value(sound, "Path").unwrap_or_default() != entry.path {
        return false;
    }
    if let Some(program) = entry.program {
        let written = sound_value(sound, "Program").and_then(|text| text.parse::<i64>().ok());
        if written != Some(i64::from(program)) {
            return false;
        }
    }
    true
}

/// Inserts `extra` just before the last `</Sounds>` of `xml` (or returns it unchanged when
/// there is none).
fn insert_before_closing(xml: &str, extra: &str) -> String {
    match xml.rfind("</Sounds>") {
        Some(at) => {
            let mut out = String::with_capacity(xml.len().saturating_add(extra.len()));
            out.push_str(&xml[..at]);
            out.push_str(extra);
            out.push_str(&xml[at..]);
            out
        }
        None => xml.to_owned(),
    }
}

/// The General MIDI program `entry` is written with.
fn written_program(entry: &SoundEntry, program: i32, percussion: bool) -> i32 {
    // A drum track's program is its kit.
    let usual = if percussion { 0 } else { program };
    entry.program.unwrap_or(usual)
}

/// `entry` with the name and path its `<Sound>` gets: a sound added in GuitarScore has no
/// path and takes its program's. The changes to it must say the same, or neither we nor
/// Guitar Pro find it.
fn sound_as_written(entry: &SoundEntry, program: i32, percussion: bool) -> SoundEntry {
    let preset = gm_sounds::gm_sound(written_program(entry, program, percussion), percussion);
    let mut written = entry.clone();
    if written.name.is_empty() {
        written.name = preset.name.to_owned();
    }
    if written.path.is_empty() {
        written.path = preset.path.to_owned();
    }
    written
}

/// GuitarScore addition: one further sound as GP7's `<Sound>` element. Its name, path and
/// program are the entry's own; its RSE chain is the one Guitar Pro gives the program.
fn extra_sound_xml(entry: &SoundEntry, program: i32, percussion: bool) -> String {
    let midi_program = written_program(entry, program, percussion);
    let fallback = gm_sounds::gm_sound(midi_program, percussion);
    let written = sound_as_written(entry, program, percussion);
    let name = written.name.as_str();
    format!(
        "<Sound><Name>{}</Name><Label>{}</Label><Path>{}</Path><Role>{}</Role>\
         <MIDI><LSB>0</LSB><MSB>0</MSB><Program>{midi_program}</Program></MIDI>\
         <RSE><SoundbankPatch>{}</SoundbankPatch>{}</RSE></Sound>",
        cdata(name),
        cdata(name),
        written.path,
        written.role.as_deref().unwrap_or("User"),
        fallback.patch,
        gm_sounds_rse::rse(midi_program, percussion)
    )
}

/// GuitarScore addition: the bars of each line between line (or page) breaks, `"4 4 3"`,
/// or `None` when the track has no breaks.
fn systems_layout(measures: &[Measure]) -> Option<String> {
    let starts: Vec<usize> = measures
        .iter()
        .enumerate()
        .filter(|(index, measure)| {
            *index > 0 && matches!(measure.line_break, LineBreak::Break | LineBreak::Page)
        })
        .map(|(index, _)| index)
        .collect();
    if starts.is_empty() {
        return None;
    }
    let mut counts = Vec::with_capacity(starts.len().saturating_add(1));
    let mut from = 0_usize;
    for start in starts.into_iter().chain(std::iter::once(measures.len())) {
        counts.push(start.saturating_sub(from).to_string());
        from = start;
    }
    Some(counts.join(" "))
}

/// GuitarScore addition: whether a written systems layout starts a new line before the
/// last bar (so it disagrees with a model whose measures have no break).
fn layout_implies_break(layout: &str, measures: usize) -> bool {
    layout
        .split_whitespace()
        .next()
        .and_then(|count| count.parse::<usize>().ok())
        .filter(|count| *count > 0 && *count < measures)
        .is_some()
}

/// GuitarScore addition: Guitar Pro's opaque layout properties (`<XProperties>`), written
/// back exactly as they were read (the design mode's bar scale is one of them). Empty when
/// there are none.
fn xproperties_xml(properties: &[XProperty]) -> String {
    if properties.is_empty() {
        return String::new();
    }
    let mut xml = String::from("<XProperties>");
    for property in properties {
        let value = escape_xml(&property.value);
        let element = match property.kind.as_str() {
            "Int" => "Int",
            "Float" => "Float",
            "Text" => "Text",
            _ => "Double",
        };
        xml.push_str(&format!(
            "<XProperty id=\"{}\"><{element}>{value}</{element}></XProperty>",
            escape_xml(&property.id)
        ));
    }
    xml.push_str("</XProperties>");
    xml
}

/// A staff's capo and tuning as GPIF properties (the tuning only when the file had one).
fn staff_properties(
    strings: &[(i8, i8)],
    has_tuning: bool,
    label: Option<&str>,
    capo: i32,
) -> String {
    let mut xml = format!(
        "<Property name=\"CapoFret\"><Fret>{}</Fret></Property>",
        capo.clamp(0, 127)
    );
    if has_tuning {
        // GuitarScore fix: GPIF lists pitches from the lowest string up; `strings` starts
        // at string 1, the highest.
        let pitches: Vec<String> = strings.iter().rev().map(|(_, p)| p.to_string()).collect();
        // GuitarScore addition: the tuning's name, if the file gave one.
        let label = label
            .map(|l| format!("<Label>{}</Label>", escape_xml(l)))
            .unwrap_or_default();
        xml.push_str(&format!(
            "<Property name=\"Tuning\"><Pitches>{}</Pitches>{label}</Property>",
            pitches.join(" ")
        ));
    }
    xml
}

/// GuitarScore addition: a staff block as Guitar Pro 7 writes it (`<Staff><Properties>`):
/// the modeled capo, fret count and tuning, then the parts kept from the file (a partial
/// capo, a tuning shown with flats, its instrument and label visibility, its name, and the
/// whole chord and diagram libraries).
fn staff_block_properties(
    strings: &[(i8, i8)],
    has_tuning: bool,
    label: Option<&str>,
    capo: i32,
    fret_count: u8,
    kept: &StaffKept,
    libraries: &[String],
) -> String {
    let mut xml = format!(
        "<Property name=\"CapoFret\"><Fret>{}</Fret></Property>\
         <Property name=\"FretCount\"><Number>{}</Number></Property>",
        capo.clamp(0, 127),
        // GuitarScore fix: a fret count Guitar Pro accepts (a GP5 drum track says 87);
        // alphaTab writes 24 always, oxiguitar keeps 1 to 36.
        if (1..=36).contains(&fret_count) {
            fret_count
        } else {
            24
        }
    );
    if let Some(fret) = kept.partial_capo_fret {
        xml.push_str(&format!(
            "<Property name=\"PartialCapoFret\"><Fret>{fret}</Fret></Property>"
        ));
    }
    if let Some(flags) = &kept.partial_capo_flags {
        xml.push_str(&format!(
            "<Property name=\"PartialCapoStringFlags\"><{}>{}</{}></Property>",
            escape_xml(&flags.element),
            escape_xml(&flags.value),
            escape_xml(&flags.element)
        ));
    }
    if has_tuning {
        // GPIF lists pitches from the lowest string up; `strings` starts at string 1.
        let pitches: Vec<String> = strings
            .iter()
            .rev()
            .map(|(_, pitch)| pitch.to_string())
            .collect();
        let flat = if kept.tuning_flat_child {
            "<Flat></Flat>"
        } else {
            ""
        };
        let instrument = kept
            .tuning_instrument
            .as_deref()
            .map(|instrument| format!("<Instrument>{}</Instrument>", escape_xml(instrument)))
            .unwrap_or_default();
        // Guitar Pro writes a `<Label>`, empty when the tuning has no name.
        let label = format!("<Label>{}</Label>", escape_xml(label.unwrap_or_default()));
        let visible = kept
            .label_visible
            .as_deref()
            .map(|visible| format!("<LabelVisible>{}</LabelVisible>", escape_xml(visible)))
            .unwrap_or_default();
        xml.push_str(&format!(
            "<Property name=\"Tuning\"><Pitches>{}</Pitches>{flat}{instrument}{label}{visible}</Property>",
            pitches.join(" ")
        ));
    }
    for library in libraries {
        xml.push_str(library);
    }
    if kept.tuning_flat {
        xml.push_str("<Property name=\"TuningFlat\"><Enable /></Property>");
    }
    if let Some(name) = &kept.name {
        xml.push_str(&format!("<Name>{}</Name>", cdata(name)));
    }
    xml
}

/// The track's two MIDI channels within its port (0-15), as GP7 names them: the channel
/// table entry's, which keeps the file's pair, or else channel and the next one. A drum
/// track plays effects on its own channel, as Guitar Pro writes it (9 and 9).
fn midi_channels(channel: Option<&MidiChannel>, track: &Track) -> (usize, usize) {
    let primary = channel.map_or(track.channel_index % 16, |channel| {
        usize::from(channel.channel % 16)
    });
    let secondary = if track.percussion_track || primary == 9 {
        primary
    } else {
        channel.map_or(primary.saturating_add(1).min(15), |channel| {
            usize::from(channel.effect_channel % 16)
        })
    };
    (primary, secondary)
}

/// The track's MIDI program: GP7's own, else its GP3-5 channel's, else a steel guitar's.
fn track_program(song: &Song, track: &Track) -> i32 {
    track
        .midi_program_gpif
        .or_else(|| {
            song.channels
                .get(track.channel_index)
                .map(|channel| channel.instrument)
        })
        .map_or(25, |program| program.clamp(0, 127))
}
