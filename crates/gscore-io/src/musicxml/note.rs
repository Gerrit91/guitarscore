//! One beat of a voice: its notes, or its rest.

use std::fmt::Display;

use gscore_model::{
    AccentKind, Accidental, BeatView, BendPoint, DrumHead, Finger, Hand, HarmonicKind,
    InstrumentKind, NoteKind, NoteValue, NoteView, Ornament, Rasgueado, SlapKind, SlideKind,
    Spelling, StrokeDirection, TrackView, TremoloSpeed, Vibrato, Wah, drum_key, drum_note,
};

use super::links::{BeatKey, Links, StaffLinks};
use super::xml::Xml;

/// What a beat is written into.
#[derive(Clone, Copy)]
pub(super) struct Place<'a> {
    pub(super) view: &'a TrackView<'a>,
    pub(super) links: &'a StaffLinks,
    pub(super) key: BeatKey,
    /// The key signature's sharps (flats below 0).
    pub(super) sharps: i8,
    /// The part's staff and voice, both counted from 1.
    pub(super) staff: usize,
    pub(super) voice: usize,
    /// It is the tab below a notation staff: only what a tab shows is written again.
    pub(super) again: bool,
    /// Strings and frets are written: on the tab staff, or on the only staff.
    pub(super) strings: bool,
    /// Which part it is, from 1.
    pub(super) part: usize,
}

/// A beat's length: in divisions, and as it is written.
#[derive(Clone, Copy)]
pub(super) struct Length {
    pub(super) ticks: u64,
    pub(super) value: NoteValue,
    /// A rest that fills its bar.
    pub(super) whole_bar: bool,
    pub(super) fermata: bool,
}

/// Writes `beat`; one without notes is a rest.
pub(super) fn beat(xml: &mut Xml, beat: &BeatView<'_>, length: Length, place: Place<'_>) {
    let mut notes: Vec<Written<'_>> = beat
        .notes()
        .filter(|note| {
            matches!(
                note.kind(),
                NoteKind::Normal | NoteKind::Tie | NoteKind::Dead
            )
        })
        .filter_map(|note| Written::read(note, place))
        .collect();
    // From the lowest note up.
    notes.sort_by_key(|note| note.pitch);
    if notes.is_empty() {
        if !beat.is_grace() {
            rest(xml, length, place);
        }
        return;
    }
    let mut first = true;
    // A file can say it twice: as a grace beat, and on the grace beat's notes.
    for note in notes.iter().filter(|_| !beat.is_grace()) {
        first = !attached_grace(xml, note, first, place) && first;
    }
    for (index, note) in notes.iter().enumerate() {
        note.write(xml, beat, length, index == 0, place);
    }
}

fn rest(xml: &mut Xml, length: Length, place: Place<'_>) {
    xml.open("note", &[]);
    if length.whole_bar {
        xml.empty("rest", &[("measure", &"yes")]);
    } else {
        xml.empty("rest", &[]);
    }
    xml.leaf("duration", length.ticks);
    xml.leaf("voice", place.voice);
    if !length.whole_bar {
        written_length(xml, length.value);
    }
    xml.leaf("staff", place.staff);
    let mut notations = Xml::default();
    tuplet(&mut notations, place);
    if length.fermata {
        notations.empty("fermata", &[]);
    }
    enclosed(xml, "notations", notations);
    xml.close();
}

/// Puts `inner` into an element `name`, if there is anything.
fn enclosed(xml: &mut Xml, name: &'static str, inner: Xml) {
    if !inner.is_empty() {
        xml.open(name, &[]);
        xml.raw(&inner.finish());
        xml.close();
    }
}

/// The names of the note values: 1 a whole note, 4 a quarter.
fn type_name(value: u16) -> &'static str {
    match value {
        0 | 1 => "whole",
        2 => "half",
        4 => "quarter",
        8 => "eighth",
        16 => "16th",
        32 => "32nd",
        64 => "64th",
        128 => "128th",
        _ => "256th",
    }
}

fn written_length(xml: &mut Xml, value: NoteValue) {
    xml.leaf("type", type_name(value.value()));
    for _ in 0..value.dots() {
        xml.empty("dot", &[]);
    }
    time_modification(xml, value);
}

fn time_modification(xml: &mut Xml, value: NoteValue) {
    if let Some((actual, normal)) = value.tuplet() {
        xml.open("time-modification", &[]);
        xml.leaf("actual-notes", actual);
        xml.leaf("normal-notes", normal);
        xml.close();
    }
}

