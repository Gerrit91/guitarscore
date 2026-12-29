//! Reading the score: its titles, its bars, and what every part has on each staff.

use std::collections::BTreeMap;

use super::marks::Marks;
use super::note::{self, ReadBeat, ReadNote};
use super::time::{QUARTER, SLACK, near, written};
use super::tree::Element;
use crate::io::GpResult;
use crate::model::*;

/// The most bars, parts and staves of a part that are read.
const MAX_BARS: usize = 10_000;
const MAX_PARTS: usize = 256;
const MAX_STAVES: usize = 8;
/// The most staff bars after padding every part to the longest one.
const MAX_PART_BARS: usize = 400_000;

/// A score as it is read, before its parts become tracks.
#[derive(Debug, Clone, Default)]
pub(super) struct Score {
    /// The part the key signatures are from, if it is a transposing instrument's: they are
    /// the ones it reads.
    pub(super) key_part: Option<usize>,
    pub(super) song: Titles,
    pub(super) bars: Vec<Bar>,
    /// The first bar is a pickup.
    pub(super) pickup: bool,
    /// The tempos, in order.
    pub(super) tempos: Vec<Tempo>,
    pub(super) parts: Vec<Part>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Titles {
    pub(super) title: String,
    pub(super) subtitle: String,
    pub(super) album: String,
    pub(super) artist: String,
    pub(super) composer: String,
    pub(super) lyricist: String,
    pub(super) transcriber: String,
    pub(super) copyright: String,
}

/// What holds for a bar in every part.
#[derive(Debug, Clone, Default)]
pub(super) struct Bar {
    pub(super) header: MeasureHeader,
    /// How long it lasts.
    pub(super) length: i64,
    /// How long its time signature says: more for a pickup.
    pub(super) whole: i64,
    pub(super) line_break: Option<LineBreak>,
    /// It is not counted: a pickup, or the rest of a bar that is split.
    implicit: bool,
    time: Option<(i8, u16)>,
    free: Option<bool>,
    key: Option<KeySignature>,
    feel: Option<TripletFeel>,
}

impl Bar {
    pub(super) fn set_free(&mut self, free: bool) {
        self.free = Some(free);
    }

    pub(super) fn set_feel(&mut self, feel: TripletFeel) {
        self.feel = Some(feel);
    }
}

/// Where something is: the bar, and how far into it.
pub(super) type At = (usize, i64);

/// A tempo that starts somewhere.
#[derive(Debug, Clone)]
pub(super) struct Tempo {
    pub(super) at: At,
    pub(super) bpm: i16,
    pub(super) mark: TempoMark,
    pub(super) hidden: bool,
    pub(super) name: String,
}

/// An instrument's part.
#[derive(Debug, Clone, Default)]
pub(super) struct Part {
    pub(super) name: String,
    pub(super) short_name: String,
    /// The General MIDI program, from 0, if the file names one.
    pub(super) program: Option<u8>,
    /// The name of its instrument.
    pub(super) instrument: String,
    /// What else says which instrument it is.
    pub(super) sound: String,
    pub(super) volume: Option<f64>,
    pub(super) pan: Option<f64>,
    pub(super) percussion: bool,
    /// The semitones it sounds above what is written.
    pub(super) transpose: i16,
    /// Later notes were written for an instrument in another key.
    pub(super) rewritten: bool,
    /// The octaves its first clef moves the notes (−1 for the G clef with an 8 below it).
    pub(super) clef_octave: Option<i16>,
    pub(super) staves: Vec<Staff>,
    /// Where the pedal goes down, or up.
    pub(super) pedals: Vec<(At, bool)>,
}

/// A staff of a part.
#[derive(Debug, Clone, Default)]
pub(super) struct Staff {
    /// It is tablature.
    pub(super) tab: bool,
    /// There is notation: its own, or the staff's above.
    pub(super) notation: bool,
    /// The open strings by their line, the lowest first, and the capo.
    pub(super) tuning: Vec<(usize, i16)>,
    pub(super) capo: u8,
    pub(super) bars: Vec<StaffBar>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct StaffBar {
    /// By the voice's name: numbers in their order.
    pub(super) voices: BTreeMap<(u32, String), Vec<Event>>,
    pub(super) clef: Option<MeasureClef>,
    pub(super) simile: Option<&'static str>,
}

/// The notes a voice strikes at once, or its rest.
#[derive(Debug, Clone, Default)]
pub(super) struct Event {
    pub(super) at: i64,
    pub(super) length: i64,
    /// How its length is written.
    pub(super) value: Option<Duration>,
    pub(super) grace: bool,
    /// A rest for the whole bar.
    pub(super) whole_bar: bool,
    pub(super) read: ReadBeat,
    pub(super) notes: Vec<ReadNote>,
}

impl Event {
    pub(super) fn end(&self) -> i64 {
        self.at.saturating_add(self.length)
    }
}

impl StaffBar {
    pub(super) fn events_mut(&mut self) -> impl Iterator<Item = &mut Event> {
        self.voices.values_mut().flatten()
    }

