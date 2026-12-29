//! A part's bars: signatures, barlines, and the signs above and below the staves.

use std::fmt::Display;

use gscore_model::{
    BeatKind, Clef, Direction, Duration, Dynamic, Feel, Fermata, InstrumentKind, KeySignature,
    MeasureIndex, MeasureView, ModelError, SimileMark, Song, StringTuning, SystemBreak, TempoMark,
    TimeSignature, TrackView,
};

use super::harmony;
use super::links::StaffLinks;
use super::note::{self, Length, Place};
use super::timing::Divisions;
use super::xml::Xml;

/// The most voices of a staff: the next staff's are counted on from them.
const VOICES: usize = 4;

/// A staff of a part.
pub(super) struct Staff<'a> {
    pub(super) view: &'a TrackView<'a>,
    pub(super) links: &'a StaffLinks,
    /// The strings of a tab staff.
    pub(super) tuning: Option<Vec<StringTuning>>,
    /// Strings and frets are written on it.
    pub(super) strings: bool,
    /// Signs that hold for its notation and its tab are written here.
    pub(super) first: bool,
}

/// A sign at a place in the bar, not at a note.
struct Sign {
    at: u64,
    above: bool,
    /// Its direction types; none for a sound that is not seen.
    types: String,
    /// What it does to the playback: an attribute of `sound`, or a swing.
    sound: Option<(&'static str, String)>,
    swing: Option<(u8, u8, &'static str)>,
}

impl Sign {
    fn new(at: u64, types: Xml) -> Self {
        Sign {
            at,
            above: true,
            types: types.finish(),
            sound: None,
            swing: None,
        }
    }

    fn words(at: u64, text: &str) -> Self {
        let mut types = Xml::default();
        types.open("direction-type", &[]);
        types.leaf("words", text);
        Sign::new(at, types)
    }

    fn sounding(mut self, name: &'static str, value: impl Display) -> Self {
        self.sound = Some((name, value.to_string()));
        self
    }

    /// Writes it while the score is at `now`.
    fn write(&self, xml: &mut Xml, now: u64, staff: usize) {
        let later = self.at.saturating_sub(now);
        let sound = |xml: &mut Xml, offset: bool| {
            if self.sound.is_none() && self.swing.is_none() {
                return;
            }
            let own = self
                .sound
                .iter()
                .map(|(name, value)| (*name, value as &dyn Display));
            let attributes: Vec<(&str, &dyn Display)> = own.collect();
            xml.open("sound", &attributes);
            if let Some((first, second, kind)) = self.swing {
                xml.open("swing", &[]);
                if first == second {
                    xml.empty("straight", &[]);
                } else {
                    xml.leaf("first", first);
                    xml.leaf("second", second);
                    xml.leaf("swing-type", kind);
                }
                xml.close();
            }
            if offset && later > 0 {
                xml.leaf("offset", later);
            }
            xml.close();
        };
        if self.types.is_empty() {
            sound(xml, true);
            return;
        }
        let placement = if self.above { "above" } else { "below" };
        xml.open("direction", &[("placement", &placement)]);
        xml.raw(&self.types);
        if later > 0 {
            xml.leaf_with("offset", &[("sound", &"yes")], later);
        }
        xml.leaf("staff", staff);
        sound(xml, false);
        xml.close();
    }
}

/// Writes the bars of a part.
pub(super) struct Bars<'a> {
    song: &'a Song,
    divisions: Divisions,
    part: usize,
    staves: &'a [Staff<'a>],
    /// What the bar before had, to write only what changes.
    time: Option<TimeSignature>,
    key: Option<KeySignature>,
    clefs: Vec<Option<Clef>>,
    simile: Option<SimileMark>,
    feel: Feel,
    free: bool,
    tempo: u32,
    dynamics: Vec<Dynamic>,
}