fn tuplet(xml: &mut Xml, place: Place<'_>) {
    let (starts, ends) = place
        .links
        .tuplets
        .get(&place.key)
        .copied()
        .unwrap_or_default();
    let both = [(starts, "start"), (ends, "stop")];
    for (_, kind) in both.iter().filter(|(on, _)| *on) {
        xml.empty("tuplet", &[("type", kind)]);
    }
}

/// The letter, alteration and octave of a MIDI note.
pub(super) fn spelled(pitch: u8, spelling: Option<Spelling>) -> (char, i32, i32) {
    const LETTERS: [(i32, char); 7] = [
        (0, 'C'),
        (2, 'D'),
        (4, 'E'),
        (5, 'F'),
        (7, 'G'),
        (9, 'A'),
        (11, 'B'),
    ];
    let pitch = i32::from(pitch);
    let with = |alter: i32| {
        let natural = pitch.saturating_sub(alter);
        let class = natural.rem_euclid(12);
        let letter = LETTERS.iter().find(|(own, _)| *own == class)?;
        Some((letter.1, alter, natural.div_euclid(12).saturating_sub(1)))
    };
    let wanted = spelling.and_then(|spelling| with(spelling.accidental.semitones()));
    wanted
        .or_else(|| with(0))
        .or_else(|| with(1))
        .unwrap_or(('C', 0, 4))
}

/// The note the file has for one that sounds at `midi`: what the instrument reads.
fn in_file(view: &TrackView<'_>, midi: u8) -> u8 {
    let (chromatic, octave) = super::transposition(view);
    let written = i32::from(midi)
        .saturating_sub(chromatic)
        .saturating_sub(octave.saturating_mul(12));
    u8::try_from(written.clamp(0, 127)).unwrap_or(midi)
}

fn pitch(xml: &mut Xml, midi: u8, spelling: Option<Spelling>) {
    let (step, alter, octave) = spelled(midi, spelling);
    xml.open("pitch", &[]);
    xml.leaf("step", step);
    if alter != 0 {
        xml.leaf("alter", alter);
    }
    // MusicXML has no octave below the one of MIDI note 12.
    xml.leaf("octave", octave.clamp(0, 9));
    xml.close();
}

/// The place of a drum sound on the staff, as MusicXML names it: a treble staff's note.
fn unpitched(xml: &mut Xml, key: u8) {
    const STEPS: [char; 7] = ['C', 'D', 'E', 'F', 'G', 'A', 'B'];
    // The bottom line is E4: the 30th letter from C0.
    let letter = drum_note(key).position.saturating_add(30);
    let step = usize::try_from(letter.rem_euclid(7)).unwrap_or(0);
    xml.open("unpitched", &[]);
    xml.leaf("display-step", STEPS.get(step).copied().unwrap_or('B'));
    xml.leaf("display-octave", letter.div_euclid(7));
    xml.close();
}

/// The id of a drum sound's instrument in part `part`.
pub(super) fn drum_id(part: usize, key: u8) -> String {
    format!("P{part}-D{key}")
}

/// The grace note a file attaches to `note`; true when it wrote one.
fn attached_grace(xml: &mut Xml, note: &Written<'_>, first: bool, place: Place<'_>) -> bool {
    let Some(grace) = note.view.grace() else {
        return false;
    };
    let Ok(string) = note.view.string() else {
        return false;
    };
    let Ok(sounding) = place.view.written_pitch_at(string, grace.fret) else {
        return false;
    };
    xml.open("note", &[]);
    let slash = if grace.on_beat { "no" } else { "yes" };
    xml.empty("grace", &[("slash", &slash)]);
    if !first {
        xml.empty("chord", &[]);
    }
    if place.view.is_percussion() {
        let key = drum_key(sounding.get());
        unpitched(xml, key);
        xml.empty("instrument", &[("id", &drum_id(place.part, key))]);
    } else {
        let spelling = Spelling {
            accidental: if place.view.shown_key(place.sharps) < 0 {
                Accidental::Flat
            } else {
                Accidental::Sharp
            },
            chosen: false,
        };
        // A white key needs no accidental.
        let written = in_file(place.view, sounding.get());
        let natural = spelled(written, None).1 == 0;
        pitch(xml, written, (!natural).then_some(spelling));
    }
    xml.leaf("voice", place.voice);
    xml.leaf("type", type_name(u16::from(grace.speed.value())));
    if grace.dead {
        xml.leaf("notehead", "x");
    }
    xml.leaf("staff", place.staff);
    let mut technical = Xml::default();
    if place.strings {
        technical.leaf("string", string.get());
        technical.leaf("fret", grace.fret.get());
    }
    let mut notations = Xml::default();
    if grace.hammer {
        // Numbers above the strings' own.
        notations.empty("slur", &[("type", &"start"), ("number", &GRACE_SLUR)]);
    }
    enclosed(&mut notations, "technical", technical);
    enclosed(xml, "notations", notations);
    xml.close();
    true
}

