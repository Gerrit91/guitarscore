//! One `<note>`: its pitch, its place on the strings, and what is written about it.

use super::tree::Element;
use crate::model::*;

/// A note as it is read. Its string and fret are chosen once its track is known.
#[derive(Debug, Clone, Default)]
pub(super) struct ReadNote {
    /// The MIDI pitch it is written at, or its General MIDI drum.
    pub(super) pitch: i16,
    pub(super) string: Option<i8>,
    pub(super) fret: Option<i16>,
    /// It goes on from a note before.
    pub(super) tied: bool,
    /// How far each step of its bend goes, and whether it starts bent.
    pub(super) bend: Steps,
    pub(super) trill: bool,
    /// Its finger where fingers are numbered from the thumb (1 to 5), as on a piano.
    pub(super) finger: Option<Fingering>,
    /// How it is spelled.
    pub(super) spelled: Option<SpelledPitch>,
    /// What it does; the string and the fret are not set.
    pub(super) note: Note,
}

/// The steps of a bend, in quarter tones.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Steps {
    pub(super) before: i32,
    pub(super) steps: Vec<i32>,
}

/// What a `<note>` says about its beat.
#[derive(Debug, Clone, Default)]
pub(super) struct ReadBeat {
    /// The effects and lyrics; it has no notes.
    pub(super) beat: Beat,
    /// The numbers of the slurs that start and end here.
    pub(super) slurs_start: Vec<String>,
    pub(super) slurs_stop: Vec<String>,
    pub(super) fermata: Option<&'static str>,
}

const LETTERS: [(&str, i16); 7] = [
    ("C", 0),
    ("D", 2),
    ("E", 4),
    ("F", 5),
    ("G", 7),
    ("A", 9),
    ("B", 11),
];

/// The MIDI pitch of a letter in an octave.
pub(super) fn pitch_of(step: &str, alter: f64, octave: i16) -> Option<i16> {
    let (_, letter) = LETTERS.iter().find(|(own, _)| *own == step)?;
    let alter = (-2..=2_i16).find(|own| (f64::from(*own) - alter).abs() < 0.5)?;
    let octave = octave.saturating_add(1).saturating_mul(12);
    let pitch = octave.saturating_add(*letter).saturating_add(alter);
    (0..=127).contains(&pitch).then_some(pitch)
}

/// How `pitch`, a `<pitch>`, is spelled.
pub(super) fn spelled(pitch: &Element) -> Option<SpelledPitch> {
    let accidental = match pitch.number::<f64>("alter").unwrap_or(0.0) {
        0.0 => "",
        1.0 => "#",
        -1.0 => "b",
        2.0 => "x",
        -2.0 => "bb",
        _ => return None,
    };
    Some(SpelledPitch {
        step: pitch.text("step").to_owned(),
        accidental: accidental.to_owned(),
        // Guitar Pro counts octaves from MIDI's lowest C.
        octave: pitch.number::<i32>("octave")?.checked_add(1)?,
    })
}

/// The drum a kit's part most often has at this place on a treble staff.
pub(super) fn usual_drum(note: &Element, cross: bool) -> i16 {
    let place = note.child("unpitched");
    let step = place.map_or("", |place| place.text("display-step"));
    let octave = place.and_then(|place| place.number::<i16>("display-octave"));
    match (step, octave.unwrap_or(5), cross) {
        ("D" | "E", 4, true) => 44,
        ("D" | "E", 4, false) => 35,
        ("F", 4, _) => 36,
        ("G", 4, _) => 41,
        ("A", 4, _) => 43,
        ("B", 4, _) => 45,
        ("C", 5, true) => 37,
        ("D", 5, false) => 47,
        ("E", 5, false) => 48,
        ("F", 5, false) => 50,
        ("D" | "E" | "F", 5, true) => 51,
        ("G", 5, _) => 42,
        ("A", 5, _) => 49,
        ("B", 5, _) => 57,
        _ => 38,
    }
}

/// Everything called `name` in the notations of `note`, below `group`.
fn notations<'a>(note: &'a Element, group: &'a str) -> impl Iterator<Item = &'a Element> {
    let all = note.all("notations");
    all.flat_map(move |notations| notations.all(group))
        .flat_map(|group| group.children.iter())
}

fn joins<'a>(note: &'a Element, name: &'a str) -> impl Iterator<Item = &'a Element> {
    note.all("notations").flat_map(move |all| all.all(name))
}

fn starts(join: &Element) -> bool {
    join.attribute("type") == "start"
}