    pub(super) fn events(&self) -> impl Iterator<Item = &Event> {
        self.voices.values().flatten()
    }
}

impl Score {
    /// Reads the score in the document `root`.
    pub(super) fn read(root: &Element) -> GpResult<Score> {
        let timewise = match root.name.as_str() {
            "score-partwise" => false,
            "score-timewise" => true,
            _ => return Err("this XML file is not a MusicXML score".into()),
        };
        let mut score = Score {
            song: Titles::read(root),
            ..Score::default()
        };
        let software = root.at(&["identification", "encoding"]);
        let own = software.is_some_and(|encoding| {
            let mut software = encoding.all("software");
            software.any(|name| name.own_text().starts_with("GuitarScore"))
        });
        let list = root.child("part-list").into_iter();
        let heads: Vec<&Element> = list.flat_map(|list| list.all("score-part")).collect();
        let parts = parts(root, timewise);
        if parts.len() > MAX_PARTS {
            return Err("MusicXML: the score has too many parts".into());
        }
        let count = parts.iter().map(|(_, bars)| bars.len()).max().unwrap_or(0);
        let staves = parts.iter().map(|(_, bars)| staff_count(bars));
        if count > MAX_BARS || count.saturating_mul(staves.sum()) > MAX_PART_BARS {
            return Err("MusicXML: the score has too many bars".into());
        }
        if count == 0 {
            return Err("MusicXML: the score has no bars".into());
        }
        score.bars.resize_with(count, Bar::default);
        for (id, bars) in parts {
            let head = heads.iter().find(|head| head.attribute("id") == id);
            let mut reader = Reader::new(&mut score, head.copied(), own);
            for (index, bar) in bars.into_iter().enumerate() {
                reader.bar(index, bar);
            }
            let part = reader.finish();
            score.parts.push(part);
        }
        score.tempos.sort_by_key(|tempo| tempo.at);
        score
            .tempos
            .dedup_by(|later, first| later.at.0 == first.at.0 && near(later.at.1, first.at.1));
        score.settle_bars();
        Ok(score)
    }