/// The numbers of slurs that are not a string's own.
const GRACE_SLUR: u8 = 15;
const LEGATO_SLUR: u8 = 16;

/// A note with what is written about it.
struct Written<'a> {
    view: NoteView<'a>,
    links: Links,
    pitch: u8,
    string: u8,
}

impl<'a> Written<'a> {
    fn read(view: NoteView<'a>, place: Place<'_>) -> Option<Self> {
        let string = view.string().map_or(1, |string| string.get());
        let links = place.links.note(place.key, string);
        let own = || {
            place
                .view
                .written_pitch(&view)
                .ok()
                .map(|pitch| pitch.get())
        };
        Some(Written {
            view,
            links,
            pitch: links.pitch.or_else(own)?,
            string,
        })
    }

    fn write(
        &self,
        xml: &mut Xml,
        beat: &BeatView<'_>,
        length: Length,
        first: bool,
        place: Place<'_>,
    ) {
        let drum = place.view.is_percussion().then(|| drum_key(self.pitch));
        let spelling = place.view.spelling(&self.view, place.sharps);
        xml.open("note", &[]);
        if beat.is_grace() {
            xml.empty("grace", &[("slash", &"yes")]);
        }
        if !first {
            xml.empty("chord", &[]);
        }
        match drum {
            Some(key) => unpitched(xml, key),
            None => pitch(xml, in_file(place.view, self.pitch), spelling),
        }
        if !beat.is_grace() {
            xml.leaf("duration", length.ticks);
        }
        let ties = [(self.links.tie_from, "stop"), (self.links.tie_to, "start")];
        for (_, kind) in ties.iter().filter(|(on, _)| *on) {
            xml.empty("tie", &[("type", kind)]);
        }
        if let Some(key) = drum {
            xml.empty("instrument", &[("id", &drum_id(place.part, key))]);
        }
        xml.leaf("voice", place.voice);
        xml.leaf("type", type_name(length.value.value()));
        for _ in 0..length.value.dots() {
            xml.empty("dot", &[]);
        }
        if let Some(spelling) = spelling.filter(|spelling| spelling.chosen && !place.again) {
            xml.leaf("accidental", accidental_name(spelling.accidental));
        }
        time_modification(xml, length.value);
        if let Some(up) = beat.user_stem_up() {
            xml.leaf("stem", if up { "up" } else { "down" });
        }
        self.notehead(xml, drum);
        xml.leaf("staff", place.staff);
        if first && !beat.is_grace() {
            let beams = place.links.beams.get(&place.key).into_iter().flatten();
            for (level, beam) in (1..=8_u8).zip(beams) {
                xml.leaf_with("beam", &[("number", &level)], beam);
            }
        }
        self.notations(xml, beat, length, first, place);
        if first && !place.again {
            lyrics(xml, beat);
        }
        if self.view.is_palm_muted() {
            xml.open("play", &[]);
            xml.leaf("mute", "palm");
            xml.close();
        }
        xml.close();
    }

    fn notehead(&self, xml: &mut Xml, drum: Option<u8>) {
        let head = match drum.map(|key| drum_note(key).head) {
            _ if self.view.kind() == NoteKind::Dead => "x",
            Some(DrumHead::Cross) => "x",
            Some(DrumHead::CircleCross) => "circle-x",
            Some(DrumHead::Diamond) => "diamond",
            Some(DrumHead::Triangle) => "triangle",
            Some(DrumHead::Normal) | None => "normal",
        };
        if self.view.is_ghost() {
            xml.leaf_with("notehead", &[("parentheses", &"yes")], head);
        } else if head != "normal" {
            xml.leaf("notehead", head);
        }
    }