impl<'a> Bars<'a> {
    pub(super) fn new(
        song: &'a Song,
        divisions: Divisions,
        part: usize,
        staves: &'a [Staff<'a>],
    ) -> Self {
        Bars {
            song,
            divisions,
            part,
            staves,
            time: None,
            key: None,
            clefs: vec![None; staves.len()],
            simile: None,
            feel: Feel::None,
            free: false,
            tempo: 0,
            dynamics: vec![Dynamic::DEFAULT; staves.len()],
        }
    }

    pub(super) fn write(mut self, xml: &mut Xml) -> Result<(), ModelError> {
        for bar in (0..self.song.measure_count()).map(MeasureIndex::new) {
            self.bar(xml, bar)?;
        }
        Ok(())
    }

    fn bar(&mut self, xml: &mut Xml, bar: MeasureIndex) -> Result<(), ModelError> {
        let Some(first) = self.staves.first() else {
            return Ok(());
        };
        let Some(measure) = first.view.measure(bar) else {
            return Ok(());
        };
        let time = measure.time_signature()?;
        // A pickup bar is shorter than its time signature on purpose.
        let number = bar.get().saturating_add(1);
        if self.song.pickup() && bar.get() == 0 {
            xml.open("measure", &[("number", &number), ("implicit", &"yes")]);
        } else {
            xml.open("measure", &[("number", &number)]);
        }
        if self.part == 1 {
            match measure.system_break() {
                SystemBreak::Line => xml.empty("print", &[("new-system", &"yes")]),
                SystemBreak::Page => xml.empty("print", &[("new-page", &"yes")]),
                SystemBreak::None | SystemBreak::Keep => {}
            }
        }
        self.attributes(xml, &measure, time)?;
        self.left_barline(xml, bar);
        let mut signs = if self.part == 1 {
            self.song_signs(bar, time)
        } else {
            Vec::new()
        };
        for (at, down) in self.song.pedal_marks(first.view.index(), bar) {
            let mut types = Xml::default();
            types.open("direction-type", &[]);
            let kind = if down { "start" } else { "stop" };
            types.empty("pedal", &[("type", &kind), ("line", &"yes")]);
            let mut sign = Sign::new(self.divisions.share(f64::from(at), time), types)
                .sounding("damper-pedal", if down { "yes" } else { "no" });
            sign.above = false;
            signs.push(sign);
        }
        signs.sort_by_key(|sign| sign.at);
        let mut written = 0;
        for (index, staff) in self.staves.iter().enumerate() {
            let dynamic = self.dynamics.get_mut(index);
            let mut writer = StaffBar {
                song: self.song,
                divisions: self.divisions,
                part: self.part,
                staff,
                number: index.saturating_add(1),
                bar,
                time,
                sharps: self.key.map_or(0, |key| key.key),
            };
            writer.write(xml, &mut signs, dynamic, &mut written)?;
        }
        self.right_barline(xml, bar);
        xml.close();
        Ok(())
    }

    /// The signatures, clefs and strings that change here.
    fn attributes(
        &mut self,
        xml: &mut Xml,
        measure: &MeasureView<'_>,
        time: TimeSignature,
    ) -> Result<(), ModelError> {
        let mut own = Xml::default();
        let start = self.time.is_none();
        if start {
            own.leaf("divisions", self.divisions.get());
        }
        let key = self.song.key_signature(measure.index());
        let percussion = self.staves.iter().all(|staff| staff.view.is_percussion());
        if key != self.key || start {
            let key = key.filter(|_| !percussion);
            own.open("key", &[]);
            let fifths = key.map_or(0, |key| key.key);
            let first = self.staves.first();
            own.leaf(
                "fifths",
                first.map_or(fifths, |staff| staff.view.shown_key(fifths)),
            );
            let minor = key.is_some_and(|key| key.minor);
            own.leaf("mode", if minor { "minor" } else { "major" });
            own.close();
        }
        self.key = key;
        if self.time != Some(time) {
            own.open("time", &[]);
            own.leaf("beats", time.numerator());
            own.leaf("beat-type", time.denominator());
            own.close();
        }
        self.time = Some(time);
        if start && self.staves.len() > 1 {
            own.leaf("staves", self.staves.len());
        }
        for (index, staff) in self.staves.iter().enumerate() {
            let number = index.saturating_add(1);
            if staff.tuning.is_some() {
                if start {
                    own.open("clef", &[("number", &number)]);
                    own.leaf("sign", "TAB");
                    own.leaf("line", 5);
                    own.close();
                }
                continue;
            }
            let clef = clef(staff.view, measure.index())?;
            if let Some(before) = self.clefs.get_mut(index)
                && *before != Some(clef)
            {
                *before = Some(clef);
                write_clef(&mut own, staff.view, clef, number);
            }
        }
        if start {
            for (index, staff) in self.staves.iter().enumerate() {
                strings(&mut own, staff, index.saturating_add(1))?;
            }
            let transpose = self
                .staves
                .first()
                .map_or(0, |staff| staff.view.transpose());
            let instrument = self.staves.first().map(|staff| &staff.view);
            let (chromatic, octave) = instrument.map_or((0, 0), |view| super::transposition(view));
            let semitones = transpose.saturating_add(chromatic);
            if semitones != 0 || octave != 0 {
                own.open("transpose", &[]);
                if chromatic != 0 {
                    own.leaf("diatonic", letters(semitones));
                }
                own.leaf("chromatic", semitones);
                if octave != 0 {
                    own.leaf("octave-change", octave);
                }
                own.close();
            }
        }
        self.repeat_sign(&mut own, measure.simile_mark());
        if !own.is_empty() {
            xml.open("attributes", &[]);
            xml.raw(&own.finish());
            xml.close();
        }
        Ok(())
    }

    /// The sign that a bar, or two, are played again.
    fn repeat_sign(&mut self, xml: &mut Xml, simile: Option<SimileMark>) {
        let bars = |mark: SimileMark| match mark {
            SimileMark::Simple => 1,
            SimileMark::FirstOfDouble | SimileMark::SecondOfDouble => 2,
        };
        let before = self.simile.map(bars);
        let now = simile.map(bars);
        self.simile = simile;
        if before == now {
            return;
        }
        xml.open("measure-style", &[]);
        match now {
            Some(count) => {
                let attributes: [(&str, &dyn Display); 2] =
                    [("type", &"start"), ("slashes", &count)];
                xml.leaf_with("measure-repeat", &attributes, count);
            }
            None => xml.leaf_with("measure-repeat", &[("type", &"stop")], ""),
        }
        xml.close();
    }

    /// The endings `bar` belongs to, as MusicXML counts them: `1,2`.
    fn endings(&self, bar: Option<usize>) -> String {
        let repeat = bar.and_then(|bar| self.song.repeat(MeasureIndex::new(bar)));
        let set = repeat.map_or(0, |repeat| repeat.endings);
        let numbers = (0..8_u32).filter(|bit| set.checked_shr(*bit).unwrap_or(0) & 1 == 1);
        let numbers = numbers.map(|bit| bit.saturating_add(1).to_string());
        numbers.collect::<Vec<_>>().join(",")
    }

    fn left_barline(&self, xml: &mut Xml, bar: MeasureIndex) {
        let opens = self.song.repeat(bar).is_some_and(|repeat| repeat.start);
        let endings = self.endings(Some(bar.get()));
        let starts = !endings.is_empty() && endings != self.endings(bar.get().checked_sub(1));
        if !opens && !starts {
            return;
        }
        xml.open("barline", &[("location", &"left")]);
        if opens {
            xml.leaf("bar-style", "heavy-light");
        }
        if starts {
            xml.empty("ending", &[("number", &endings), ("type", &"start")]);
        }
        if opens {
            xml.empty("repeat", &[("direction", &"forward")]);
        }
        xml.close();
    }

    fn right_barline(&self, xml: &mut Xml, bar: MeasureIndex) {
        let next = bar.get().saturating_add(1);
        let last = next >= self.song.measure_count();
        let closes = self.song.repeat(bar).and_then(|repeat| repeat.end_repeats);
        let endings = self.endings(Some(bar.get()));
        let ends = !endings.is_empty() && (last || endings != self.endings(Some(next)));
        let double = self.song.double_bar(bar) == Some(true);
        if closes.is_none() && !ends && !double && !last {
            return;
        }
        xml.open("barline", &[("location", &"right")]);
        if closes.is_some() || last {
            xml.leaf("bar-style", "light-heavy");
        } else if double {
            xml.leaf("bar-style", "light-light");
        }
        if ends {
            let kind = if closes.is_some() {
                "stop"
            } else {
                "discontinue"
            };
            xml.empty("ending", &[("number", &endings), ("type", &kind)]);
        }
        if let Some(repeats) = closes {
            let times = repeats.saturating_add(1);
            xml.empty("repeat", &[("direction", &"backward"), ("times", &times)]);
        }
        xml.close();
    }

    /// The signs that hold for every track: section, tempo, feel, jumps.
    fn song_signs(&mut self, bar: MeasureIndex, time: TimeSignature) -> Vec<Sign> {
        let mut signs = Vec::new();
        if let Some(section) = self.song.section(bar) {
            let mut types = Xml::default();
            types.open("direction-type", &[]);
            types.leaf("rehearsal", section.title);
            signs.push(Sign::new(0, types));
        }
        let end = self.divisions.ticks(time.measure_length());
        signs.extend(
            self.song
                .directions(bar)
                .into_iter()
                .map(|jump| jump_sign(jump, end)),
        );
        self.tempos(&mut signs, bar, time);
        let free = self.song.free_time(bar).unwrap_or(false);
        if free && !self.free {
            signs.push(Sign::words(0, "Free time"));
        } else if self.free && !free {
            signs.push(Sign::words(0, "In time"));
        }
        self.free = free;
        let feel = self.song.feel(bar).unwrap_or(Feel::None);
        if feel != self.feel {
            let text = if feel == Feel::None {
                "Straight"
            } else {
                feel.label()
            };
            let mut sign = Sign::words(0, text);
            let kind = if feel.is_sixteenth() {
                "16th"
            } else {
                "eighth"
            };
            sign.swing = Some(match feel.first_share() {
                // The first note has `part` of `whole`.
                Some((part, whole)) => (part, whole.saturating_sub(part), kind),
                None => (1, 1, kind),
            });
            signs.push(sign);
            self.feel = feel;
        }
        signs
    }

    fn tempos(&mut self, signs: &mut Vec<Sign>, bar: MeasureIndex, time: TimeSignature) {
        let mut add =
            |place: u16, tempo: u32, mark: Option<TempoMark>, label: &str, hidden: bool| {
                let at = self.divisions.share(f64::from(place) / 1000.0, time);
                let mut types = Xml::default();
                if !hidden && !label.trim().is_empty() {
                    types.open("direction-type", &[]);
                    types.leaf("words", label.trim());
                    types.close();
                }
                if !hidden {
                    types.open("direction-type", &[]);
                    metronome(&mut types, tempo, mark);
                }
                signs.push(Sign::new(at, types).sounding("tempo", tempo));
            };
        let changes = self.song.tempo_changes();
        let mut own: Vec<_> = changes
            .iter()
            .filter(|change| change.measure == bar)
            .collect();
        // The last of those at one place counts.
        own.reverse();
        own.dedup_by_key(|change| change.place);
        own.reverse();
        if bar.get() == 0 {
            let start = self.song.tempo();
            self.tempo = start;
            let hidden = self.song.tempo_is_hidden(bar);
            add(
                0,
                start,
                self.song.tempo_mark(bar),
                self.song.tempo_label(),
                hidden,
            );
            own.retain(|change| change.place != 0 || change.tempo != start);
        }
        for change in own {
            if change.tempo != self.tempo || !change.label.trim().is_empty() {
                add(
                    change.place,
                    change.tempo,
                    change.mark,
                    &change.label,
                    change.hidden,
                );
            }
            self.tempo = change.tempo;
        }
    }
}