/// Reads what `note` says of itself and of its beat, which has it as its `first` note or not.
/// `own` files are GuitarScore's: signs that mean something else elsewhere are read, too.
pub(super) fn read(
    note: &Element,
    pitch: i16,
    percussion: bool,
    own: bool,
) -> (ReadNote, ReadBeat) {
    let mut read = ReadNote {
        pitch,
        tied: note.all("tie").any(|tie| tie.attribute("type") == "stop")
            || joins(note, "tied").any(|tie| tie.attribute("type") == "stop"),
        ..ReadNote::default()
    };
    let mut beat = ReadBeat::default();
    let head = note.child("notehead");
    if !percussion && head.is_some_and(|head| head.own_text() == "x") {
        read.note.kind = NoteType::Dead;
    } else {
        read.note.kind = NoteType::Normal;
    }
    let effect = &mut read.note.effect;
    effect.ghost_note = head.is_some_and(|head| head.attribute("parentheses") == "yes");
    let mute = note.at(&["play", "mute"]);
    effect.palm_mute = mute.is_some_and(|mute| mute.own_text() == "palm");
    effect.let_ring = joins(note, "tied").any(|tie| tie.attribute("type") == "let-ring");
    technical(note, &mut read, &mut beat, own);
    ornaments(note, &mut read);
    articulations(note, &mut read.note.effect);
    slurs(note, &mut read.note.effect, &mut beat);
    signs(note, &mut beat, own);
    lyrics(note, &mut beat.beat);
    (read, beat)
}

fn technical(note: &Element, read: &mut ReadNote, beat: &mut ReadBeat, own: bool) {
    let effect = &mut read.note.effect;
    let mut bar = Steps::default();
    for sign in notations(note, "technical") {
        let text = sign.own_text();
        match sign.name.as_str() {
            "string" => read.string = text.parse().ok(),
            "fret" => read.fret = text.parse().ok(),
            "hammer-on" | "pull-off" if starts(sign) => effect.hammer = true,
            "bend" => {
                let steps = if sign.has("with-bar") {
                    &mut bar
                } else {
                    &mut read.bend
                };
                bend_step(sign, steps);
            }
            "harmonic" => {
                let kind = if sign.has("artificial") {
                    HarmonicType::Artificial
                } else {
                    HarmonicType::Natural
                };
                effect.harmonic = Some(HarmonicEffect {
                    kind,
                    ..HarmonicEffect::default()
                });
            }
            "fingering" => {
                effect.left_hand_finger = finger(text);
                read.finger = from_thumb(text);
            }
            "pluck" => effect.right_hand_finger = finger(text),
            "down-bow" => beat.beat.effect.pick_stroke = BeatStrokeDirection::Down,
            "up-bow" => beat.beat.effect.pick_stroke = BeatStrokeDirection::Up,
            "tap" if sign.attribute("hand") == "left" => effect.left_hand_tapped = true,
            "tap" => beat.beat.effect.slap_effect = SlapEffect::Tapping,
            "golpe" => beat.beat.kept.golpe = Some("Finger".to_owned()),
            // Elsewhere they are a brass player's.
            "open" if own => beat.beat.kept.wah = Some("Open".to_owned()),
            "stopped" if own => beat.beat.kept.wah = Some("Closed".to_owned()),
            "other-technical" if text.starts_with("rasg.") => {
                beat.beat.effect.has_rasgueado = true;
                let pattern = text.trim_start_matches("rasg.").trim();
                beat.beat.kept.rasgueado = (!pattern.is_empty()).then(|| pattern.to_owned());
            }
            "other-technical" => other_technical(text, effect, &mut beat.beat.effect),
            _ => {}
        }
    }
    if let Some(points) = bar.points(0) {
        beat.beat.effect.tremolo_bar = Some(BendEffect {
            kind: match points.first().zip(points.last()) {
                Some((first, last)) if last.value < first.value => BendType::Dive,
                Some((first, last)) if last.value > first.value => BendType::ReleaseUp,
                _ => BendType::Dip,
            },
            points,
            ..BendEffect::default()
        });
    }
}

/// The signs MusicXML has no name for.
fn other_technical(text: &str, effect: &mut NoteEffect, beat: &mut BeatEffects) {
    let harmonic = match text {
        "T.H." => HarmonicType::Tapped,
        "P.H." => HarmonicType::Pinch,
        "S.H." => HarmonicType::Semi,
        "S" => {
            beat.slap_effect = SlapEffect::Slapping;
            return;
        }
        "P" => {
            beat.slap_effect = SlapEffect::Popping;
            return;
        }
        _ => return,
    };
    effect.harmonic = Some(HarmonicEffect {
        kind: harmonic,
        ..HarmonicEffect::default()
    });
}