    fn notations(
        &self,
        xml: &mut Xml,
        beat: &BeatView<'_>,
        length: Length,
        first: bool,
        place: Place<'_>,
    ) {
        let mut all = Xml::default();
        let ties = [(self.links.tie_from, "stop"), (self.links.tie_to, "start")];
        for (_, kind) in ties.iter().filter(|(on, _)| *on) {
            all.empty("tied", &[("type", kind)]);
        }
        self.joins(&mut all, beat, first);
        if first {
            tuplet(&mut all, place);
            if length.fermata {
                all.empty("fermata", &[]);
            }
        }
        if !place.again {
            let mut ornaments = Xml::default();
            self.ornaments(&mut ornaments, beat);
            enclosed(&mut all, "ornaments", ornaments);
        }
        let mut technical = Xml::default();
        self.technical(&mut technical, beat, first, place);
        enclosed(&mut all, "technical", technical);
        if place.again {
            enclosed(xml, "notations", all);
            return;
        }
        let mut articulations = Xml::default();
        self.articulations(&mut articulations);
        enclosed(&mut all, "articulations", articulations);
        let stroke = beat.arpeggio().or_else(|| beat.brush_stroke());
        if let Some(stroke) = stroke {
            // A downstroke starts at the lowest string: the roll goes up.
            let direction = match stroke {
                StrokeDirection::Down => "up",
                StrokeDirection::Up => "down",
            };
            all.empty("arpeggiate", &[("direction", &direction)]);
        }
        enclosed(xml, "notations", all);
    }

    /// Slurs and slides from and to the notes beside it.
    fn joins(&self, xml: &mut Xml, beat: &BeatView<'_>, first: bool) {
        let number: &dyn Display = &self.string;
        let slurred =
            |hammer: Option<bool>, slide: Option<bool>| hammer.is_some() || slide == Some(true);
        let links = &self.links;
        if slurred(links.hammer_from, links.slide_from) {
            xml.empty("slur", &[("type", &"stop"), ("number", number)]);
        }
        if slurred(links.hammer_to, links.slide_to) {
            xml.empty("slur", &[("type", &"start"), ("number", number)]);
        }
        let grace = self.view.grace().filter(|_| !beat.is_grace());
        if grace.is_some_and(|grace| grace.hammer) {
            xml.empty("slur", &[("type", &"stop"), ("number", &GRACE_SLUR)]);
        }
        if let Some(legato) = beat.legato().filter(|_| first) {
            if legato.destination {
                xml.empty("slur", &[("type", &"stop"), ("number", &LEGATO_SLUR)]);
            }
            if legato.origin {
                xml.empty("slur", &[("type", &"start"), ("number", &LEGATO_SLUR)]);
            }
        }
        for (slide, kind) in [(links.slide_from, "stop"), (links.slide_to, "start")] {
            if slide.is_some() {
                let attributes: [(&str, &dyn Display); 3] =
                    [("type", &kind), ("number", number), ("line-type", &"solid")];
                xml.empty("slide", &attributes);
            }
        }
    }

    fn ornaments(&self, xml: &mut Xml, beat: &BeatView<'_>) {
        if self.view.has_trill() {
            xml.empty("trill-mark", &[]);
        }
        match self.view.ornament() {
            // MusicXML's mordent has the stroke of the lower one.
            Some(Ornament::UpperMordent) => xml.empty("inverted-mordent", &[]),
            Some(Ornament::LowerMordent) => xml.empty("mordent", &[]),
            Some(Ornament::Turn) => xml.empty("turn", &[]),
            Some(Ornament::InvertedTurn) => xml.empty("inverted-turn", &[]),
            None => {}
        }
        if let Some(vibrato) = self.view.vibrato().or_else(|| beat.vibrato()) {
            let speed = match vibrato {
                Vibrato::Slight => 1,
                Vibrato::Wide => 2,
            };
            for kind in ["start", "stop"] {
                let attributes: [(&str, &dyn Display); 2] = [("type", &kind), ("number", &speed)];
                xml.empty("wavy-line", &attributes);
            }
        }
        if let Some(speed) = self.view.tremolo_speed() {
            xml.leaf_with(
                "tremolo",
                &[("type", &"single")],
                TremoloSpeed::strokes(speed),
            );
        }
    }

