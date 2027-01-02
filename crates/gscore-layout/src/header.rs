//! The top of the first page: title block, credits, tuning and tempo.

use gscore_model::{
    ChordDiagram, MeasureIndex, PageAlign, PageLineKind, Song, SongTextField, TrackView,
};

use crate::Context;
use crate::draw::{ColorToken, DrawOp, Point, Rect, TextAnchor, TextFont};
use crate::error::LayoutError;
use crate::glyph::Glyph;
use crate::marks::{self, TempoSign};
use crate::score_mark::{ScoreMark, ScoreMarkKind};

/// A text of the score's header that can be clicked to edit it in place: which song field
/// it shows, and where it lies on the page.
#[derive(Debug, Clone, PartialEq)]
pub struct HeaderText {
    /// The song text field the text shows.
    pub field: SongTextField,
    /// Where the text is, in staff spaces (the drawn text's box, a little roomy for a
    /// click).
    pub rect: Rect,
}

/// How a line of header text looks.
struct Style {
    /// Font size (em) in staff spaces.
    size: f32,
    font: TextFont,
    anchor: TextAnchor,
    color: ColorToken,
}

const TITLE: Style = Style {
    size: 5.0,
    font: TextFont::Regular,
    anchor: TextAnchor::Middle,
    color: ColorToken::Title,
};
const SUBTITLE: Style = Style { size: 2.2, ..TITLE };
const ARTIST: Style = Style {
    font: TextFont::Bold,
    ..SUBTITLE
};
const CREDIT: Style = Style {
    size: 1.8,
    anchor: TextAnchor::End,
    ..SUBTITLE
};
const INFO: Style = Style {
    size: 1.5,
    font: TextFont::Regular,
    anchor: TextAnchor::Start,
    color: ColorToken::Annotation,
};
const TEMPO: Style = Style {
    size: 1.7,
    font: TextFont::Bold,
    ..INFO
};

/// Baseline-to-baseline distance as a multiple of the font size.
const LINE_HEIGHT: f32 = 1.3;
/// Extra space below the title, whose large descenders would touch the subtitle.
const TITLE_GAP: f32 = 1.2;
/// Scale of the note in the tempo mark.
const TEMPO_NOTE_SCALE: f32 = 0.8;

/// Header text, one line after another.
struct Lines<'o> {
    y: f32,
    ops: &'o mut Vec<DrawOp>,
    /// The editable texts written so far, and where they are.
    texts: &'o mut Vec<HeaderText>,
    /// The marks a click opens an editor for (the tunings and the tempo).
    marks: &'o mut Vec<ScoreMark>,
}

impl Lines<'_> {
    /// Moves down one line of `style` and writes `text` at `x` there.
    fn push(&mut self, text: &str, x: f32, style: &Style) {
        self.y += style.size * LINE_HEIGHT;
        self.ops.push(DrawOp::Text {
            text: text.to_owned(),
            at: Point::new(x, self.y),
            size: style.size,
            font: style.font,
            anchor: style.anchor,
            color: style.color,
        });
    }

    /// [`Self::push`] for a song text field's value, remembering where the text is (with
    /// `width` in staff spaces) so a click can edit that field in place.
    fn push_field(&mut self, field: SongTextField, text: &str, width: f32, x: f32, style: &Style) {
        self.push(text, x, style);
        let left = match style.anchor {
            TextAnchor::Start => x,
            TextAnchor::Middle => x - width / 2.0,
            TextAnchor::End => x - width,
        };
        self.texts.push(HeaderText {
            field,
            rect: Rect {
                origin: Point::new(left, self.y - style.size),
                width,
                height: style.size * LINE_HEIGHT,
            },
        });
    }

    /// A line of the title block as the song's page has it, if it is shown and says something.
    fn push_line(
        &mut self,
        song: &Song,
        field: SongTextField,
        kind: PageLineKind,
        style: &Style,
        ctx: &Context<'_>,
    ) {
        let line = song.page_line(kind);
        let text = line.text.as_deref().unwrap_or_else(|| own_text(kind));
        let Some(text) = song.fill_page_text(text).filter(|_| line.shown) else {
            return;
        };
        let style = &Style {
            anchor: line.align.map_or(style.anchor, anchor),
            size: style.size * line.scale(kind),
            font: font(line.bold, style.font),
            ..*style
        };
        let left = ctx.options.margin_left;
        let right = ctx.options.page_width - ctx.options.margin_right;
        let x = line_x(style.anchor, left, right);
        // A text wider than the page is written smaller.
        let (size, width) = ctx.fitted(&text, style.size);
        let style = &Style { size, ..*style };
        self.push_field(field, &text, width, x, style);
        if kind == PageLineKind::Title {
            self.y += TITLE_GAP;
        }
    }
}