fn metronome(xml: &mut Xml, tempo: u32, mark: Option<TempoMark>) {
    let (unit, dotted) = match mark.map(|mark| mark.unit) {
        Some(1) => ("eighth", false),
        Some(3) => ("quarter", true),
        Some(4) => ("half", false),
        Some(5) => ("half", true),
        _ => ("quarter", false),
    };
    xml.open("metronome", &[]);
    xml.leaf("beat-unit", unit);
    if dotted {
        xml.empty("beat-unit-dot", &[]);
    }
    xml.leaf(
        "per-minute",
        mark.map_or(tempo.to_string(), TempoMark::count),
    );
    xml.close();
}

/// A coda, a segno, or a jump; jumps are taken at the bar's `end`.
fn jump_sign(jump: Direction, end: u64) -> Sign {
    let sign = |name: &'static str| {
        let mut types = Xml::default();
        types.open("direction-type", &[]);
        types.empty(name, &[]);
        Sign::new(0, types)
    };
    let label = jump.label();
    match jump {
        Direction::Coda => sign("coda").sounding("coda", "coda"),
        Direction::DoubleCoda => sign("coda").sounding("coda", "coda2"),
        Direction::Segno => sign("segno").sounding("segno", "segno"),
        Direction::SegnoSegno => sign("segno").sounding("segno", "segno2"),
        Direction::Fine => Sign::words(end, label).sounding("fine", "yes"),
        Direction::DaCapo
        | Direction::DaCapoAlCoda
        | Direction::DaCapoAlDoubleCoda
        | Direction::DaCapoAlFine => Sign::words(end, label).sounding("dacapo", "yes"),
        Direction::DaSegno
        | Direction::DaSegnoAlCoda
        | Direction::DaSegnoAlDoubleCoda
        | Direction::DaSegnoAlFine => Sign::words(end, label).sounding("dalsegno", "segno"),
        Direction::DaSegnoSegno
        | Direction::DaSegnoSegnoAlCoda
        | Direction::DaSegnoSegnoAlDoubleCoda
        | Direction::DaSegnoSegnoAlFine => Sign::words(end, label).sounding("dalsegno", "segno2"),
        Direction::DaCoda => Sign::words(end, label).sounding("tocoda", "coda"),
        Direction::DaDoubleCoda => Sign::words(end, label).sounding("tocoda", "coda2"),
    }
}