    fn technical(&self, xml: &mut Xml, beat: &BeatView<'_>, first: bool, place: Place<'_>) {
        let first = first && !place.again;
        if first {
            match beat.pick_stroke() {
                Some(StrokeDirection::Down) => xml.empty("down-bow", &[]),
                Some(StrokeDirection::Up) => xml.empty("up-bow", &[]),
                None => {}
            }
            match beat.wah() {
                Some(Wah::Open) => xml.empty("open", &[]),
                Some(Wah::Closed) => xml.empty("stopped", &[]),
                None => {}
            }
            if beat.golpe().is_some() {
                xml.empty("golpe", &[]);
            }
        }
        if let Some(harmonic) = self.view.harmonic() {
            xml.open("harmonic", &[]);
            if harmonic.kind == HarmonicKind::Natural {
                xml.empty("natural", &[]);
            } else {
                xml.empty("artificial", &[]);
            }
            xml.close();
            let sign = match harmonic.kind {
                HarmonicKind::Tapped => Some("T.H."),
                HarmonicKind::Pinch => Some("P.H."),
                HarmonicKind::Semi => Some("S.H."),
                HarmonicKind::Natural | HarmonicKind::Artificial => None,
            };
            if let Some(sign) = sign {
                xml.leaf("other-technical", sign);
            }
        }
        let kind = place.view.instrument_kind();
        for (hand, name) in [(Hand::Left, "fingering"), (Hand::Right, "pluck")] {
            // Only a guitar's strings are plucked: a piano's fingers are its fingering.
            let name = if kind == InstrumentKind::Other {
                "fingering"
            } else {
                name
            };
            if let Some(finger) = self.view.finger(hand).filter(|_| !place.again) {
                xml.leaf(name, Finger::sign_on(finger, kind, hand));
            }
        }
        if place.strings && !place.view.is_percussion() {
            xml.leaf("string", self.string);
            if let Ok(fret) = self.view.fret() {
                xml.leaf("fret", fret.get());
            }
        }
        for (hammer, kind, sign) in [
            (self.links.hammer_from, "stop", false),
            (self.links.hammer_to, "start", true),
        ] {
            let Some(pull) = hammer else {
                continue;
            };
            let (name, letter) = if pull {
                ("pull-off", "P")
            } else {
                ("hammer-on", "H")
            };
            let attributes: [(&str, &dyn Display); 2] = [("type", &kind), ("number", &self.string)];
            xml.leaf_with(name, &attributes, if sign { letter } else { "" });
        }
        if let Some(shape) = self.view.bend_shape() {
            let held = self.view.kind() == NoteKind::Tie;
            bends(xml, &shape.points, held, false);
        }
        if let Some(shape) = beat.whammy_shape().filter(|_| first) {
            bends(xml, &shape.points, false, true);
        }
        if self.view.is_left_hand_tapped() {
            xml.empty("tap", &[("hand", &"left")]);
        }
        if first {
            match beat.slap() {
                Some(SlapKind::Tapping) => xml.empty("tap", &[("hand", &"right")]),
                Some(SlapKind::Slapping) => xml.leaf("other-technical", "S"),
                Some(SlapKind::Popping) => xml.leaf("other-technical", "P"),
                None => {}
            }
            // The roll is written with the notations, and MusicXML has no sign of its own for
            // a brush stroke. (Not `other-notation`: MuseScore 4 hangs on that element.)
            if !place.again && beat.arpeggio().is_none() && beat.brush_stroke().is_some() {
                xml.leaf("other-technical", "brush");
            }
            if let Some(rasgueado) = beat.rasgueado() {
                let text = match rasgueado {
                    Rasgueado::Plain => "rasg.".to_owned(),
                    pattern => format!("rasg. {}", pattern.stored().unwrap_or_default()),
                };
                xml.leaf("other-technical", text);
            }
        }
    }

    fn articulations(&self, xml: &mut Xml) {
        match self.view.accent() {
            Some(AccentKind::Normal) => xml.empty("accent", &[]),
            Some(AccentKind::Heavy) => xml.empty("strong-accent", &[]),
            None => {}
        }
        if self.view.is_staccato() {
            xml.empty("staccato", &[]);
        }
        for slide in self.view.slides() {
            match slide {
                SlideKind::IntoFromBelow => xml.empty("scoop", &[]),
                SlideKind::IntoFromAbove => xml.empty("plop", &[]),
                SlideKind::OutUpwards => xml.empty("doit", &[]),
                SlideKind::OutDownwards => xml.empty("falloff", &[]),
                SlideKind::PickSlideDown => xml.leaf("other-articulation", "pick slide down"),
                SlideKind::PickSlideUp => xml.leaf("other-articulation", "pick slide up"),
                SlideKind::ShiftSlideTo | SlideKind::LegatoSlideTo => {}
            }
        }
    }
}