    /// Fills in what a bar has from the one before it, and how long each is.
    fn settle_bars(&mut self) {
        let mut time = (4_i8, 4_u16);
        let mut key = KeySignature::default();
        let mut feel = TripletFeel::None;
        let mut free = false;
        // Free time ends with the next time signature or tempo.
        let measured: Vec<usize> = self.tempos.iter().map(|tempo| tempo.at.0).collect();
        let mut start = DURATION_QUARTER_TIME;
        for (index, bar) in self.bars.iter_mut().enumerate() {
            time = bar.time.unwrap_or(time);
            key = bar.key.clone().unwrap_or(key);
            feel = bar.feel.clone().unwrap_or(feel);
            let ends = bar.time.is_some() || measured.binary_search(&index).is_ok();
            free = bar.free.unwrap_or(free && !ends);
            let filled = self.parts.iter().map(|part| {
                let staves = part.staves.iter().filter_map(|staff| staff.bars.get(index));
                let ends = staves.flat_map(StaffBar::events).map(Event::end);
                ends.max().unwrap_or(0)
            });
            let filled = filled.filter(|end| *end > 0);
            // One part with too many notes does not make the bar longer for the others.
            let least = filled.clone().min().unwrap_or(0);
            let filled = filled.max().unwrap_or(0);
            let written = bar_length(time);
            let short = filled > 0 && filled < written.saturating_sub(SLACK);
            let long = least > written.saturating_add(SLACK);
            let pickup = short && index == 0;
            self.pickup |= pickup;
            // A bar split in two, or one with more notes than its time says.
            let own = if long || (short && bar.implicit && !pickup) {
                signature_of(filled, time.1)
            } else {
                None
            };
            let own = own.unwrap_or(time);
            bar.whole = bar_length(own);
            bar.length = if pickup { filled } else { bar.whole };
            let header = &mut bar.header;
            header.number = u16::try_from(index.saturating_add(1)).unwrap_or(u16::MAX);
            header.start = start;
            header.time_signature.numerator = own.0;
            header.time_signature.denominator.value = own.1;
            header.key_signature = key.clone();
            header.triplet_feel = feel.clone();
            header.free_time = free;
            let ticks = i64::from(own.0)
                .saturating_mul(DURATION_QUARTER_TIME.saturating_mul(4))
                .checked_div(i64::from(own.1));
            start = start.saturating_add(ticks.unwrap_or(0));
        }
    }
}

/// The length of a bar in `(beats, note)` time.
fn bar_length((beats, note): (i8, u16)) -> i64 {
    let whole = QUARTER.saturating_mul(4).saturating_mul(i64::from(beats));
    whole.checked_div(i64::from(note)).unwrap_or(0)
}

/// The time of a bar that lasts `length`, counted in `note`s if it can be.
fn signature_of(length: i64, note: u16) -> Option<(i8, u16)> {
    [note, 4, 8, 16, 32, 64].into_iter().find_map(|note| {
        let one = bar_length((1, note)).max(1);
        let beats = length.saturating_add(one / 2).checked_div(one)?;
        let beats = i8::try_from(beats).ok().filter(|beats| *beats > 0)?;
        near(bar_length((beats, note)), length).then_some((beats, note))
    })
}

/// Count the staves that staff_bar can create, before allocating any padded bars.
fn staff_count(bars: &[&Element]) -> usize {
    let mut count = 1;
    for element in bars.iter().flat_map(|bar| &bar.children) {
        match element.name.as_str() {
            "note" => count = count.max(staff_of(element)),
            "attributes" => {
                count = count.max(element.number("staves").unwrap_or(1));
                for staff in element.all("clef").chain(element.all("staff-details")) {
                    count = count.max(staff.attribute("number").parse().unwrap_or(1));
                }
            }
            _ => {}
        }
    }
    count.min(MAX_STAVES)
}

/// Every part's bars.
fn parts(root: &Element, timewise: bool) -> Vec<(&str, Vec<&Element>)> {
    if !timewise {
        let parts = root.all("part");
        return parts
            .map(|part| (part.attribute("id"), part.all("measure").collect()))
            .collect();
    }
    let mut parts: Vec<(&str, Vec<&Element>)> = Vec::new();
    let mut places: BTreeMap<&str, usize> = BTreeMap::new();
    for part in root.all("measure").flat_map(|bar| bar.all("part")) {
        let id = part.attribute("id");
        let place = *places.entry(id).or_insert_with(|| {
            parts.push((id, Vec::new()));
            parts.len().saturating_sub(1)
        });
        if let Some((_, bars)) = parts.get_mut(place) {
            bars.push(part);
        }
    }
    parts
}

impl Titles {
    fn read(root: &Element) -> Titles {
        let work = root
            .child("work")
            .map_or("", |work| work.text("work-title"));
        let movement = root.text("movement-title");
        let (title, album) = if movement.is_empty() {
            (work, "")
        } else {
            (movement, work)
        };
        let mut titles = Titles {
            title: line(title),
            album: line(album),
            ..Titles::default()
        };
        let Some(about) = root.child("identification") else {
            return titles;
        };
        titles.copyright = line(about.text("rights"));
        for creator in about.all("creator") {
            let own = match creator.attribute("type") {
                "lyricist" | "poet" => &mut titles.lyricist,
                "artist" => &mut titles.artist,
                "transcriber" | "arranger" => &mut titles.transcriber,
                _ => &mut titles.composer,
            };
            if own.is_empty() {
                *own = line(creator.own_text());
            }
        }
        let more = about.child("miscellaneous").into_iter();
        for field in more.flat_map(|more| more.all("miscellaneous-field")) {
            let own = match field.attribute("name") {
                "subtitle" => &mut titles.subtitle,
                // Where MuseScore keeps one.
                "artist" if titles.artist.is_empty() => &mut titles.artist,
                _ => continue,
            };
            *own = line(field.own_text());
        }
        titles
    }
}

/// `text` on one line.
pub(super) fn line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Reads one part.
struct Reader<'a> {
    score: &'a mut Score,
    part: Part,
    /// It has the song's key: it is the first that is written as it sounds.
    own: bool,
    /// The drums by the ids of their instruments.
    drums: BTreeMap<&'a str, i16>,
    marks: Marks,
    /// Divisions of a quarter note.
    divisions: i64,
    /// Whether the part has notes: they keep the transposition they were read with.
    has_notes: bool,
    /// Semitones from a pitch read here to the one the part's own transposition writes:
    /// not 0 once the player has changed to an instrument in another key.
    shift: i16,
    clefs: Vec<Option<MeasureClef>>,
    ending: u8,
    /// How many bars a repeated bar's sign repeats, and how many bars have it so far.
    simile: Option<(usize, usize)>,
}

impl<'a> Reader<'a> {
    fn new(score: &'a mut Score, head: Option<&'a Element>, own: bool) -> Self {
        let mut part = Part::default();
        let mut drums = BTreeMap::new();
        if let Some(head) = head {
            part.name = line(head.text("part-name"));
            part.short_name = line(head.text("part-abbreviation"));
            if let Some(instrument) = head.child("score-instrument") {
                part.instrument = line(instrument.text("instrument-name"));
            }
            for instrument in head.all("score-instrument") {
                part.sound.push_str(instrument.text("instrument-name"));
                part.sound.push(' ');
                part.sound.push_str(instrument.text("instrument-sound"));
                part.sound.push(' ');
            }
            for midi in head.all("midi-instrument") {
                let program = midi.number::<u8>("midi-program");
                let program = program.and_then(|own| own.checked_sub(1));
                part.program = part.program.or(program.filter(|own| *own < 128));
                part.volume = part.volume.or(midi.number("volume"));
                part.pan = part.pan.or(midi.number("pan"));
                part.percussion |= midi.text("midi-channel") == "10";
                if let Some(key) = midi.number::<i16>("midi-unpitched") {
                    drums.insert(midi.attribute("id"), key.saturating_sub(1).clamp(0, 127));
                }
            }
        }
        Reader {
            score,
            part,
            own,
            drums,
            marks: Marks::default(),
            divisions: 1,
            has_notes: false,
            shift: 0,
            clefs: Vec::new(),
            ending: 0,
            simile: None,
        }
    }