/// The clef a staff is written in: the file's, or the one its instrument has.
fn clef(view: &TrackView<'_>, bar: MeasureIndex) -> Result<Clef, ModelError> {
    if let Some(clef) = view.measure(bar).and_then(|measure| measure.clef()) {
        return Ok(clef);
    }
    let strings = view.note_tuning()?.unwrap_or_default();
    let lowest = strings.iter().map(|string| string.pitch.get()).min();
    let lowest = lowest.and_then(|pitch| i8::try_from(pitch).ok());
    Ok(lowest.map_or(Clef::Treble, Clef::for_lowest_string))
}

/// How many letters apart two notes are that are `semitones` apart, as intervals are usually
/// written: two semitones a second, nine a sixth.
fn letters(semitones: i32) -> i32 {
    const LETTERS: [i32; 12] = [0, 1, 1, 2, 2, 3, 4, 4, 5, 5, 6, 6];
    let within = usize::try_from(semitones.saturating_abs() % 12).unwrap_or(0);
    let octaves = semitones.saturating_abs() / 12;
    let letters = LETTERS.get(within).copied().unwrap_or(0);
    letters
        .saturating_add(octaves.saturating_mul(7))
        .saturating_mul(semitones.signum())
}

fn write_clef(xml: &mut Xml, view: &TrackView<'_>, clef: Clef, number: usize) {
    xml.open("clef", &[("number", &number)]);
    if view.is_percussion() {
        xml.leaf("sign", "percussion");
    } else {
        let (sign, line) = match clef {
            Clef::Treble => ("G", 2),
            Clef::Bass => ("F", 4),
            Clef::Alto => ("C", 3),
            Clef::Tenor => ("C", 4),
        };
        xml.leaf("sign", sign);
        xml.leaf("line", line);
        if view.instrument_kind() == InstrumentKind::Strings {
            xml.leaf("clef-octave-change", -1);
        }
    }
    xml.close();
}

