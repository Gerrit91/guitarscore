//! Drawing a changed bar's old and new ASCII tablature side by side (or stacked when the
//! pair is wider than the output width).

use gscore_model::{Song, TrackIndex};

use super::style::Paint;

/// Separator between the old and new tabs when they sit side by side.
const GUTTER: &str = "   | ";

/// Lines of one bar's ASCII tab, without a trailing newline. A track that is not a string
/// instrument (or a drawing error) becomes one short line so the bar is never dropped.
fn bar_tab(song: &Song, track: usize, bar: usize, width: usize) -> Vec<String> {
    match gscore_layout::ascii_tab::render_range(
        song,
        TrackIndex::new(track),
        bar,
        bar.saturating_add(1),
        width,
    ) {
        Ok(text) => {
            let lines: Vec<String> = text.lines().map(str::to_owned).collect();
            if lines.is_empty() {
                vec!["(no tablature)".to_owned()]
            } else {
                lines
            }
        }
        Err(error) => vec![format!("(cannot draw bar: {error})")],
    }
}

fn max_width(lines: &[String]) -> usize {
    lines
        .iter()
        .map(|line| line.chars().count())
        .max()
        .unwrap_or(0)
}

/// Appends the tab of a changed bar, indented by `indent`. `old` and `new` carry the song
/// side and its zero-based track and bar; an inserted or removed bar has only one side.
pub(crate) fn push_tab(
    out: &mut String,
    old: Option<(&Song, usize, usize)>,
    new: Option<(&Song, usize, usize)>,
    width: usize,
    indent: &str,
    paint: &Paint,
) {
    let old_lines = old.map(|(song, track, bar)| bar_tab(song, track, bar, width));
    let new_lines = new.map(|(song, track, bar)| bar_tab(song, track, bar, width));
    match (&old_lines, &new_lines) {
        (Some(old), Some(new)) => {
            let old_width = max_width(old);
            let new_width = max_width(new);
            let gutter_width = GUTTER.chars().count();
            let total = indent
                .chars()
                .count()
                .saturating_add(old_width)
                .saturating_add(gutter_width)
                .saturating_add(new_width);
            if total <= width {
                let header_old = pad("old", old_width);
                out.push_str(&format!(
                    "{indent}{}{}{}\n",
                    paint.red(&header_old),
                    GUTTER,
                    paint.green("new")
                ));
                let rows = old.len().max(new.len());
                for row in 0..rows {
                    let left = old.get(row).map_or("", String::as_str);
                    let right = new.get(row).map_or("", String::as_str);
                    let left = pad(left, old_width);
                    out.push_str(&format!(
                        "{indent}{}{}{}\n",
                        paint.red(&left),
                        GUTTER,
                        paint.green(right)
                    ));
                }
            } else {
                out.push_str(&format!("{indent}{}\n", paint.red("old:")));
                for line in old {
                    out.push_str(&format!("{indent}{}\n", paint.red(line)));
                }
                out.push_str(&format!("{indent}{}\n", paint.green("new:")));
                for line in new {
                    out.push_str(&format!("{indent}{}\n", paint.green(line)));
                }
            }
        }
        (Some(old), None) => {
            for line in old {
                out.push_str(&format!("{indent}{}\n", paint.red(line)));
            }
        }
        (None, Some(new)) => {
            for line in new {
                out.push_str(&format!("{indent}{}\n", paint.green(line)));
            }
        }
        (None, None) => {}
    }
}

fn pad(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_owned()
    } else {
        format!("{text}{}", " ".repeat(width.saturating_sub(len)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pad_fills_to_width_in_characters() {
        assert_eq!(pad("old", 5), "old  ");
        assert_eq!(pad("longer", 3), "longer");
        assert_eq!(pad("ä", 2), "ä ");
    }

    #[test]
    fn max_width_counts_characters() {
        assert_eq!(max_width(&["ab".to_owned(), "äöü".to_owned()]), 3);
    }

    #[test]
    fn narrow_width_stacks_old_above_new_and_wide_width_puts_them_side_by_side() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../testdata/basic/steel_guitar_dadgad.gp");
        let bytes = std::fs::read(&path).unwrap();
        let song = gscore_io::import_guitar_pro_from_bytes(&bytes)
            .unwrap()
            .song;
        let paint = Paint::new(false);
        let mut wide = String::new();
        push_tab(
            &mut wide,
            Some((&song, 0, 0)),
            Some((&song, 0, 0)),
            100,
            "    ",
            &paint,
        );
        assert!(wide.contains("old"), "{wide}");
        assert!(wide.contains("   | "), "{wide}");
        let mut narrow = String::new();
        push_tab(
            &mut narrow,
            Some((&song, 0, 0)),
            Some((&song, 0, 0)),
            40,
            "    ",
            &paint,
        );
        assert!(narrow.contains("    old:\n"), "{narrow}");
        assert!(narrow.contains("    new:\n"), "{narrow}");
        assert!(!narrow.contains("   | "), "{narrow}");
        assert!(narrow.find("old:").unwrap() < narrow.find("new:").unwrap());
    }
}