    /// `divisions` as a length here.
    fn length(&self, divisions: f64) -> i64 {
        // Within what an i64 holds; a bar is far shorter.
        #[allow(clippy::cast_possible_truncation, clippy::cast_precision_loss)]
        {
            let length = divisions * QUARTER as f64 / self.divisions as f64;
            length.clamp(-1e15, 1e15).round() as i64
        }
    }

    fn duration(&self, element: &Element, name: &str) -> i64 {
        self.length(element.number(name).unwrap_or(0.0))
    }

    /// The staff `number`, counted from 1, of bar `index`.
    fn staff_bar(&mut self, number: usize, index: usize) -> Option<&mut StaffBar> {
        let place = number.clamp(1, MAX_STAVES).saturating_sub(1);
        if self.part.staves.len() <= place {
            let count = place.saturating_add(1);
            self.part.staves.resize_with(count, Staff::default);
        }
        let bars = &mut self.part.staves.get_mut(place)?.bars;
        if bars.len() <= index {
            bars.resize_with(index.saturating_add(1), StaffBar::default);
        }
        bars.get_mut(index)
    }

    fn bar(&mut self, index: usize, bar: &'a Element) {
        let mut at = 0_i64;
        // Where the last note started: the others of its chord do, too.
        let mut struck = 0_i64;
        if let Some(own) = self.score.bars.get_mut(index) {
            own.implicit |= bar.attribute("implicit") == "yes";
            own.header.repeat_alternative |= self.ending;
        }
        self.staff_bar(1, index);
        for element in &bar.children {
            match element.name.as_str() {
                "attributes" => {
                    self.attributes(index, at, element);
                }
                "note" => {
                    let chord = element.has("chord");
                    let duration = if element.has("grace") {
                        0
                    } else {
                        self.duration(element, "duration").max(0)
                    };
                    let from = if chord { struck } else { at };
                    if !element.has("cue") {
                        self.note(index, from, duration, chord, element);
                    }
                    if !chord {
                        struck = at;
                        at = at.saturating_add(duration);
                    }
                }
                "backup" => at = at.saturating_sub(self.duration(element, "duration")).max(0),
                "forward" => at = at.saturating_add(self.duration(element, "duration").max(0)),
                "direction" => {
                    let place = at.saturating_add(self.duration(element, "offset")).max(0);
                    let staff = staff_of(element);
                    self.marks
                        .direction(self.score, (index, place), staff, element);
                }
                "sound" => {
                    let place = at.saturating_add(self.duration(element, "offset")).max(0);
                    self.marks
                        .sound(self.score, (index, place), "", false, element);
                }
                "harmony" => {
                    let place = at.saturating_add(self.duration(element, "offset")).max(0);
                    self.marks
                        .harmony((index, place), staff_of(element), element);
                }
                "barline" => self.barline(index, element),
                "print" if self.own => {
                    let line_break = match (
                        element.attribute("new-page"),
                        element.attribute("new-system"),
                    ) {
                        ("yes", _) => LineBreak::Page,
                        (_, "yes") => LineBreak::Break,
                        _ => continue,
                    };
                    if let Some(own) = self.score.bars.get_mut(index) {
                        own.line_break = Some(line_break);
                    }
                }
                _ => {}
            }
        }
        if let Some((count, so_far)) = &mut self.simile
            && *count <= 2
            && index >= *count
        {
            let sign = match (*count, *so_far % 2) {
                (1, _) => "Simple",
                (_, 0) => "FirstOfDouble",
                _ => "SecondOfDouble",
            };
            *so_far = so_far.saturating_add(1);
            for staff in &mut self.part.staves {
                if let Some(bar) = staff.bars.get_mut(index) {
                    bar.simile = Some(sign);
                    // The notes are those of the bars before.
                    bar.voices.clear();
                }
            }
        }
        for (place, clef) in self.clefs.clone().into_iter().enumerate() {
            if let Some(bar) = self.staff_bar(place.saturating_add(1), index) {
                bar.clef = bar.clef.take().or(clef);
            }
        }
    }