/// A finger as pianists number them.
fn from_thumb(text: &str) -> Option<Fingering> {
    match text {
        "1" => Some(Fingering::Thumb),
        "2" => Some(Fingering::Index),
        "3" => Some(Fingering::Middle),
        "4" => Some(Fingering::Annular),
        "5" => Some(Fingering::Little),
        _ => None,
    }
}

fn finger(text: &str) -> Fingering {
    match text {
        "0" | "t" | "T" | "p" => Fingering::Thumb,
        "1" | "i" => Fingering::Index,
        "2" | "m" => Fingering::Middle,
        "3" | "a" => Fingering::Annular,
        "4" | "c" | "e" => Fingering::Little,
        _ => Fingering::Open,
    }
}

fn bend_step(sign: &Element, steps: &mut Steps) {
    let semitones = sign.number::<f64>("bend-alter").unwrap_or(0.0);
    let wanted = (semitones * 2.0).round();
    let quarter_tones = (-24..=24_i32).find(|own| f64::from(*own) == wanted);
    let mut step = quarter_tones.unwrap_or(0);
    if sign.has("release") {
        step = step.saturating_abs().saturating_neg();
    }
    if sign.has("pre-bend") && steps.steps.is_empty() {
        steps.before = step;
    } else if step != 0 {
        steps.steps.push(step);
    }
}

impl Steps {
    pub(super) fn is_empty(&self) -> bool {
        self.before == 0 && self.steps.is_empty()
    }

    /// The highest step it ends at, for the note that goes on from it; `from` is where it starts.
    pub(super) fn end(&self, from: i32) -> i32 {
        let sum = self
            .steps
            .iter()
            .fold(0_i32, |sum, step| sum.saturating_add(*step));
        from.saturating_add(self.before).saturating_add(sum)
    }

    /// The points over the note's length: each step takes an equal part of it, one alone
    /// the first half. `None` when nothing moves.
    pub(super) fn points(&self, from: i32) -> Option<Vec<BendPoint>> {
        if self.is_empty() {
            return None;
        }
        let mut level = from.saturating_add(self.before);
        let mut levels = vec![level];
        for step in &self.steps {
            level = level.saturating_add(*step);
            levels.push(level);
        }
        if levels.len() <= 2 {
            // Reached halfway, then held.
            levels.push(level);
        }
        let parts = levels.len().saturating_sub(1).max(1);
        let points = levels.iter().enumerate().map(|(index, level)| BendPoint {
            position: u8::try_from(index.saturating_mul(12).checked_div(parts).unwrap_or(0))
                .unwrap_or(12),
            value: i8::try_from((*level).clamp(-48, 48)).unwrap_or(0),
            vibrato: false,
        });
        Some(points.collect())
    }

    /// The bend of a note that starts `from` where the one before it was left.
    /// `None` when it does not move by itself: a held note stays where it is.
    pub(super) fn bend(&self, from: i32) -> Option<BendEffect> {
        if self.is_empty() {
            return None;
        }
        let points = self.points(from)?;
        let first = points.first()?.value;
        let last = points.last()?.value;
        let highest = points.iter().map(|point| point.value).max()?;
        let lowest = points.iter().map(|point| point.value).min()?;
        let kind = if last > first {
            BendType::Bend
        } else if last < first {
            BendType::ReleaseUp
        } else if highest > first {
            BendType::BendRelease
        } else if lowest < first {
            BendType::PrebendRelease
        } else {
            BendType::Prebend
        };
        Some(BendEffect {
            kind,
            value: i16::from(highest).saturating_mul(2),
            points,
            ..BendEffect::default()
        })
    }
}

