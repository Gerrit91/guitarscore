//! The lines of the header and footer in the settings window's Page layout tab: each with its
//! switch, its text, where it stands, its size and bold. The score and the preview follow
//! while a text is typed.

use egui::{RichText, Ui, vec2};
use gscore_edit::Command;
use gscore_model::{PAGE_LINE_SIZES, PageAlign, PageLine, PageLineKind, Song};

use super::icons::{self, Icon};
use super::style;

/// The lines as they stand on the page, with their names. The page number's stands for every
/// page's.
const LINES: [(PageLineKind, &str); 11] = [
    (PageLineKind::Title, "Title"),
    (PageLineKind::Subtitle, "Subtitle"),
    (PageLineKind::Artist, "Artist"),
    (PageLineKind::Album, "Album"),
    (PageLineKind::Words, "Words"),
    (PageLineKind::Music, "Music"),
    (PageLineKind::WordsAndMusic, "Words & music"),
    (PageLineKind::TabAuthor, "Tab author"),
    (PageLineKind::RunningHeader, "Later pages"),
    (PageLineKind::Copyright, "Copyright"),
    (PageLineKind::PageNumber, "Page number"),
];

/// Width of a line's name with its switch, and of its text.
const NAME: f32 = 136.0;
const TEXT: f32 = 150.0;

/// What a line's text can name, for its tooltip.
const NAMES: &str = "Names between percent signs are filled in: %TITLE%, %SUBTITLE%, %ARTIST%, \
                     %ALBUM%, %WORDS%, %MUSIC%, %COPYRIGHT%, %TABBER%, %PAGE% and %PAGES%. \
                     Leave it empty for Guitar Pro's own text.";

/// One line being edited.
#[derive(Debug, Clone)]
struct Draft {
    kind: PageLineKind,
    name: &'static str,
    line: PageLine,
    /// The song's when it was last looked at.
    base: PageLine,
    /// The text as typed, spaces at its end included.
    typed: String,
}

/// The lines being edited; empty without a song.
#[derive(Debug, Clone, Default)]
pub(super) struct PageLines {
    lines: Vec<Draft>,
}

impl PageLines {
    /// Takes the song's lines where they changed: by an edit here, or by undo.
    pub(super) fn sync(&mut self, song: Option<&Song>) {
        let Some(song) = song else {
            self.lines.clear();
            return;
        };
        if self.lines.is_empty() {
            let drafts = LINES.into_iter().map(|(kind, name)| {
                let line = song.page_line(kind);
                Draft {
                    kind,
                    name,
                    typed: line.text_as_gp7().unwrap_or_default(),
                    base: line.clone(),
                    line,
                }
            });
            self.lines = drafts.collect();
            return;
        }
        for draft in &mut self.lines {
            let current = song.page_line(draft.kind);
            if current != draft.base {
                let text = current.text_as_gp7().unwrap_or_default();
                if draft.typed.trim() != text {
                    draft.typed = text;
                }
                draft.line = current.clone();
                draft.base = current;
            }
        }
    }

    /// The commands for the lines that changed.
    pub(super) fn commands(&self) -> Vec<Command> {
        let changed = self.lines.iter().filter(|draft| draft.line != draft.base);
        let commands = changed.map(|draft| Command::SetPageLine {
            kind: draft.kind,
            line: draft.line.clone(),
        });
        commands.collect()
    }

    /// Every line as Guitar Pro has it.
    pub(super) fn reset(&mut self) {
        for draft in &mut self.lines {
            draft.typed.clear();
            draft.line = PageLine {
                text: None,
                align: None,
                size: None,
                bold: None,
                shown: !matches!(
                    draft.kind,
                    PageLineKind::TabAuthor | PageLineKind::RunningHeader
                ),
            };
        }
    }

    /// The rows.
    pub(super) fn show(&mut self, ui: &mut Ui) {
        if self.lines.is_empty() {
            return;
        }
        ui.label(RichText::new("Header and footer").strong());
        for draft in &mut self.lines {
            row(ui, draft);
        }
    }
}

fn row(ui: &mut Ui, draft: &mut Draft) {
    let Draft {
        kind,
        name,
        line,
        typed,
        ..
    } = draft;
    let label = |ui: &Ui, response: &egui::Response, what: &str| {
        let label = format!("{name}: {what}");
        ui.ctx()
            .accesskit_node_builder(response.id, |node| node.set_label(label));
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let height = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(
            vec2(NAME, height),
            egui::Layout::left_to_right(egui::Align::Center),
            |ui| {
                ui.set_min_width(NAME);
                ui.add(style::switch(&mut line.shown, *name))
                    .on_hover_text(match kind {
                        PageLineKind::RunningHeader => "Atop the pages after the first",
                        PageLineKind::WordsAndMusic => {
                            "In place of the two lines above, when one person wrote both"
                        }
                        PageLineKind::Copyright => "At the bottom of the first page",
                        PageLineKind::PageNumber => "At the bottom of every page",
                        _ => "At the top of the first page",
                    });
            },
        );
        ui.add_enabled_ui(line.shown, |ui| {
            let two = *kind == PageLineKind::Copyright;
            let field = if two {
                egui::TextEdit::multiline(typed).desired_rows(2)
            } else {
                egui::TextEdit::singleline(typed)
            };
            let text = ui
                .add(field.desired_width(TEXT).hint_text(kind.usual_text()))
                .on_hover_text(NAMES);
            label(ui, &text, "text");
            if text.changed() {
                if two && typed.lines().count() > 2 {
                    // Two lines are all Guitar Pro has.
                    *typed = typed.lines().take(2).collect::<Vec<_>>().join("\n");
                }
                let own = typed.trim();
                line.text = (!own.is_empty() && own != kind.usual_text()).then(|| own.to_owned());
            }
            let align = line.align.unwrap_or(kind.usual_align());
            for (place, icon, what) in [
                (PageAlign::Left, Icon::AlignLeft, "left"),
                (PageAlign::Center, Icon::AlignCenter, "centered"),
                (PageAlign::Right, Icon::AlignRight, "right"),
            ] {
                let name = format!("{name}: {what}");
                let chosen = align == place;
                if icons::boxed_button(ui, icon, &name, what, chosen).clicked() {
                    line.align = (place != kind.usual_align()).then_some(place);
                }
            }
            let (low, high) = PAGE_LINE_SIZES;
            let mut size = f32::from(line.size.unwrap_or(kind.usual_size())) / 10.0;
            let field = egui::DragValue::new(&mut size)
                .range((f32::from(low) / 10.0)..=(f32::from(high) / 10.0))
                .speed(0.1)
                .max_decimals(1)
                .suffix(" pt");
            let response = ui.add_sized(vec2(54.0, height), field);
            label(ui, &response, "size");
            if response.changed() {
                line.size = PageLine::size_from(&format!("{size:.1}"))
                    .filter(|size| *size != kind.usual_size());
            }
            let bold = line.bold.unwrap_or(kind.usual_bold());
            let button = style::choice_button(bold, "B", style::tokens(ui));
            let button = ui.add(button).on_hover_text("Bold");
            label(ui, &button, "bold");
            if button.clicked() {
                line.bold = (bold == kind.usual_bold()).then_some(!bold);
            }
        });
    });
}