    fn attributes(&mut self, index: usize, at: i64, attributes: &Element) {
        if let Some(divisions) = attributes.number::<f64>("divisions")
            && let Some(divisions) = whole(divisions)
        {
            self.divisions = divisions;
        }
        if let Some(staves) = attributes.number::<usize>("staves") {
            self.staff_bar(staves, index);
        }
        if let Some(transpose) = attributes.child("transpose") {
            let octaves = transpose.number::<i16>("octave-change").unwrap_or(0);
            let chromatic = transpose.number::<f64>("chromatic").unwrap_or(0.0);
            let chromatic = (-24..=24_i16).find(|own| (f64::from(*own) - chromatic).abs() < 0.5);
            let semitones = octaves.clamp(-4, 4).saturating_mul(12);
            let transpose = semitones.saturating_add(chromatic.unwrap_or(0));
            if self.has_notes {
                // A track has one transposition: what follows is written for the first
                // instrument, and sounds as the new one does.
                self.shift = transpose.saturating_sub(self.part.transpose);
                self.part.rewritten |= self.shift != 0 && !self.part.percussion;
            } else {
                self.part.transpose = transpose;
            }
        }
        for clef in attributes.all("clef") {
            self.clef(index, at, clef);
        }
        for details in attributes.all("staff-details") {
            self.strings(index, details);
        }
        for style in attributes.all("measure-style") {
            if let Some(repeat) = style.child("measure-repeat") {
                let count = repeat.own_text().parse().unwrap_or(1);
                self.simile = (repeat.attribute("type") == "start").then_some((count, 0));
            }
        }
        let first = self.score.parts.iter().all(|part| {
            // A part in its own key is read as it sounds: another says the song's key.
            part.percussion || part.transpose.checked_rem(12) != Some(0)
        });
        let own_key = first && !self.part.percussion;
        let sounding = self.part.transpose.checked_rem(12) == Some(0);
        let own_index = self.score.parts.len();
        let Some(bar) = self.score.bars.get_mut(index) else {
            return;
        };
        if let Some(key) = attributes.child("key").filter(|_| own_key)
            && (sounding || bar.key.is_none())
        {
            self.score.key_part = (!sounding).then_some(own_index);
            bar.key = Some(KeySignature {
                key: key_shifted(
                    key.number::<i8>("fifths").unwrap_or(0).clamp(-7, 7),
                    i32::from(self.shift),
                ),
                is_minor: key.text("mode") == "minor",
            });
        }
        if let Some(time) = attributes.child("time") {
            if time.has("senza-misura") {
                bar.free = Some(true);
            }
            bar.time = bar.time.or_else(|| time_of(time));
        }
    }