fn ornaments(note: &Element, read: &mut ReadNote) {
    let mut waves = None;
    for sign in notations(note, "ornaments") {
        let name = match sign.name.as_str() {
            "trill-mark" => {
                read.trill = true;
                continue;
            }
            "wavy-line" => {
                waves = Some(sign.attribute("number") == "2");
                continue;
            }
            "tremolo" => {
                if let "" | "single" = sign.attribute("type") {
                    let value = match sign.own_text() {
                        "1" => 8,
                        "2" => 16,
                        _ => 32,
                    };
                    let duration = Duration {
                        value,
                        ..Duration::default()
                    };
                    read.note.effect.tremolo_picking = Some(TremoloPickingEffect { duration });
                }
                continue;
            }
            // MusicXML's mordent has the stroke of the lower one.
            "inverted-mordent" => "UpperMordent",
            "mordent" => "LowerMordent",
            "turn" => "Turn",
            "inverted-turn" => "InvertedTurn",
            _ => continue,
        };
        read.note.effect.ornament = Some(name.to_owned());
    }
    // A wave behind a trill is how long it lasts.
    if let Some(wide) = waves.filter(|_| !read.trill) {
        read.note.effect.vibrato = true;
        read.note.effect.wide_vibrato = wide;
    }
}

fn articulations(note: &Element, effect: &mut NoteEffect) {
    for sign in notations(note, "articulations") {
        match sign.name.as_str() {
            "accent" => effect.accentuated_note = true,
            "strong-accent" => effect.heavy_accentuated_note = true,
            "staccato" | "staccatissimo" => effect.staccato = true,
            "scoop" => effect.slides.push(SlideType::IntoFromBelow),
            "plop" => effect.slides.push(SlideType::IntoFromAbove),
            "doit" => effect.slides.push(SlideType::OutUpWards),
            "falloff" => effect.slides.push(SlideType::OutDownwards),
            "other-articulation" => match sign.own_text() {
                "pick slide up" => effect.slides.push(SlideType::PickSlideUp),
                "pick slide" | "pick slide down" => {
                    effect.slides.push(SlideType::PickSlideDown);
                }
                _ => {}
            },
            _ => {}
        }
    }
    let loud = notations(note, "dynamics").any(|sign| sign.name.contains("fz"));
    effect.heavy_accentuated_note |= loud;
}

/// Slides, and the slurs: one that starts with a hammer-on or a slide says how that is played,
/// the others hold over several beats.
fn slurs(note: &Element, effect: &mut NoteEffect, beat: &mut ReadBeat) {
    let slides = joins(note, "slide").chain(joins(note, "glissando"));
    let slides = slides.filter(|slide| starts(slide)).count() > 0;
    let mut joined = effect.hammer || slides;
    let mut legato = false;
    for slur in joins(note, "slur") {
        let number = slur.attribute("number").to_owned();
        match slur.attribute("type") {
            "start" if note.has("grace") => effect.hammer = !slides,
            "start" if std::mem::take(&mut joined) => legato = true,
            "start" => beat.slurs_start.push(number),
            "stop" => beat.slurs_stop.push(number),
            _ => {}
        }
    }
    if slides {
        effect.slides.push(if legato {
            SlideType::LegatoSlideTo
        } else {
            SlideType::ShiftSlideTo
        });
    }
}

/// The signs of the whole beat.
fn signs(note: &Element, beat: &mut ReadBeat, own: bool) {
    if let Some(roll) = joins(note, "arpeggiate").next() {
        // A roll that goes up starts at the lowest string: a downstroke.
        let direction = if roll.attribute("direction") == "down" {
            BeatStrokeDirection::Up
        } else {
            BeatStrokeDirection::Down
        };
        // MusicXML has one sign for both; ours say when it is a brush stroke.
        let brush = joins(note, "technical")
            .flat_map(|technical| technical.all("other-technical"))
            .any(|sign| sign.own_text() == "brush");
        if brush {
            beat.beat.effect.stroke = BeatStroke {
                direction,
                value: 32,
                ..BeatStroke::default()
            };
        } else {
            beat.beat.effect.arpeggio = direction;
        }
    }
    if let Some(fermata) = joins(note, "fermata").next() {
        beat.fermata = Some(match fermata.own_text() {
            "double-angled" => "VeryShort",
            "angled" => "Short",
            "square" => "Long",
            "double-square" => "VeryLong",
            _ => "Medium",
        });
    }
    // Other programs write the direction every stem has.
    let stem = match note.text("stem") {
        "up" if own => "Upward",
        "down" if own => "Downward",
        _ => return,
    };
    beat.beat.kept.user_stem_orientation = Some(stem.to_owned());
}

fn lyrics(note: &Element, beat: &mut Beat) {
    for (index, lyric) in note.all("lyric").enumerate() {
        let line = lyric.attribute("number").parse::<usize>().ok();
        let line = line.and_then(|line| line.checked_sub(1)).unwrap_or(index);
        if line >= 5 {
            continue;
        }
        let parts = lyric.all("text").map(Element::own_text);
        let mut text = parts.collect::<Vec<_>>().join("+");
        if text.is_empty() {
            continue;
        }
        let syllabic = lyric.all("syllabic").last().map_or("", Element::own_text);
        if matches!(syllabic, "begin" | "middle") {
            text.push('-');
        }
        if beat.lyrics.len() <= line {
            beat.lyrics.resize(line.saturating_add(1), String::new());
        }
        if let Some(own) = beat.lyrics.get_mut(line) {
            *own = text;
        }
    }
}