/// The face of a line that is `bold` or not, or as it usually is.
pub(crate) fn font(bold: Option<bool>, usual: TextFont) -> TextFont {
    match bold {
        Some(true) => TextFont::Bold,
        Some(false) => TextFont::Regular,
        None => usual,
    }
}

/// How a line written at `align` is anchored.
pub(crate) fn anchor(align: PageAlign) -> TextAnchor {
    match align {
        PageAlign::Left => TextAnchor::Start,
        PageAlign::Center => TextAnchor::Middle,
        PageAlign::Right => TextAnchor::End,
    }
}

/// Where a line anchored so stands between the margins.
pub(crate) fn line_x(anchor: TextAnchor, left: f32, right: f32) -> f32 {
    match anchor {
        TextAnchor::Start => left,
        TextAnchor::Middle => (left + right) / 2.0,
        TextAnchor::End => right,
    }
}

/// Gap between two tracks' blocks of name and tuning.
const BLOCK_GAP: f32 = 3.0;

/// Draws the header for `tracks` of `song` and returns where it ends (y), the texts a
/// click can edit and the marks a click opens an editor for (each tuning, the tempo). One track gets its tuning on one line; several get a block each (name,
/// then tuning), side by side.
pub(crate) fn draw(
    song: &Song,
    tracks: &[TrackView<'_>],
    ctx: &Context<'_>,
    ops: &mut Vec<DrawOp>,
) -> Result<(f32, Vec<HeaderText>, Vec<ScoreMark>), LayoutError> {
    let options = ctx.options;
    let left = options.margin_left;
    let right = options.page_width - options.margin_right;
    let mut texts = Vec::new();
    let mut marks = Vec::new();
    let mut lines = Lines {
        y: options.margin_top,
        ops,
        texts: &mut texts,
        marks: &mut marks,
    };

    for (field, kind, style) in [
        (SongTextField::Title, PageLineKind::Title, &TITLE),
        (SongTextField::Subtitle, PageLineKind::Subtitle, &SUBTITLE),
        (SongTextField::Artist, PageLineKind::Artist, &ARTIST),
        (SongTextField::Album, PageLineKind::Album, &SUBTITLE),
    ] {
        lines.push_line(song, field, kind, style, ctx);
    }
    for (field, kind) in credits(song) {
        lines.push_line(song, field, kind, &CREDIT, ctx);
    }
    lines.y += INFO.size;
    match tracks {
        [track] => {
            if let Some(tuning) = tuning_text(*track)? {
                lines.push(&tuning, left, &INFO);
                let width = ctx.fonts.text.width(&tuning, INFO.size);
                lines.marks.push(ScoreMark::new(
                    ScoreMarkKind::Tuning {
                        track: track.index(),
                    },
                    left,
                    lines.y - INFO.size,
                    left + width,
                    lines.y - INFO.size + INFO.size * LINE_HEIGHT,
                ));
            }
        }
        _ => track_blocks(tracks, &mut lines, left, right, ctx)?,
    }
    if options.chord_list {
        chord_list(song, tracks, &mut lines, (left, right), ctx);
    }

    // A tempo Guitar Pro hides is played and not written.
    if song.tempo_is_hidden(MeasureIndex::new(0)) {
        let y = lines.y;
        return Ok((y, texts, marks));
    }
    // Tempo mark: a note, then "= 120". The note's stem reaches above the text, so the line
    // is moved down by the stem's height, not the text's.
    let first = MeasureIndex::new(0);
    let sign = TempoSign::new(song.tempo(), song.tempo_mark(first), song.tempo_label());
    let stem = ctx.fonts.music.bbox(Glyph::MetronomeQuarter).y_max * TEMPO_NOTE_SCALE;
    lines.y += stem.max(TEMPO.size * LINE_HEIGHT) - TEMPO.size * LINE_HEIGHT + 0.5;
    let baseline = lines.y + TEMPO.size * LINE_HEIGHT;
    let note_x = sign.draw_label(left, baseline, (TEMPO.size, TEMPO.color), lines.ops);
    let note_at = Point::new(note_x, baseline);
    let text_x = sign.draw_note(note_at, TEMPO_NOTE_SCALE, ctx, lines.ops);
    let tempo = sign.text();
    lines.push(&tempo, text_x, &TEMPO);
    let y = lines.y;
    // The header's tempo is the one the first bar starts at.
    lines.marks.push(ScoreMark::new(
        ScoreMarkKind::Tempo {
            measure: MeasureIndex::new(0),
        },
        left,
        y - stem.max(TEMPO.size),
        text_x + ctx.fonts.text.width(&tempo, TEMPO.size) * 1.08,
        y + 0.3,
    ));
    Ok((y, texts, marks))
}

/// The gap between two diagrams of the chord list, and above each of its rows.
const CHORD_GAP: f32 = 1.6;
const CHORD_ROW_GAP: f32 = 1.0;
/// The most rows of the chord list: the music starts on the first page.
const CHORD_ROWS: usize = 4;

/// The chords of `tracks`, each once in the order they appear, side by side from the left.
fn chord_list(
    song: &Song,
    tracks: &[TrackView<'_>],
    lines: &mut Lines<'_>,
    (left, right): (f32, f32),
    ctx: &Context<'_>,
) {
    let mut chords: Vec<ChordDiagram> = Vec::new();
    for used in tracks.iter().flat_map(|t| song.chords_used(t.index())) {
        // One shown by its name alone has no grid here either.
        let listed = chords.iter().any(|chord| chord.same_chord(&used.diagram));
        if !listed && !used.diagram.hide_grid {
            chords.push(used.diagram);
        }
    }
    let mut rows: Vec<Vec<(f32, ChordDiagram)>> = Vec::new();
    let mut x = right;
    for diagram in chords {
        // Beside the grid stands the first fret of one up the neck, over it the name.
        let grid = marks::chord::half_width(&diagram);
        let fret = if diagram.base_fret > 1 { 2.0 } else { 0.0 };
        let name = ctx.fonts.text.width(&diagram.name, marks::chord::NAME_SIZE) * 1.08;
        let half = grid.max(name / 2.0);
        let width = half + half.max(grid + fret);
        let fits = x + width <= right;
        match rows.last_mut() {
            Some(row) if fits => row.push((x + half, diagram)),
            _ => {
                x = left;
                rows.push(vec![(x + half, diagram)]);
            }
        }
        x += width + CHORD_GAP;
    }
    for row in rows.iter().take(CHORD_ROWS) {
        let tallest = row.iter().map(|(_, diagram)| marks::chord::height(diagram));
        let fingers = row.iter().any(|(_, diagram)| diagram.show_fingers);
        lines.y += CHORD_ROW_GAP + tallest.fold(0.0, f32::max);
        for (x, diagram) in row {
            marks::chord::draw(*x, lines.y, diagram, lines.ops);
        }
        if fingers {
            lines.y += marks::chord::FINGERS;
        }
    }
}

/// Each track's name with its tuning below, in blocks from left to right that wrap onto
/// another row when the line is full.
fn track_blocks(
    tracks: &[TrackView<'_>],
    lines: &mut Lines<'_>,
    left: f32,
    right: f32,
    ctx: &Context<'_>,
) -> Result<(), LayoutError> {
    let mut blocks = Vec::with_capacity(tracks.len());
    for track in tracks {
        let mut block = vec![track.name().trim().to_owned()];
        let tuned = match block_tuning(*track)? {
            Some(tuning) => {
                block.push(tuning);
                true
            }
            None => false,
        };
        let block: Vec<(String, f32, f32)> = block
            .into_iter()
            .map(|line| {
                let (size, width) = ctx.fitted(&line, INFO.size);
                (line, size, width)
            })
            .collect();
        let width = block.iter().map(|line| line.2).fold(0.0_f32, f32::max);
        blocks.push((block, width, tuned.then(|| track.index())));
    }
    let line_height = INFO.size * LINE_HEIGHT;
    let row_top = lines.y;
    let mut x = left;
    let mut top = row_top;
    let mut tallest = 0_usize;
    for (block, width, tuned) in blocks {
        if x > left && x + width > right {
            top += tallest as f32 * line_height;
            x = left;
            tallest = 0;
        }
        for (row, (text, size, _)) in block.iter().enumerate() {
            lines.ops.push(DrawOp::Text {
                text: text.clone(),
                at: Point::new(x, top + (row as f32 + 1.0) * line_height),
                size: *size,
                font: INFO.font,
                anchor: INFO.anchor,
                color: INFO.color,
            });
        }
        // The tuning is the block's second line.
        if let Some(track) = tuned {
            lines.marks.push(ScoreMark::new(
                ScoreMarkKind::Tuning { track },
                x,
                top + 2.0 * line_height - INFO.size,
                x + width,
                top + 2.0 * line_height + 0.3,
            ));
        }
        tallest = tallest.max(block.len());
        x += width + BLOCK_GAP;
    }
    lines.y = top + tallest as f32 * line_height;
    Ok(())
}

/// A tuning for a track's block: its name ("Drop D"), or its notes lowest string first;
/// `None` for a track without one (drums).
fn block_tuning(track: TrackView<'_>) -> Result<Option<String>, LayoutError> {
    if track.is_percussion() {
        return Ok(None);
    }
    let Some(strings) = track.tuning()? else {
        return Ok(None);
    };
    Ok(Some(match track.tuning_name()? {
        Some(name) => name,
        None => {
            let notes: Vec<&str> = strings.iter().rev().map(|s| s.pitch.note_name()).collect();
            notes.join(" ")
        }
    }))
}

/// Guitar Pro's own text of a line of the title block.
fn own_text(kind: PageLineKind) -> &'static str {
    match kind {
        PageLineKind::Title => "%TITLE%",
        PageLineKind::Subtitle => "%SUBTITLE%",
        PageLineKind::Artist => "%ARTIST%",
        PageLineKind::Album => "%ALBUM%",
        PageLineKind::Words => "Words by %WORDS%",
        PageLineKind::Music => "Music by %MUSIC%",
        PageLineKind::WordsAndMusic => "Words & Music by %MUSIC%",
        PageLineKind::TabAuthor => "Tabbed by %TABBER%",
        PageLineKind::Copyright
        | PageLineKind::PageNumber
        | PageLineKind::LaterPageNumber
        | PageLineKind::RunningHeader => "",
    }
}

/// The lines naming the authors, with the song field each shows: one for words and music
/// together when one person wrote both (it shows the composer's name), else one each.
fn credits(song: &Song) -> Vec<(SongTextField, PageLineKind)> {
    let one = !song.composer().is_empty()
        && song.lyricist() == song.composer()
        && song.page_line(PageLineKind::WordsAndMusic).shown;
    let mut lines = if one {
        vec![(SongTextField::Composer, PageLineKind::WordsAndMusic)]
    } else {
        vec![
            (SongTextField::Lyricist, PageLineKind::Words),
            (SongTextField::Composer, PageLineKind::Music),
        ]
    };
    lines.push((SongTextField::TabAuthor, PageLineKind::TabAuthor));
    lines
}

/// "Tuning: DADGAD (D A D G A D)", lowest string first; `None` without a tuning.
fn tuning_text(track: TrackView<'_>) -> Result<Option<String>, LayoutError> {
    let Some(strings) = track.tuning()? else {
        return Ok(None);
    };
    let notes: Vec<&str> = strings.iter().rev().map(|s| s.pitch.note_name()).collect();
    let notes = notes.join(" ");
    Ok(Some(match track.tuning_name()? {
        Some(name) => format!("Tuning: {name} ({notes})"),
        None => format!("Tuning: {notes}"),
    }))
}