    fn clef(&mut self, index: usize, at: i64, clef: &Element) {
        let number = clef.attribute("number").parse().unwrap_or(1);
        if clef.text("sign") != "TAB" && self.part.clef_octave.is_none() {
            let octaves = clef.number::<i16>("clef-octave-change").unwrap_or(0);
            self.part.clef_octave = Some(octaves.clamp(-3, 3));
        }
        let kind = match (clef.text("sign"), clef.text("line")) {
            ("F", _) => MeasureClef::Bass,
            ("C", "4") => MeasureClef::Tenor,
            ("C", _) => MeasureClef::Alto,
            ("G", _) => MeasureClef::Treble,
            (sign, _) => {
                self.part.percussion |= sign == "percussion";
                self.staff_bar(number, index);
                let place = number.saturating_sub(1);
                if let Some(staff) = self.part.staves.get_mut(place) {
                    staff.tab |= sign == "TAB";
                }
                return;
            }
        };
        if let Some(bar) = self.staff_bar(number, index)
            && at == 0
        {
            bar.clef = Some(kind.clone());
        }
        let place = number.clamp(1, MAX_STAVES).saturating_sub(1);
        if self.clefs.len() <= place {
            self.clefs.resize(place.saturating_add(1), None);
        }
        if let Some(own) = self.clefs.get_mut(place) {
            // In the middle of a bar it holds from the next one.
            if at > 0 {
                let before = own.take();
                if let Some(bar) = self.staff_bar(number, index) {
                    bar.clef = bar.clef.take().or(before);
                }
            }
        }
        if let Some(own) = self.clefs.get_mut(place) {
            *own = Some(kind);
        }
    }

    fn strings(&mut self, index: usize, details: &Element) {
        let number = details.attribute("number").parse().unwrap_or(1);
        self.staff_bar(number, index);
        let Some(staff) = self.part.staves.get_mut(number.saturating_sub(1)) else {
            return;
        };
        let strings = details.all("staff-tuning").filter_map(|string| {
            let line = string.attribute("line").parse::<usize>().ok()?;
            let alter = string.number("tuning-alter").unwrap_or(0.0);
            let octave = string.number("tuning-octave")?;
            let pitch = note::pitch_of(string.text("tuning-step"), alter, octave)?;
            (1..=12).contains(&line).then_some((line, pitch))
        });
        let mut strings: Vec<(usize, i16)> = strings.collect();
        strings.sort_unstable();
        strings.dedup_by_key(|(line, _)| *line);
        // A song has one tuning: the first.
        if staff.tuning.is_empty() {
            staff.tuning = strings;
            staff.capo = details.number::<u8>("capo").unwrap_or(0).min(24);
        }
    }

