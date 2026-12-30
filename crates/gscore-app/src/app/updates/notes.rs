//! A release's notes, Markdown as written on GitHub, drawn in the update window: read by
//! craft-markdown into craft-flow's model, then headings, (nested, numbered) lists, block
//! quotes, GitHub's alerts (`alerts`), code, emphasis, strikethrough, inline code and links drawn with egui. Links
//! open only when they are `https://`; a bare `https://` address in the text is a link too,
//! as GitHub shows it (its generated notes name pull requests and the changelog so); tables
//! and pictures show their text.

mod alerts;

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
    let mut blocks = flow.blocks.iter().take(MAX_BLOCKS).peekable();
    while let Some(block) = blocks.next() {
        if let Some((alert, para)) = alerts::start(block) {
            alerts::show(ui, alert, |ui| {
                alert_para(ui, &para, &mut counters);
                while let Some(FBlock::Para(para)) = blocks.next_if(|own| alerts::goes_on(own)) {
                    alert_para(ui, para, &mut counters);
                }
            });
            first = false;
            continue;
        }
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

/// A paragraph or list item of an alert: upright, unlike a quote's.
fn alert_para(ui: &mut egui::Ui, para: &Para, counters: &mut [u32; 9]) {
    if para.list.is_some() {
        para_block(ui, para, counters, false);
    } else if !para.text().is_empty() {
        *counters = [0; 9];
        inlines(ui, &para.inlines, false);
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
            if let Some(url) = fmt.and_then(|fmt| fmt.link.as_deref()) {
                let rich = styled(ui, text, fmt, quote);
                if url.starts_with("https://") {
                    ui.hyperlink_to(rich, url);
                } else {
                    ui.label(rich);
                }
                continue;
            }
            // Code is shown as written; elsewhere a bare address is a link.
            if fmt.is_some_and(|fmt| fmt.code) {
                ui.label(styled(ui, text, fmt, quote));
                continue;
            }
            for (part, url) in bare_links(text) {
                match url {
                    Some(url) => {
                        let linked = Fmt {
                            link: Some(url.into()),
                            ..fmt.cloned().unwrap_or_default()
                        };
                        ui.hyperlink_to(styled(ui, part, Some(&linked), quote), url);
                    }
                    None => {
                        ui.label(styled(ui, part, fmt, quote));
                    }
                }
            }
        }
    });
}

/// `text` cut where it holds bare `https://` addresses: each part, and the address when the
/// part is one. As GitHub reads them, an address runs to the next space or `<`, without the
/// punctuation that ends a sentence after it (`.`, `,`, `:`, `;`, `!`, `?`, quotes) or a
/// closing bracket it did not open.
fn bare_links(text: &str) -> Vec<(&str, Option<&str>)> {
    const SCHEME: &str = "https://";
    let mut parts = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(SCHEME) {
        let after = rest.get(start..).unwrap_or_default();
        let mut end = after
            .find(|c: char| c.is_whitespace() || c == '<')
            .unwrap_or(after.len());
        loop {
            let url = after.get(..end).unwrap_or_default();
            let Some(last) = url.chars().last() else {
                break;
            };
            let unopened = last == ')' && url.matches('(').count() < url.matches(')').count();
            if ".,:;!?'\"*_".contains(last) || unopened {
                end = end.saturating_sub(last.len_utf8());
            } else {
                break;
            }
        }
        let url = after.get(..end).unwrap_or_default();
        if url.len() <= SCHEME.len() {
            // Only the scheme: text, and look on after it.
            let skip = start.saturating_add(SCHEME.len());
            parts.push((rest.get(..skip).unwrap_or_default(), None));
            rest = rest.get(skip..).unwrap_or_default();
            continue;
        }
        if start > 0 {
            parts.push((rest.get(..start).unwrap_or_default(), None));
        }
        parts.push((url, Some(url)));
        rest = after.get(end..).unwrap_or_default();
    }
    if !rest.is_empty() {
        parts.push((rest, None));
    }
    parts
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

#[cfg(test)]
mod tests {
    use super::bare_links;

    #[test]
    fn bare_addresses_are_cut_out_as_github_reads_them() {
        assert_eq!(
            bare_links("Fix by @someone in https://github.com/x/y/pull/58"),
            [
                ("Fix by @someone in ", None),
                (
                    "https://github.com/x/y/pull/58",
                    Some("https://github.com/x/y/pull/58")
                ),
            ]
        );
        // The full stop, a closing bracket it did not open, and the text after stay text.
        assert_eq!(
            bare_links("(see https://a.example/b_(c).) and https://d.example."),
            [
                ("(see ", None),
                ("https://a.example/b_(c)", Some("https://a.example/b_(c)")),
                (".) and ", None),
                ("https://d.example", Some("https://d.example")),
                (".", None),
            ]
        );
        // No address, or a scheme with nothing after it: all text.
        assert_eq!(bare_links("no link"), [("no link", None)]);
        assert_eq!(bare_links("https:// x"), [("https://", None), (" x", None)]);
        // Plain http is not linked.
        assert_eq!(bare_links("http://a.example"), [("http://a.example", None)]);
    }
}