impl ReadBeat {
    /// Adds what another note of the chord says about the beat.
    pub(super) fn join(&mut self, other: ReadBeat) {
        let own = &mut self.beat;
        let theirs = other.beat;
        let effect = &mut own.effect;
        if effect.pick_stroke == BeatStrokeDirection::None {
            effect.pick_stroke = theirs.effect.pick_stroke;
        }
        if effect.slap_effect == SlapEffect::None {
            effect.slap_effect = theirs.effect.slap_effect;
        }
        if effect.stroke.direction == BeatStrokeDirection::None {
            effect.stroke = theirs.effect.stroke;
        }
        // Every note of the chord has the roll, one of them says that it is a brush stroke.
        if effect.stroke.direction != BeatStrokeDirection::None {
            effect.arpeggio = BeatStrokeDirection::None;
        } else if effect.arpeggio == BeatStrokeDirection::None {
            effect.arpeggio = theirs.effect.arpeggio;
        }
        effect.has_rasgueado |= theirs.effect.has_rasgueado;
        own.kept.rasgueado = own.kept.rasgueado.take().or(theirs.kept.rasgueado);
        effect.tremolo_bar = effect.tremolo_bar.take().or(theirs.effect.tremolo_bar);
        own.kept.golpe = own.kept.golpe.take().or(theirs.kept.golpe);
        own.kept.wah = own.kept.wah.take().or(theirs.kept.wah);
        if own.lyrics.is_empty() {
            own.lyrics = theirs.lyrics;
        }
        self.slurs_start.extend(other.slurs_start);
        self.slurs_stop.extend(other.slurs_stop);
        self.fermata = self.fermata.or(other.fermata);
    }
}

impl ReadNote {
    /// Adds what the same note says on the tab staff below: where it is played, and signs
    /// some programs write there only.
    pub(super) fn join(&mut self, tab: &ReadNote) {
        self.string = self.string.or(tab.string);
        self.fret = self.fret.or(tab.fret);
        if self.bend.is_empty() {
            self.bend = tab.bend.clone();
        }
        let (own, tab_effect) = (&mut self.note.effect, &tab.note.effect);
        own.hammer |= tab_effect.hammer;
        own.palm_mute |= tab_effect.palm_mute;
        own.let_ring |= tab_effect.let_ring;
        own.vibrato |= tab_effect.vibrato;
        own.left_hand_tapped |= tab_effect.left_hand_tapped;
        if own.harmonic.is_none() {
            own.harmonic.clone_from(&tab_effect.harmonic);
        }
        if own.slides.is_empty() {
            own.slides.clone_from(&tab_effect.slides);
        }
        if tab.note.kind == NoteType::Dead {
            self.note.kind = NoteType::Dead;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(before: i32, steps: &[i32], from: i32) -> Vec<(u8, i8)> {
        let steps = Steps {
            before,
            steps: steps.to_vec(),
        };
        let points = steps.points(from).unwrap_or_default().into_iter();
        points.map(|point| (point.position, point.value)).collect()
    }

    #[test]
    fn a_bends_steps_become_its_points() {
        assert_eq!(shape(0, &[4], 0), [(0, 0), (6, 4), (12, 4)]);
        assert_eq!(shape(0, &[4, -4], 0), [(0, 0), (6, 4), (12, 0)]);
        assert_eq!(shape(3, &[-3], 0), [(0, 3), (6, 0), (12, 0)]);
        // A tied note goes on from where the one before was left.
        assert_eq!(shape(0, &[-4], 4), [(0, 4), (6, 0), (12, 0)]);
        assert_eq!(shape(0, &[], 0), []);
    }

    #[test]
    fn a_letter_has_its_midi_pitch() {
        assert_eq!(pitch_of("E", 0.0, 2), Some(40));
        assert_eq!(pitch_of("B", 1.0, 3), Some(60));
        assert_eq!(pitch_of("D", -1.0, 4), Some(61));
        assert_eq!(pitch_of("H", 0.0, 4), None);
        assert_eq!(pitch_of("G", 2.0, 9), None);
    }
}