    fn note(&mut self, index: usize, at: i64, length: i64, chord: bool, element: &Element) {
        let grace = element.has("grace");
        let rest = element.has("rest");
        if length == 0 && !grace {
            return;
        }
        let read = if rest {
            None
        } else if let Some(pitch) = element.child("pitch") {
            let alter = pitch.number("alter").unwrap_or(0.0);
            let octave = pitch.number("octave").unwrap_or(4);
            let read = note::pitch_of(pitch.text("step"), alter, octave);
            read.map(|pitch| pitch.saturating_add(self.shift))
        } else {
            let id = element.child("instrument");
            let id = id.map_or("", |instrument| instrument.attribute("id"));
            let known = self.drums.get(id).copied();
            let head = element.text("notehead");
            self.part.percussion = true;
            Some(known.unwrap_or_else(|| note::usual_drum(element, head == "x")))
        };
        if read.is_none() && !rest {
            return;
        }
        self.has_notes |= !rest;
        let (own, percussion) = (self.own, self.part.percussion);
        let (mut own_note, own_beat) = note::read(element, read.unwrap_or(0), percussion, own);
        // Another instrument's spelling is not the one of the pitch written now.
        let pitch = element.child("pitch").filter(|_| self.shift == 0);
        own_note.spelled = pitch.and_then(note::spelled);
        let voice = element.text("voice");
        let voice = (voice.parse().unwrap_or(1), voice.to_owned());
        let Some(bar) = self.staff_bar(staff_of(element), index) else {
            return;
        };
        let events = bar.voices.entry(voice).or_default();
        let last = events
            .last_mut()
            .filter(|last| chord && last.at == at && last.grace == grace && !last.notes.is_empty());
        if let Some(event) = last {
            event.read.join(own_beat);
            event.notes.push(own_note);
            return;
        }
        events.push(Event {
            at,
            length,
            value: written(element),
            grace,
            whole_bar: element
                .child("rest")
                .is_some_and(|rest| rest.attribute("measure") == "yes"),
            read: own_beat,
            notes: if rest { Vec::new() } else { vec![own_note] },
        });
    }

    fn barline(&mut self, index: usize, barline: &Element) {
        let left = barline.attribute("location") == "left";
        let Some(bar) = self.score.bars.get_mut(index) else {
            return;
        };
        let header = &mut bar.header;
        if let Some(ending) = barline.child("ending") {
            if ending.attribute("type") == "start" {
                self.ending = endings(ending.attribute("number"));
                header.repeat_alternative |= self.ending;
            } else {
                self.ending = 0;
            }
        }
        if let Some(repeat) = barline.child("repeat") {
            if repeat.attribute("direction") == "forward" {
                header.repeat_open = true;
            } else {
                let times = repeat.attribute("times").parse::<i8>().unwrap_or(2);
                header.repeat_close = times.saturating_sub(1).max(1);
            }
        }
        header.double_bar |= !left && barline.text("bar-style") == "light-light";
    }