/// A tab staff's lines, tuning and capo; the lowest string is line 1.
fn strings(xml: &mut Xml, staff: &Staff<'_>, number: usize) -> Result<(), ModelError> {
    let Some(tuning) = &staff.tuning else {
        return Ok(());
    };
    xml.open("staff-details", &[("number", &number)]);
    xml.leaf("staff-lines", tuning.len());
    for (line, string) in tuning.iter().rev().enumerate() {
        let (step, alter, octave) = note::spelled(string.pitch.get(), None);
        xml.open("staff-tuning", &[("line", &line.saturating_add(1))]);
        xml.leaf("tuning-step", step);
        if alter != 0 {
            xml.leaf("tuning-alter", alter);
        }
        xml.leaf("tuning-octave", octave.clamp(0, 9));
        xml.close();
    }
    let capo = staff.view.capo()?;
    if capo > 0 {
        xml.leaf("capo", capo);
    }
    xml.close();
    Ok(())
}

/// One bar of one staff.
struct StaffBar<'a> {
    song: &'a Song,
    divisions: Divisions,
    part: usize,
    staff: &'a Staff<'a>,
    /// The staff's number in the part, from 1.
    number: usize,
    bar: MeasureIndex,
    time: TimeSignature,
    sharps: i8,
}

impl StaffBar<'_> {
    /// Writes its voices. `signs` are the bar's: the first voice written takes them.
    /// `written` is where in the bar the score is.
    fn write(
        &mut self,
        xml: &mut Xml,
        signs: &mut Vec<Sign>,
        mut dynamic: Option<&mut Dynamic>,
        written: &mut u64,
    ) -> Result<(), ModelError> {
        let view = self.staff.view;
        let source = view.measure(view.sounding_measure(self.bar));
        let mut any = false;
        for voice in source
            .iter()
            .flat_map(|measure| measure.voices())
            .take(VOICES)
        {
            let mut beats = voice.beats();
            if beats.all(|beat| beat.kind() == BeatKind::Empty) {
                continue;
            }
            any = true;
            back(xml, written);
            // The first voice says how loud it is.
            let dynamic = if voice.index().get() == 0 {
                dynamic.take()
            } else {
                None
            };
            self.voice(xml, &voice, signs, dynamic, written)?;
        }
        if !any {
            back(xml, written);
            let length = self.song.bar_length(self.bar);
            let length = length.unwrap_or(self.time.measure_length());
            let end = self.divisions.ticks(length);
            for sign in signs.drain(..) {
                sign.write(xml, 0, self.number);
            }
            xml.open("note", &[]);
            xml.empty("rest", &[("measure", &"yes")]);
            xml.leaf("duration", end);
            xml.leaf("voice", self.voice_number(0));
            xml.leaf("staff", self.number);
            xml.close();
            *written = end;
        }
        Ok(())
    }

    fn voice_number(&self, voice: usize) -> usize {
        let before = self.number.saturating_sub(1).saturating_mul(VOICES);
        before.saturating_add(voice).saturating_add(1)
    }

    fn voice(
        &self,
        xml: &mut Xml,
        voice: &gscore_model::VoiceView<'_>,
        signs: &mut Vec<Sign>,
        mut dynamic: Option<&mut Dynamic>,
        written: &mut u64,
    ) -> Result<(), ModelError> {
        let index = voice.index().get();
        let fermatas = if self.staff.first {
            self.song.fermatas(self.bar)
        } else {
            Vec::new()
        };
        let own = voice.beats().filter(|beat| beat.kind() != BeatKind::Empty);
        let count = own.filter(|beat| !beat.is_grace()).count();
        let mut onset = Duration::ZERO;
        for beat in voice.beats().filter(|beat| beat.kind() != BeatKind::Empty) {
            let key = (self.bar.get(), index, beat.index().get());
            let (value, duration) = (beat.note_value()?, beat.duration()?);
            let start = self.divisions.ticks(onset);
            let end = if beat.is_grace() {
                onset
            } else {
                onset.checked_add(duration)?
            };
            let ticks = self.divisions.ticks(end);
            // Signs up to the next beat are written here, with how much later they are.
            let due = signs.iter().take_while(|sign| sign.at < ticks).count();
            for sign in signs.drain(..due) {
                sign.write(xml, start, self.number);
            }
            if self.staff.first {
                let dynamic = dynamic.as_deref_mut();
                self.beat_signs(
                    xml,
                    &beat,
                    dynamic,
                    self.staff.links.before.get(&key),
                    start,
                );
            }
            let held = |(_, at): &(Fermata, Duration)| *at == onset && !beat.is_grace();
            let length = Length {
                ticks: ticks.saturating_sub(start),
                value,
                whole_bar: count == 1 && duration == self.time.measure_length(),
                fermata: fermatas.iter().any(held),
            };
            let place = Place {
                view: self.staff.view,
                links: self.staff.links,
                key,
                sharps: self.sharps,
                staff: self.number,
                voice: self.voice_number(index),
                again: !self.staff.first,
                strings: self.staff.strings,
                part: self.part,
            };
            note::beat(xml, &beat, length, place);
            if let Some(after) = self
                .staff
                .links
                .after
                .get(&key)
                .filter(|_| self.staff.first)
            {
                self.held_signs(xml, after, ticks);
            }
            onset = end;
            *written = ticks;
        }
        // At the bar's end, or in a bar with too few beats.
        for sign in signs.drain(..) {
            sign.write(xml, sign.at, self.number);
        }
        Ok(())
    }

    /// The signs of one beat: its chord, its text, its dynamic, and what starts there.
    fn beat_signs(
        &self,
        xml: &mut Xml,
        beat: &gscore_model::BeatView<'_>,
        dynamic: Option<&mut Dynamic>,
        starts: Option<&Vec<String>>,
        now: u64,
    ) {
        if let Some(chord) = beat.chord_diagram()
            && !harmony::write(xml, &chord, self.number)
            && !chord.name.trim().is_empty()
        {
            Sign::words(now, chord.name.trim()).write(xml, now, self.number);
        }
        if !beat.text().trim().is_empty() {
            Sign::words(now, beat.text().trim()).write(xml, now, self.number);
        }
        // It has no notes: a rest that says so.
        if beat.is_dead_slapped() {
            Sign::words(now, "dead slap").write(xml, now, self.number);
        }
        if let (Some(before), Some(own)) = (dynamic, beat.dynamic())
            && *before != own
        {
            *before = own;
            let mut types = Xml::default();
            types.open("direction-type", &[]);
            types.open("dynamics", &[]);
            types.empty(own.id(), &[]);
            // A percentage of MIDI velocity 90.
            let loudness = (f64::from(own.velocity()) / 0.9).round();
            let mut sign = Sign::new(now, types).sounding("dynamics", loudness);
            sign.above = false;
            sign.write(xml, now, self.number);
        }
        if let Some(starts) = starts {
            self.held_signs(xml, starts, now);
        }
    }

    fn held_signs(&self, xml: &mut Xml, signs: &[String], now: u64) {
        for sign in signs {
            let mut types = Xml::default();
            types.raw(sign);
            Sign::new(now, types).write(xml, now, self.number);
        }
    }
}

/// Goes back to the bar's start.
fn back(xml: &mut Xml, written: &mut u64) {
    if *written > 0 {
        xml.open("backup", &[]);
        xml.leaf("duration", *written);
        xml.close();
    }
    *written = 0;
}
