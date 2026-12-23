//! Pages on sheets of paper: one page to a sheet, or two or four made smaller to share one.
//! The PDF for printing and the print window's preview are both drawn from this.

use crate::draw::{Point, Rect};

/// How many pages one side of a sheet holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PagesPerSheet {
    /// Each page has its own side.
    #[default]
    One,
    /// Two pages, on the paper turned a quarter.
    Two,
    /// Four pages, in two rows of two.
    Four,
}

impl PagesPerSheet {
    /// Every choice, for menus.
    pub const ALL: [PagesPerSheet; 3] =
        [PagesPerSheet::One, PagesPerSheet::Two, PagesPerSheet::Four];

    /// The number of pages.
    pub fn count(self) -> usize {
        match self {
            PagesPerSheet::One => 1,
            PagesPerSheet::Two => 2,
            PagesPerSheet::Four => 4,
        }
    }
}

/// Where one page of a layout lies on a sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SheetPage {
    /// The page's index in [`crate::Layout::pages`].
    pub page: usize,
    /// Its top-left corner on the sheet, in staff spaces.
    pub origin: Point,
    /// How large it is drawn (1: its own size).
    pub scale: f32,
}

/// One printed side: its size in staff spaces, and the pages on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Sheet {
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
    /// The pages, in reading order.
    pub pages: Vec<SheetPage>,
}

/// `chosen` of `pages` (a layout's pages; cut to those there are) on sheets of the pages'
/// own paper, `per_sheet` on each side. Two pages stand side by side on the paper turned
/// sideways (pages wider than high lie one above the other on the upright paper), so they
/// are as large as they can be.
pub fn sheets(
    pages: &[Rect],
    chosen: std::ops::Range<usize>,
    per_sheet: PagesPerSheet,
) -> Vec<Sheet> {
    let chosen: Vec<(usize, Rect)> = pages
        .iter()
        .copied()
        .enumerate()
        .skip(chosen.start)
        .take(chosen.len())
        .collect();
    chosen
        .chunks(per_sheet.count())
        .filter_map(|group| {
            let (_, first) = group.first()?;
            let wide = first.width > first.height;
            let (columns, rows) = match per_sheet {
                PagesPerSheet::One => (1_u8, 1_u8),
                PagesPerSheet::Two if wide => (1, 2),
                PagesPerSheet::Two => (2, 1),
                PagesPerSheet::Four => (2, 2),
            };
            let (width, height) = if per_sheet == PagesPerSheet::Two {
                (first.height, first.width)
            } else {
                (first.width, first.height)
            };
            let (across, down) = (width / f32::from(columns), height / f32::from(rows));
            let cells = (0..rows).flat_map(|row| (0..columns).map(move |column| (column, row)));
            let pages = group
                .iter()
                .zip(cells)
                .map(|((page, rect), (column, row))| {
                    let scale = (across / rect.width).min(down / rect.height).min(1.0);
                    SheetPage {
                        page: *page,
                        origin: Point::new(
                            f32::from(column) * across + (across - rect.width * scale) / 2.0,
                            f32::from(row) * down + (down - rect.height * scale) / 2.0,
                        ),
                        scale,
                    }
                })
                .collect();
            Some(Sheet {
                width,
                height,
                pages,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::*;

    fn pages(count: usize, width: f32, height: f32) -> Vec<Rect> {
        (0..count)
            .map(|index| Rect {
                origin: Point::new(0.0, index as f32 * (height + 4.0)),
                width,
                height,
            })
            .collect()
    }

    #[test]
    fn one_page_to_a_sheet_keeps_its_size() {
        let sheets = sheets(&pages(5, 140.0, 198.0), 1..3, PagesPerSheet::One);
        assert_eq!(sheets.len(), 2);
        assert_eq!((sheets[0].width, sheets[0].height), (140.0, 198.0));
        assert_eq!(
            sheets[1].pages,
            [SheetPage {
                page: 2,
                origin: Point::new(0.0, 0.0),
                scale: 1.0
            }]
        );
    }

    #[test]
    fn two_upright_pages_stand_side_by_side_on_the_turned_paper() {
        // A4: two pages fill the turned sheet at 1 / √2.
        let sheets = sheets(&pages(3, 210.0, 297.0), 0..3, PagesPerSheet::Two);
        assert_eq!(sheets.len(), 2, "the last sheet is half empty");
        assert_eq!((sheets[0].width, sheets[0].height), (297.0, 210.0));
        let [left, right] = sheets[0].pages.as_slice() else {
            panic!("two pages");
        };
        assert!((left.scale - 0.707).abs() < 0.001);
        assert!(left.origin.x.abs() < 0.1 && (right.origin.x - 148.5).abs() < 0.1);
        assert_eq!(sheets[1].pages.len(), 1);
    }

    #[test]
    fn pages_never_overlap_or_leave_the_sheet() {
        for (width, height) in [
            (210.0, 297.0),
            (297.0, 210.0),
            (216.0, 279.0),
            (200.0, 200.0),
        ] {
            for per_sheet in PagesPerSheet::ALL {
                for sheet in sheets(&pages(7, width, height), 0..7, per_sheet) {
                    let boxes: Vec<[f32; 4]> = sheet
                        .pages
                        .iter()
                        .map(|page| {
                            let (x, y) = (page.origin.x, page.origin.y);
                            [x, y, x + width * page.scale, y + height * page.scale]
                        })
                        .collect();
                    for (index, a) in boxes.iter().enumerate() {
                        assert!(a[0] > -0.01 && a[1] > -0.01);
                        assert!(a[2] < sheet.width + 0.01 && a[3] < sheet.height + 0.01);
                        for b in &boxes[index + 1..] {
                            let apart = a[2] <= b[0] + 0.01 || a[3] <= b[1] + 0.01;
                            assert!(apart, "{per_sheet:?}: {a:?} {b:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn pages_that_are_not_there_give_no_sheet() {
        assert!(sheets(&pages(2, 1.0, 2.0), 2..5, PagesPerSheet::Four).is_empty());
        assert!(sheets(&[], 0..1, PagesPerSheet::One).is_empty());
    }
}