fn accidental_name(accidental: Accidental) -> &'static str {
    match accidental {
        Accidental::Natural => "natural",
        Accidental::Sharp => "sharp",
        Accidental::Flat => "flat",
        Accidental::DoubleSharp => "double-sharp",
        Accidental::DoubleFlat => "flat-flat",
    }
}

/// Writes a bend, or a move of the whammy bar, step by step: MusicXML says how far each goes,
/// a release below 0. A tied note that starts bent (`held`) was bent before.
fn bends(xml: &mut Xml, points: &[BendPoint], held: bool, bar: bool) {
    let mut levels: Vec<i32> = Vec::new();
    for value in points.iter().map(|point| i32::from(point.value)) {
        // Points on the way in one direction are one step.
        if let [.., before, last] = levels.as_mut_slice()
            && (*before < *last) == (*last < value)
            && *last != value
            && before != last
        {
            *last = value;
        } else if levels.last() != Some(&value) {
            levels.push(value);
        }
    }
    let mut write = |quarter_tones: i32, sign: &'static str| {
        xml.open("bend", &[]);
        xml.leaf("bend-alter", f64::from(quarter_tones) / 2.0);
        if !sign.is_empty() {
            xml.empty(sign, &[]);
        }
        if bar {
            let text = if quarter_tones < 0 { "dip" } else { "" };
            xml.leaf("with-bar", text);
        }
        xml.close();
    };
    if let Some(first) = levels.first().filter(|first| **first != 0 && !held) {
        write(*first, "pre-bend");
    }
    for pair in levels.windows(2) {
        if let [from, to] = pair {
            let step = to.saturating_sub(*from);
            let release = step < 0 && !bar;
            write(step, if release { "release" } else { "" });
        }
    }
}

fn lyrics(xml: &mut Xml, beat: &BeatView<'_>) {
    for (line, text) in beat.lyrics().iter().enumerate() {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let word = text.strip_suffix('-').filter(|word| !word.is_empty());
        let line = line.saturating_add(1);
        xml.open("lyric", &[("number", &line)]);
        xml.leaf("syllabic", if word.is_some() { "begin" } else { "single" });
        xml.leaf("text", word.unwrap_or(text));
        xml.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bent(values: &[i8], held: bool, bar: bool) -> String {
        let points = (0_u8..).zip(values);
        let points: Vec<BendPoint> = points
            .map(|(position, value)| BendPoint {
                position,
                value: *value,
            })
            .collect();
        let mut xml = Xml::default();
        bends(&mut xml, &points, held, bar);
        xml.finish().replace('\n', "")
    }

    #[test]
    fn a_bend_is_written_step_by_step() {
        let step = |alter: &str, sign: &str| {
            format!("<bend><bend-alter>{alter}</bend-alter>{sign}</bend>")
        };
        assert_eq!(bent(&[0, 2, 4, 4], false, false), step("2", ""));
        let released = step("2", "") + &step("-2", "<release/>");
        assert_eq!(bent(&[0, 4, 4, 0], false, false), released);
        let before = step("1.5", "<pre-bend/>") + &step("-1.5", "<release/>");
        assert_eq!(bent(&[3, 3, 0], false, false), before);
        // A tied note goes on from where the bend was.
        assert_eq!(bent(&[4, 4, 0], true, false), step("-2", "<release/>"));
        assert_eq!(bent(&[4, 4], true, false), "");
        let dive = step("-2", "<with-bar>dip</with-bar>") + &step("2", "<with-bar></with-bar>");
        assert_eq!(bent(&[0, -4, 0], false, true), dive);
    }

    #[test]
    fn a_note_is_spelled_as_it_is_written() {
        let as_written = |accidental| {
            Some(Spelling {
                accidental,
                chosen: true,
            })
        };
        assert_eq!(spelled(40, None), ('E', 0, 2));
        assert_eq!(spelled(61, None), ('C', 1, 4));
        assert_eq!(spelled(61, as_written(Accidental::Flat)), ('D', -1, 4));
        // A B sharp is in the octave below the C it sounds as.
        assert_eq!(spelled(60, as_written(Accidental::Sharp)), ('B', 1, 3));
        // No letter gives this: written with a sharp.
        assert_eq!(spelled(61, as_written(Accidental::Natural)), ('C', 1, 4));
    }
}