    fn finish(mut self) -> Part {
        let count = self.score.bars.len();
        let mut part = self.part;
        for staff in &mut part.staves {
            staff.bars.resize_with(count, StaffBar::default);
            staff.notation = !staff.tab;
        }
        let joined = join_tabs(&mut part.staves);
        self.marks.apply(&mut part, &joined);
        part.pedals = self.marks.pedals;
        for (index, bar) in self.score.bars.iter_mut().enumerate() {
            let staves = part.staves.iter().filter_map(|staff| staff.bars.get(index));
            for event in staves
                .flat_map(StaffBar::events)
                .filter(|event| !event.grace)
            {
                let Some(kind) = event.read.fermata else {
                    continue;
                };
                let place = quarters(event.at);
                let fermatas = &mut bar.header.fermatas;
                if fermatas.iter().all(|(_, other, _)| *other != place) {
                    fermatas.push((kind.to_owned(), place, String::new()));
                }
            }
        }
        part
    }
}

/// `number` if it is a sensible count.
fn whole(number: f64) -> Option<i64> {
    #[allow(clippy::cast_possible_truncation)]
    (1.0..1e9)
        .contains(&number)
        .then_some(number.round() as i64)
}

fn staff_of(element: &Element) -> usize {
    element.number("staff").unwrap_or(1)
}

/// The place `at` as Guitar Pro writes it: a fraction of quarter notes.
fn quarters(at: i64) -> String {
    let found = (1..=48_i64).find_map(|parts| {
        let part = QUARTER.checked_div(parts)?;
        let count = at.saturating_add(part / 2).checked_div(part)?;
        near(count.saturating_mul(part), at).then(|| format!("{count}/{parts}"))
    });
    found.unwrap_or_else(|| "0/1".to_owned())
}

/// The endings `1, 2` as bits.
fn endings(numbers: &str) -> u8 {
    let numbers = numbers.split(|sign: char| !sign.is_ascii_digit());
    let numbers = numbers.filter_map(|number| number.parse::<u32>().ok());
    numbers.fold(0, |all, number| {
        let bit = number.checked_sub(1).and_then(|bit| 1_u8.checked_shl(bit));
        all | bit.unwrap_or(0)
    })
}

/// The time signature: several added together become one.
fn time_of(time: &Element) -> Option<(i8, u16)> {
    let beats = time.all("beats").map(|beats| {
        let parts = beats.own_text().split('+');
        let parts = parts.map(|part| part.trim().parse::<u16>().unwrap_or(0));
        parts.fold(0_u16, u16::saturating_add)
    });
    let notes = time.all("beat-type");
    let notes = notes.map(|note| note.own_text().parse::<u16>().unwrap_or(0));
    let pairs: Vec<(u16, u16)> = beats.zip(notes).collect();
    let note = pairs.iter().map(|(_, note)| *note).max()?;
    let known = |note: u16| note.is_power_of_two() && note <= 128;
    if !pairs.iter().all(|(_, note)| known(*note)) {
        return None;
    }
    let beats = pairs.iter().fold(0_u16, |sum, (beats, own)| {
        let each = note.checked_div(*own).unwrap_or(1);
        sum.saturating_add(beats.saturating_mul(each))
    });
    let beats = i8::try_from(beats).ok().filter(|beats| *beats > 0)?;
    Some((beats, note))
}

/// Joins a tab staff with the notation staff above it where both have the same notes: it says
/// on which strings they are. Returns the staff that every staff has become.
fn join_tabs(staves: &mut Vec<Staff>) -> Vec<usize> {
    let mut joined: Vec<Staff> = Vec::new();
    let mut places = Vec::new();
    for staff in std::mem::take(staves) {
        let above = joined.last_mut().filter(|above| staff.tab && !above.tab);
        if let Some(above) = above
            && same_notes(above, &staff)
        {
            for (own, tab) in above.bars.iter_mut().zip(&staff.bars) {
                pair(own, tab, |own, tab| own.join(tab));
            }
            above.tab = true;
            above.tuning = staff.tuning;
            above.capo = staff.capo;
        } else {
            joined.push(staff);
        }
        places.push(joined.len().saturating_sub(1));
    }
    *staves = joined;
    places
}

/// Whether most notes of `one` are on `tab`, too.
fn same_notes(one: &Staff, tab: &Staff) -> bool {
    let mut both = 0_usize;
    let mut own = 0_usize;
    let mut tabbed = 0_usize;
    for (one, tab) in one.bars.iter().zip(&tab.bars) {
        // The other staff may leave out the notes that are held.
        let struck = |bar: &StaffBar| {
            let notes = bar.events().flat_map(|event| &event.notes);
            notes.filter(|note| !note.tied).count()
        };
        own = own.saturating_add(struck(one));
        tabbed = tabbed.saturating_add(struck(tab));
        pair(&mut one.clone(), tab, |own, _| {
            both = both.saturating_add(usize::from(!own.tied));
        });
    }
    both.saturating_mul(2) >= own.max(tabbed)
}

/// Calls `join` with every note of `own` and the one that is the same on `tab`.
fn pair(own: &mut StaffBar, tab: &StaffBar, mut join: impl FnMut(&mut ReadNote, &ReadNote)) {
    let mut left: Vec<(i64, bool, &ReadNote)> = tab
        .events()
        .flat_map(|event| {
            let notes = event.notes.iter();
            notes.map(|note| (event.at, event.grace, note))
        })
        .collect();
    left.sort_by_key(|(at, ..)| *at);
    for event in own.events_mut() {
        for note in &mut event.notes {
            let from = left.partition_point(|(at, ..)| *at < event.at.saturating_sub(SLACK));
            let there = left.iter().skip(from);
            let there = there.take_while(|(at, ..)| *at <= event.at.saturating_add(SLACK));
            let same = there
                .enumerate()
                .find(|(_, (_, grace, other))| *grace == event.grace && other.pitch == note.pitch);
            if let Some((place, _)) = same {
                let (.., other) = left.remove(from.saturating_add(place));
                join(note, other);
            }
        }
    }
}
