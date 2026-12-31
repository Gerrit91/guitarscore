//! The note a click or Enter would write, drawn where it would go: a notehead on its line of
//! the standard notation, or a fret number on its string.

use eframe::egui::{self, Color32, FontId, Painter, Pos2, Stroke};
use gscore_edit::Cursor;
use gscore_layout::{Glyph, MusicFontChoice, Places, Point, Theme};
use gscore_model::{Fret, NoteValue};

use crate::canvas;

/// How strongly the note at the keyboard's cursor is drawn.
pub(super) const LIGHT: f32 = 0.35;
/// The same for the one under the pointer.
pub(super) const STRONG: f32 = 0.8;
/// How long the pointer rests on the note before it hides, in seconds. Hidden at once, it
/// would flicker on its way over the beats.
pub(super) const HIDE_POINTER_AFTER: f32 = 0.7;
/// How far a ledger line sticks out beside the notehead, in staff spaces.
const LEDGER: f32 = 1.0;

/// A note that is not written yet, on the layout's page or on the screen.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Ghost<P> {
    /// Its middle.
    pub(super) at: P,
    /// The ledger lines it needs, at its x.
    ledgers: Vec<P>,
    /// On a tablature.
    fret: Option<Fret>,
    /// Points for one staff space.
    scale: f32,
    /// How much larger than in the score a fret is drawn.
    pub(super) size: f32,
}

/// A note of the cursor's beat on the line or space `step`.
pub(super) fn on_line(places: &Places, cursor: Cursor, step: i32) -> Option<Ghost<Point>> {
    let (x, _) = places.beat_x(cursor.measure, cursor.voice, cursor.beat)?;
    let ledgers = places.ledger_ys(cursor.measure, step);
    Some(Ghost {
        at: Point::new(x, places.line_y(cursor.measure, step)?),
        ledgers: ledgers.into_iter().map(|y| Point::new(x, y)).collect(),
        fret: None,
        scale: 1.0,
        size: 1.0,
    })
}

/// `fret` on the cursor's string.
pub(super) fn on_string(places: &Places, cursor: Cursor, fret: Fret) -> Option<Ghost<Point>> {
    let (x, system) = places.beat_x(cursor.measure, cursor.voice, cursor.beat)?;
    system.shows_tab.then(|| Ghost {
        at: Point::new(x, system.string_y(cursor.string)),
        ledgers: Vec::new(),
        fret: Some(fret),
        scale: 1.0,
        size: 1.0,
    })
}

/// Step entry's drag on the tablature: up raises the fret, down lowers it, like a knob.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct FretDrag {
    /// The beat and string pressed.
    pub(super) cursor: Cursor,
    /// The fret it began with.
    from: f32,
    /// The height at which it is that fret.
    zero: f32,
    /// The highest fret there is.
    highest: f32,
    /// Where the pointer was last.
    y: f32,
}

/// How far a drag goes for one fret, in points.
const FRET_STEP: f32 = 10.0;

impl FretDrag {
    pub(super) fn new(cursor: Cursor, from: Fret, highest: u8, pressed: Pos2) -> Self {
        FretDrag {
            cursor,
            from: f32::from(from.get()),
            zero: pressed.y,
            highest: f32::from(highest.max(from.get())),
            y: pressed.y,
        }
    }

    pub(super) fn to(&mut self, pos: Pos2) {
        // Past the ends nothing adds up: the way back counts at once.
        self.y = pos.y;
        let lowest = self.y - self.from * FRET_STEP;
        let highest = self.y + (self.highest - self.from) * FRET_STEP;
        self.zero = self.zero.clamp(lowest, highest);
    }

    /// The fret it is at. A press that moves less than a whole step stays where it began.
    pub(super) fn fret(&self) -> Option<Fret> {
        Fret::new((self.from + ((self.zero - self.y) / FRET_STEP).trunc()) as u8).ok()
    }
}

impl Ghost<Point> {
    pub(super) fn on_screen(self, to_screen: &dyn Fn(Point) -> Pos2, scale: f32) -> Ghost<Pos2> {
        Ghost {
            at: to_screen(self.at),
            ledgers: self.ledgers.into_iter().map(to_screen).collect(),
            fret: self.fret,
            scale,
            size: self.size,
        }
    }
}

impl Ghost<Pos2> {
    /// Draws it in the cursor's color, a note with the head of the length `value`.
    pub(super) fn paint(
        &self,
        painter: &Painter,
        value: NoteValue,
        music: MusicFontChoice,
        theme: &Theme,
        strength: f32,
    ) {
        let ink: Color32 = canvas::color(theme.cursor).gamma_multiply(strength);
        if let Some(fret) = self.fret {
            let font = FontId::proportional(1.5 * self.scale * self.size);
            let text = painter.layout_no_wrap(fret.get().to_string(), font, ink);
            let rect = egui::Align2::CENTER_CENTER.anchor_size(self.at, text.size());
            // The string does not run through the number.
            painter.rect_filled(
                rect.shrink2(egui::vec2(0.0, 2.0)),
                0.0,
                canvas::color(theme.paper),
            );
            painter.galley(rect.min, text, ink);
            return;
        }
        for line in &self.ledgers {
            let half = egui::vec2(LEDGER * self.scale, 0.0);
            let stroke = Stroke::new((0.16 * self.scale).max(1.0), ink);
            painter.line_segment([*line - half, *line + half], stroke);
        }
        let (glyph, width) = match value.value() {
            1 => (Glyph::NoteheadWhole, 1.69),
            2 => (Glyph::NoteheadHalf, 1.18),
            _ => (Glyph::NoteheadBlack, 1.18),
        };
        let at = self.at - egui::vec2(width / 2.0 * self.scale, 0.0);
        canvas::paint_glyph(painter, glyph, at, self.scale, music, ink);
    }
}
