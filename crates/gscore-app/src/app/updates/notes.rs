//! A release's notes, Markdown as written on GitHub, drawn in the update window: read by
//! craft-markdown into craft-flow's model, then headings, (nested, numbered) lists, block
//! quotes, code, emphasis, strikethrough, inline code and links drawn with egui. Links
//! open only when they are `https://`; tables and pictures show their text.

use craft_flow::{FBlock, Fmt, Inline, Kind, Para};
use egui::{FontFamily, RichText};

use crate::app::style;
use crate::fonts::BOLD;

/// The most blocks drawn: notes are a few dozen lines, so this only bounds a hostile answer.
const MAX_BLOCKS: usize = 400;
/// How far a list item's marker is lowered to sit on its text's first line.
const MARKER_DROP: f32 = 2.0;
/// How far each list level is indented.
const LEVEL_INDENT: f32 = 14.0;

/// Draws `text` (Markdown) into `ui`.
pub(super) fn show(ui: &mut egui::Ui, text: &str) {
    let flow = craft_markdown::parse(text);
    // One counter per list level, so numbered items count on and a deeper level restarts.
    let mut counters = [0_u32; 9];
    let mut first = true;
    for block in flow.blocks.iter().take(MAX_BLOCKS) {
        match block {
            FBlock::Para(para) => {
                para_block(ui, para, &mut counters, first);
                first = false;
            }
            FBlock::Table(table) => {
                counters = [0; 9];
                for row in &table.rows {
                    let cells: Vec<String> =
                        row.iter().map(|cell| plain_text(&cell.blocks)).collect();
                    ui.label(RichText::new(cells.join("  ·  ")).weak());
                }
            }
        }
    }
}

fn para_block(ui: &mut egui::Ui, para: &Para, counters: &mut [u32; 9], first: bool) {
    let Some(list) = para.list else {
        *counters = [0; 9];
        match para.kind {
            Kind::Heading(_) | Kind::Title => {
                if !first {
                    ui.add_space(4.0);
                }
                let text: String = para.text();
                ui.label(RichText::new(text.trim()).family(bold()).strong());
            }
            Kind::Rule => {
                ui.separator();
            }
            Kind::Code => {
                ui.label(RichText::new(para.text()).monospace().weak());
            }
            Kind::Quote => {
                ui.horizontal_top(|ui| {
                    ui.add_space(LEVEL_INDENT);
                    inlines(ui, &para.inlines, true);
                });
            }
            Kind::Normal => {
                if !para.inlines.is_empty() {
                    inlines(ui, &para.inlines, false);
                }
            }
        }
        return;
    };
    let level = usize::from(list.level.min(8));
    // A deeper level starts fresh each time it is entered again.
    for deeper in counters.iter_mut().skip(level + 1) {
        *deeper = 0;
    }
    let label = match counters.get_mut(level) {
        Some(counter) if list.ordered => {
            *counter = if *counter == 0 {
                list.start
            } else {
                counter.saturating_add(1)
            };
            format!("{counter}.")
        }
        _ => "•".to_owned(),
    };
    ui.horizontal_top(|ui| {
        ui.add_space(LEVEL_INDENT * level as f32);
        // The text's wrapped row is a little taller than a plain label; lowered by that,
        // the marker sits on the first line's baseline.
        ui.vertical(|ui| {
            ui.add_space(MARKER_DROP);
            ui.label(RichText::new(label).weak());
        });
        ui.add_space(4.0);
        inlines(ui, &para.inlines, false);
    });
}

/// The paragraph's text and links, wrapping at the width left.
fn inlines(ui: &mut egui::Ui, inlines: &[Inline], quote: bool) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for inline in inlines {
            let (text, fmt) = match inline {
                Inline::Text(text, fmt) => (text.as_str(), Some(fmt)),
                Inline::Image(_) | Inline::Anchor(_) | Inline::AnchorEnd(_) => continue,
                Inline::Figure(alt) => (alt.as_str(), None),
                _ => continue,
            };
            if text.is_empty() {
                continue;
            }
            let rich = styled(ui, text, fmt, quote);
            match fmt.and_then(|fmt| fmt.link.as_deref()) {
                Some(url) if url.starts_with("https://") => {
                    ui.hyperlink_to(rich, url);
                }
                _ => {
                    ui.label(rich);
                }
            }
        }
    });
}

/// `text` in the look its formatting asks for. Body text is weak, as before; bold text is
/// drawn in the bold face (the app's fonts have no synthetic bold).
fn styled(ui: &egui::Ui, text: &str, fmt: Option<&Fmt>, quote: bool) -> RichText {
    let mut rich = RichText::new(text);
    let Some(fmt) = fmt else {
        return rich.weak();
    };
    if fmt.code {
        rich = rich.monospace().background_color(style::tokens(ui).panel);
    } else if fmt.bold {
        rich = rich.family(bold());
    }
    if fmt.italic || quote {
        rich = rich.italics();
    }
    if fmt.strike {
        rich = rich.strikethrough();
    }
    if !fmt.bold && fmt.link.is_none() {
        rich = rich.weak();
    }
    rich
}

fn bold() -> FontFamily {
    FontFamily::Name(BOLD.into())
}

/// The plain text of `blocks` (a table cell).
fn plain_text(blocks: &[FBlock]) -> String {
    blocks
        .iter()
        .filter_map(|block| match block {
            FBlock::Para(para) => Some(para.text()),
            FBlock::Table(_) => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
}
