//! What is written above and below the staves: directions, and the signs that hold over
//! several beats.

use super::harmony;
use super::score::{At, Event, Part, Score, Tempo, line};
use super::time::{SLACK, near};
use super::tree::Element;
use crate::model::*;

/// A sign that holds from one place to another.
#[derive(Debug, Clone, PartialEq)]
enum Hold {
    PalmMute,
    LetRing,
    Barre(i32, bool),
    Hairpin(&'static str),
    Octave(Octave),
}

#[derive(Debug)]
struct Held {
    hold: Hold,
    staff: usize,
    /// The voice it is for; all of the staff's without one.
    voice: String,
    from: At,
    to: At,
}

/// A sign that has not ended yet.
#[derive(Debug)]
struct Open {
    /// The element and number that will end it.
    sign: &'static str,
    number: String,
    held: Held,
}

/// The marks of a part, by staff, counted from 1.
#[derive(Debug, Default)]
pub(super) struct Marks {
    open: Vec<Open>,
    held: Vec<Held>,
    texts: Vec<(usize, At, String)>,
    chords: Vec<(usize, At, ChordDiagram)>,
    dynamics: Vec<(usize, At, i16)>,
    pub(super) pedals: Vec<(At, bool)>,
}

/// How hard notes are struck before the first dynamic: as in a new song, mf.
const START: i16 = MIN_VELOCITY + VELOCITY_INCREMENT * 4;
/// The end of the song, for a sign that never ends.
const NEVER: At = (usize::MAX, 0);

impl Marks {
    /// Reads a `<direction>`.
    pub(super) fn direction(&mut self, score: &mut Score, at: At, staff: usize, element: &Element) {
        let types = element
            .all("direction-type")
            .flat_map(|kind| &kind.children);
        let types: Vec<&Element> = types.collect();
        let named = |name: &'static str| types.iter().filter(move |kind| kind.name == name);
        let words = named("words").map(|words| line(words.own_text()));
        let mut words = words
            .filter(|words| !words.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        let voice = element.text("voice");
        for kind in &types {
            let number = kind.attribute("number").to_owned();
            let state = kind.attribute("type");
            let hold = match (kind.name.as_str(), state) {
                ("rehearsal", _) => {
                    section(score, at.0, line(kind.own_text()));
                    continue;
                }
                ("dynamics", _) => {
                    let loud = kind.children.iter().find_map(|own| velocity(&own.name));
                    self.dynamics.extend(loud.map(|loud| (staff, at, loud)));
                    continue;
                }
                ("pedal", "start" | "resume") => {
                    self.pedals.push((at, true));
                    continue;
                }
                ("pedal", "stop" | "discontinue") => {
                    self.pedals.push((at, false));
                    continue;
                }
                ("pedal", "change") => {
                    self.pedals.extend([(at, false), (at, true)]);
                    continue;
                }
                ("dashes", "stop") => {
                    self.end("dashes", &number, at);
                    continue;
                }
                ("wedge", "stop") => {
                    self.end("wedge", &number, at);
                    continue;
                }
                ("octave-shift", "stop") => {
                    self.end("octave-shift", &number, at);
                    continue;
                }
                ("dashes", "start") => match held_words(&words) {
                    Some(hold) => {
                        words.clear();
                        Some(("dashes", hold))
                    }
                    None => None,
                },
                ("wedge", "crescendo") => Some(("wedge", Hold::Hairpin("Crescendo"))),
                ("wedge", "diminuendo") => Some(("wedge", Hold::Hairpin("Decrescendo"))),
                ("octave-shift", "up" | "down") => {
                    let two = kind.attribute("size") == "15";
                    // The notes are written the other way than they sound.
                    let octave = match (state, two) {
                        ("down", false) => Octave::Ottava,
                        ("down", true) => Octave::Quindicesima,
                        (_, false) => Octave::OttavaBassa,
                        (_, true) => Octave::QuindicesimaBassa,
                    };
                    Some(("octave-shift", Hold::Octave(octave)))
                }
                _ => None,
            };
            if let Some((sign, hold)) = hold {
                self.end(sign, &number, at);
                self.open.push(Open {
                    sign,
                    number,
                    held: Held {
                        hold,
                        staff,
                        voice: voice.to_owned(),
                        from: at,
                        to: NEVER,
                    },
                });
            }
        }
        // Without dashes such words are for one beat.
        if let Some(hold) = held_words(&words).filter(|hold| !matches!(hold, Hold::Hairpin(_))) {
            words.clear();
            self.held.push(Held {
                hold,
                staff,
                voice: voice.to_owned(),
                from: at,
                to: (at.0, at.1.saturating_add(SLACK.saturating_mul(2))),
            });
        }
        let empty = Element::default();
        let sound = element.child("sound").unwrap_or(&empty);
        let count = named("metronome").next().and_then(|sign| metronome(sign));
        if let Some((bpm, mark)) = count {
            let bpm = sound.attribute("tempo").parse().unwrap_or(bpm);
            tempo(score, at, bpm, mark, false, std::mem::take(&mut words));
        }
        let seen = count.is_none() && !words.is_empty();
        let sign = ["segno", "coda"]
            .into_iter()
            .find(|name| named(name).count() > 0);
        if self.sound(score, at, &words, seen, sound) {
            words.clear();
        }
        if let Some(sign) = sign.filter(|sign| sound.attribute(sign).is_empty()) {
            jump(score, at.0, target(sign, ""));
        }
        let free = match words.to_lowercase().as_str() {
            "free time" => Some(true),
            "in time" | "a tempo" | "tempo i" => Some(false),
            _ => None,
        };
        if let (Some(free), Some(bar)) = (free, score.bars.get_mut(at.0)) {
            bar.set_free(free);
            if words.eq_ignore_ascii_case("free time") || words.eq_ignore_ascii_case("in time") {
                words.clear();
            }
        }
        if !words.is_empty() {
            self.texts.push((staff, at, words));
        }
    }

    /// Reads a `<sound>`: what `words` do to the playback, if there are any. True when they
    /// are used up; `seen` words with a tempo are its label.
    pub(super) fn sound(
        &mut self,
        score: &mut Score,
        at: At,
        words: &str,
        seen: bool,
        sound: &Element,
    ) -> bool {
        let mut used = false;
        if let Ok(bpm) = sound.attribute("tempo").parse::<f64>() {
            // A metronome's own was added before: the first at a place counts.
            tempo(
                score,
                at,
                bpm,
                TempoMark::default(),
                !seen,
                words.to_owned(),
            );
            used = true;
        }
        if let Some(feel) = sound.child("swing").map(feel) {
            if let Some(bar) = score.bars.get_mut(at.0) {
                bar.set_feel(feel);
            }
            used = true;
        }
        let mut found = Vec::new();
        for name in ["segno", "coda"] {
            let own = sound.attribute(name);
            if !own.is_empty() {
                found.push(target(name, own));
            }
        }
        found.extend(jump_of(words, sound));
        for sign in found {
            jump(score, at.0, sign);
            used = true;
        }
        used
    }

    pub(super) fn harmony(&mut self, at: At, staff: usize, element: &Element) {
        self.chords
            .extend(harmony::chord(element).map(|chord| (staff, at, chord)));
    }

    fn end(&mut self, sign: &str, number: &str, at: At) {
        let place = self
            .open
            .iter()
            .rposition(|open| open.sign == sign && open.number == number);
        if let Some(place) = place {
            let mut held = self.open.remove(place).held;
            held.to = at;
            self.held.push(held);
        }
    }

    /// Writes the marks on the beats of `part`, whose staves are now at `places`.
    pub(super) fn apply(&mut self, part: &mut Part, places: &[usize]) {
        self.held.extend(self.open.drain(..).map(|open| open.held));
        let place = |staff: usize| {
            let own = places.get(staff.saturating_sub(1));
            own.or(places.last()).copied().unwrap_or(0)
        };
        for (staff, at, text) in std::mem::take(&mut self.texts) {
            let Some(event) = event_at(part, place(staff), at) else {
                continue;
            };
            let beat = &mut event.read.beat;
            if text == "dead slap" && event.notes.is_empty() {
                beat.effect.dead_slapped = true;
            } else if beat.text.is_empty() {
                beat.text = text;
            } else if !beat.text.contains(&text) {
                beat.text.push(' ');
                beat.text.push_str(&text);
            }
        }
        for (staff, at, chord) in std::mem::take(&mut self.chords) {
            if let Some(event) = event_at(part, place(staff), at) {
                event.read.beat.chord_diagram.get_or_insert(chord);
            }
        }
        for held in &self.held {
            hold(part, place(held.staff), held);
        }
        self.loudness(part, place);
    }

    /// Gives every note the dynamic that holds where it is: its staff's, or the part's where
    /// the staff has none of its own.
    fn loudness(&mut self, part: &mut Part, place: impl Fn(usize) -> usize) {
        self.dynamics.sort_by_key(|(_, at, _)| *at);
        let all: Vec<(usize, At, i16)> = self
            .dynamics
            .iter()
            .map(|(staff, at, loud)| (place(*staff), *at, *loud))
            .collect();
        for (index, staff) in part.staves.iter_mut().enumerate() {
            let has_own = all.iter().any(|(own, ..)| *own == index);
            let own = all.iter().filter(|(own, ..)| *own == index || !has_own);
            let own: Vec<(At, i16)> = own.map(|(_, at, loud)| (*at, *loud)).collect();
            for (bar, events) in staff.bars.iter_mut().enumerate() {
                for event in events.events_mut() {
                    let at = (bar, event.at.saturating_add(SLACK));
                    let before = own.partition_point(|(from, _)| *from <= at);
                    let loud = before.checked_sub(1).and_then(|last| own.get(last));
                    let loud = loud.map_or(START, |(_, loud)| *loud);
                    for note in &mut event.notes {
                        note.note.velocity = loud;
                    }
                }
            }
        }
    }
}

/// The beat of staff `staff` that starts at `at`, or the next one, or the bar's last.
fn event_at(part: &mut Part, staff: usize, (bar, at): At) -> Option<&mut Event> {
    let bar = part.staves.get_mut(staff)?.bars.get_mut(bar)?;
    // A sign in the middle of the first voice's beat may be another voice's.
    let starts = |voice: &Vec<Event>| voice.iter().any(|e| !e.grace && near(e.at, at));
    let place = bar.voices.values().position(starts).unwrap_or(0);
    let voice = bar.voices.values_mut().nth(place)?;
    let after = |event: &Event| !event.grace && event.at.saturating_add(SLACK) >= at;
    let place = voice.iter().position(after);
    let place = place.or_else(|| voice.iter().rposition(|event| !event.grace))?;
    voice.get_mut(place)
}

fn hold(part: &mut Part, staff: usize, held: &Held) {
    let Some(staff) = part.staves.get_mut(staff) else {
        return;
    };
    let bars = staff.bars.iter_mut().enumerate();
    let last = held.to.0;
    for (index, bar) in bars
        .skip(held.from.0)
        .take_while(|(index, _)| *index <= last)
    {
        let voices = bar.voices.iter_mut();
        let voices = voices.filter(|((_, name), _)| held.voice.is_empty() || *name == held.voice);
        for event in voices.flat_map(|(_, events)| events) {
            let at = (index, event.at.saturating_add(SLACK));
            if at < held.from || at >= held.to {
                continue;
            }
            let beat = &mut event.read.beat;
            match &held.hold {
                // The notes say themselves which of them are muted.
                Hold::PalmMute if event.notes.iter().any(|note| note.note.effect.palm_mute) => {}
                Hold::PalmMute | Hold::LetRing => {
                    for note in &mut event.notes {
                        let effect = &mut note.note.effect;
                        effect.palm_mute |= held.hold == Hold::PalmMute;
                        effect.let_ring |= held.hold == Hold::LetRing;
                    }
                }
                // Grace beats are part of the beat after them.
                _ if event.grace => {}
                Hold::Barre(fret, half) => {
                    beat.kept.barre_fret = Some(*fret);
                    beat.kept.barre_string = Some(i32::from(*half));
                }
                Hold::Hairpin(kind) => beat.kept.hairpin = Some((*kind).to_owned()),
                Hold::Octave(octave) => beat.octave = octave.clone(),
            }
        }
    }
}

/// The sign that `words` stand for, if they are one.
fn held_words(words: &str) -> Option<Hold> {
    let small = words.to_lowercase();
    let plain: String = small.chars().filter(|sign| !". ".contains(*sign)).collect();
    match plain.as_str() {
        "pm" | "palmmute" => return Some(Hold::PalmMute),
        "letring" | "lv" => return Some(Hold::LetRing),
        _ if plain.starts_with("cresc") => return Some(Hold::Hairpin("Crescendo")),
        _ if plain.starts_with("decresc") || plain == "dim" || plain.starts_with("diminuendo") => {
            return Some(Hold::Hairpin("Decrescendo"));
        }
        _ => {}
    }
    let rest = words.trim();
    let (half, rest) = match rest.strip_prefix("1/2").or(rest.strip_prefix('\u{bd}')) {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let number = rest.trim().strip_prefix(['B', 'C'])?.trim();
    Some(Hold::Barre(roman(number)?, half))
}

/// The Roman number `text`.
fn roman(text: &str) -> Option<i32> {
    let mut rest = text;
    let mut number = 0_i32;
    for (value, sign) in [(10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I")] {
        while let Some(after) = rest.strip_prefix(sign) {
            number = number.saturating_add(value);
            rest = after;
        }
    }
    (rest.is_empty() && (1..=36).contains(&number)).then_some(number)
}

/// How hard a note is struck at the dynamic `name`.
fn velocity(name: &str) -> Option<i16> {
    let step = match name {
        "ppp" | "pppp" | "ppppp" | "pppppp" | "n" => 0,
        "pp" => 1,
        "p" => 2,
        "mp" => 3,
        "mf" => 4,
        "f" => 5,
        "ff" => 6,
        "fff" | "ffff" | "fffff" | "ffffff" => 7,
        _ => return None,
    };
    Some(MIN_VELOCITY.saturating_add(VELOCITY_INCREMENT.saturating_mul(step)))
}

fn section(score: &mut Score, bar: usize, title: String) {
    if let Some(bar) = score.bars.get_mut(bar)
        && !title.is_empty()
    {
        bar.header.marker.get_or_insert(Marker {
            title,
            ..Marker::default()
        });
    }
}

fn jump(score: &mut Score, bar: usize, sign: DirectionSign) {
    if let Some(bar) = score.bars.get_mut(bar)
        && !bar.header.directions.contains(&sign)
    {
        bar.header.directions.push(sign);
    }
}

/// The segno or coda whose name in the file is `id`: a second one has a 2 in it.
fn target(name: &str, id: &str) -> DirectionSign {
    match (name, id.contains('2')) {
        ("segno", false) => DirectionSign::Segno,
        ("segno", true) => DirectionSign::SegnoSegno,
        (_, false) => DirectionSign::Coda,
        (_, true) => DirectionSign::DoubleCoda,
    }
}

/// The jump `words` or their `sound` stand for.
fn jump_of(words: &str, sound: &Element) -> Option<DirectionSign> {
    use DirectionSign::*;
    let words = words.to_lowercase();
    let has = |sign: &str| words.contains(sign);
    let sounds = |name: &str| !sound.attribute(name).is_empty();
    let begins = |signs: &[&str]| signs.iter().any(|sign| words.starts_with(sign));
    let second = has("double coda") || has("coda 2");
    let start = sounds("dacapo") || begins(&["d.c.", "da capo", "d. c."]);
    let segno = sounds("dalsegno") || begins(&["d.s.", "dal segno", "del segno", "d. s."]);
    let two = sound.attribute("dalsegno").contains('2') || has("segno segno") || has("d.s.s.");
    let to_coda = sounds("tocoda") || begins(&["to coda", "da coda", "al coda"]);
    // 0: to the end, 1: to the coda, 2: to the double coda, 3: to the "fine".
    let until = if has("fine") {
        3
    } else if second {
        2
    } else {
        usize::from(has("coda"))
    };
    let choose = |signs: [DirectionSign; 4]| signs.into_iter().nth(until);
    if start {
        choose([DaCapo, DaCapoAlCoda, DaCapoAlDoubleCoda, DaCapoAlFine])
    } else if segno && two {
        choose([
            DaSegnoSegno,
            DaSegnoSegnoAlCoda,
            DaSegnoSegnoAlDoubleCoda,
            DaSegnoSegnoAlFine,
        ])
    } else if segno {
        choose([DaSegno, DaSegnoAlCoda, DaSegnoAlDoubleCoda, DaSegnoAlFine])
    } else if to_coda {
        let two = second || sound.attribute("tocoda").contains('2');
        Some(if two { DaDoubleCoda } else { DaCoda })
    } else if sounds("fine") || words == "fine" {
        Some(Fine)
    } else {
        None
    }
}

fn feel(swing: &Element) -> TripletFeel {
    let first = swing.number::<u8>("first");
    let second = swing.number::<u8>("second");
    let sixteenths = swing.text("swing-type") == "16th";
    match (first.zip(second), sixteenths) {
        (Some((2, 1)), false) => TripletFeel::Eighth,
        (Some((2, 1)), true) => TripletFeel::Sixteenth,
        (Some((3, 1)), false) => TripletFeel::DottedEighth,
        (Some((3, 1)), true) => TripletFeel::DottedSixteenth,
        (Some((1, 3)), false) => TripletFeel::ScottishEighth,
        (Some((1, 3)), true) => TripletFeel::ScottishSixteenth,
        // Other shares are nearest to a triplet.
        (Some((first, second)), false) if first > second => TripletFeel::Eighth,
        (Some((first, second)), true) if first > second => TripletFeel::Sixteenth,
        _ => TripletFeel::None,
    }
}

/// The quarter notes a minute a metronome mark says, and how it is written.
fn metronome(sign: &Element) -> Option<(f64, TempoMark)> {
    let digits = |sign: char| sign.is_ascii_digit() || sign == '.';
    let count = sign.text("per-minute");
    let count = count
        .split(|sign| !digits(sign))
        .find(|part| !part.is_empty())?;
    let count = count.parse::<f64>().ok()?;
    let dotted = sign.has("beat-unit-dot");
    let (unit, quarters) = match (sign.text("beat-unit"), dotted) {
        ("eighth", false) => (1, 0.5),
        ("eighth", true) => (0, 0.75),
        ("quarter", false) => (2, 1.0),
        ("quarter", true) => (3, 1.5),
        ("half", false) => (4, 2.0),
        ("half", true) => (5, 3.0),
        ("whole", _) => (0, 4.0),
        ("16th", _) => (0, 0.25),
        _ => return None,
    };
    let mark = if unit == 0 {
        TempoMark::default()
    } else {
        TempoMark::new(unit, count)
    };
    Some((count * quarters, mark))
}

fn tempo(score: &mut Score, at: At, bpm: f64, mark: TempoMark, hidden: bool, name: String) {
    if !(1.0..1000.0).contains(&bpm) {
        return;
    }
    // A mark says its tempo while that is cut off as reading a Guitar Pro file does.
    let plain = mark == TempoMark::default();
    let whole = if plain {
        bpm.round()
    } else {
        (bpm + 1e-6).floor()
    };
    #[allow(clippy::cast_possible_truncation)]
    let bpm = whole.clamp(1.0, 999.0) as i16;
    let there = |own: &Tempo| own.at.0 == at.0 && near(own.at.1, at.1);
    if score.tempos.iter().rev().take(4).any(there) {
        return;
    }
    score.tempos.push(Tempo {
        at,
        bpm,
        mark,
        hidden,
        name,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_told_from_signs() {
        assert_eq!(held_words("P.M."), Some(Hold::PalmMute));
        assert_eq!(held_words("let ring"), Some(Hold::LetRing));
        assert_eq!(held_words("B V"), Some(Hold::Barre(5, false)));
        assert_eq!(held_words("1/2B XII"), Some(Hold::Barre(12, true)));
        assert_eq!(held_words("CVII"), Some(Hold::Barre(7, false)));
        for text in ["", "Bridge", "Chorus", "with feeling", "C"] {
            assert_eq!(held_words(text), None, "{text}");
        }
    }

    #[test]
    fn jumps_are_known_by_their_words() {
        let none = Element::default();
        let jump = |words: &str| jump_of(words, &none);
        assert_eq!(jump("D.C. al Fine"), Some(DirectionSign::DaCapoAlFine));
        assert_eq!(jump("D.S. al Coda"), Some(DirectionSign::DaSegnoAlCoda));
        assert_eq!(jump("To Coda"), Some(DirectionSign::DaCoda));
        assert_eq!(jump("Fine"), Some(DirectionSign::Fine));
        assert_eq!(jump("a fine day"), None);
        assert_eq!(jump(""), None);
    }
}
