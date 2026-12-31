//! `render`: lay out one or more tracks and write them as SVG (one endless page) or PDF
//! (on pages, with the song's page setup).

use std::path::Path;

use clap::ValueEnum;
use gscore_layout::{
    EmptyStaves, Fonts, LayoutOptions, MusicFontChoice, NoteSpacing, PNG_DPI, PdfFonts, Theme,
    layout_tracks, page_to_png, to_pdf, to_svg_with_music,
};
use gscore_model::TrackIndex;

use crate::CliError;

/// A color theme, as given on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum ThemeArg {
    /// Dark ink on white paper
    Light,
    /// Light ink on a dark background
    Dark,
}

impl ThemeArg {
    fn theme(self) -> &'static Theme {
        match self {
            ThemeArg::Light => &Theme::LIGHT,
            ThemeArg::Dark => &Theme::DARK,
        }
    }
}

/// The music font, as given on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum MusicFontArg {
    /// Steinberg's engraved reference font
    Bravura,
    /// Steinberg's handwritten jazz font
    Petaluma,
    /// MuseScore's engraved font
    Leland,
}

impl MusicFontArg {
    fn choice(self) -> MusicFontChoice {
        match self {
            MusicFontArg::Bravura => MusicFontChoice::Bravura,
            MusicFontArg::Petaluma => MusicFontChoice::Petaluma,
            MusicFontArg::Leland => MusicFontChoice::Leland,
        }
    }
}

/// How much room the notes get, as given on the command line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum NoteSpacingArg {
    ExtremelyDense,
    VeryDense,
    Dense,
    SlightlyDense,
    Normal,
    Wide,
    VeryWide,
}

impl NoteSpacingArg {
    fn choice(self) -> NoteSpacing {
        match self {
            NoteSpacingArg::ExtremelyDense => NoteSpacing::ExtremelyDense,
            NoteSpacingArg::VeryDense => NoteSpacing::VeryDense,
            NoteSpacingArg::Dense => NoteSpacing::Dense,
            NoteSpacingArg::SlightlyDense => NoteSpacing::SlightlyDense,
            NoteSpacingArg::Normal => NoteSpacing::Normal,
            NoteSpacingArg::Wide => NoteSpacing::Wide,
            NoteSpacingArg::VeryWide => NoteSpacing::VeryWide,
        }
    }
}

/// How the score's staves are written.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Staves {
    /// With several tracks, a track is left out of a line where it has no note.
    pub(crate) hide_empty: bool,
    /// A run of bars where every track rests is one multi-bar rest.
    pub(crate) multi_bar_rests: bool,
    pub(crate) note_spacing: NoteSpacingArg,
}

/// Where and how a rendered score goes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Output<'a> {
    pub(crate) path: &'a Path,
    /// The page an image shows (1-based).
    pub(crate) page: Option<usize>,
    /// Dots per inch of a PNG image; `None` uses [`PNG_DPI`].
    pub(crate) dpi: Option<u16>,
    /// Whether a PNG image has no paper behind the drawing.
    pub(crate) transparent: bool,
}

/// Reads `input`, lays out `tracks` (1-based; every track with `all`, track 1 when none is
/// given) and writes them to `output`, as SVG, PDF or PNG (one page) by the extension.
pub(crate) fn run(
    input: &Path,
    output: Output<'_>,
    tracks: &[usize],
    all: bool,
    staves: Staves,
    theme: ThemeArg,
    music: MusicFontArg,
) -> Result<String, CliError> {
    let Output {
        path: output,
        page,
        dpi,
        transparent,
    } = output;
    // Only ever write an .svg, a .pdf or a .png, so a typo cannot overwrite the song itself.
    let extension = output
        .extension()
        .map(|ext| ext.to_string_lossy().to_ascii_lowercase());
    let (pdf, png) = match extension.as_deref() {
        Some("svg") => (false, false),
        Some("pdf") => (true, false),
        Some("png") => (false, true),
        _ => {
            return Err(CliError::Usage(format!(
                "{} must end in .svg, .pdf or .png\n",
                output.display()
            )));
        }
    };
    let mut imported = crate::input::read_song(input)?;
    // The marks moved by hand and the arranged lines are kept in its notes.
    imported.song = gscore_sound_state::state::with_state_applied(imported.song);
    let numbers: Vec<usize> = if all {
        (1..=imported.song.tracks().len()).collect()
    } else if tracks.is_empty() {
        vec![1]
    } else {
        tracks.to_vec()
    };
    let mut indices = Vec::with_capacity(numbers.len());
    for &number in &numbers {
        let Some(index) = number.checked_sub(1).map(TrackIndex::new) else {
            return Err(CliError::Usage("tracks count from 1\n".to_owned()));
        };
        if indices.contains(&index) {
            return Err(CliError::Usage(format!("track {number} is given twice\n")));
        }
        indices.push(index);
    }
    let first = *indices
        .first()
        .ok_or_else(|| CliError::Failed(format!("{}: the song has no tracks", input.display())))?;
    let music = music.choice();
    let fonts = Fonts::with_music(music).map_err(|e| CliError::Failed(e.to_string()))?;
    if page.is_some() && !png {
        return Err(CliError::Usage("--page is for a .png\n".to_owned()));
    }
    if dpi.is_some() && !png {
        return Err(CliError::Usage("--dpi is for a .png\n".to_owned()));
    }
    if transparent && !png {
        return Err(CliError::Usage("--transparent is for a .png\n".to_owned()));
    }
    let options = if pdf || png {
        LayoutOptions::default()
            .with_page_setup(&imported.song.page_setup())
            .on_pages()
    } else {
        LayoutOptions::default()
    };
    let options = LayoutOptions {
        empty_staves: if staves.hide_empty {
            EmptyStaves::Hidden
        } else {
            EmptyStaves::Shown
        },
        multi_bar_rests: staves.multi_bar_rests,
        note_spacing: staves.note_spacing.choice(),
        ..options
    }
    .with_timers(gscore_play::timers(&imported.song));
    let layout = layout_tracks(&imported.song, &indices, first, &options, &fonts)
        .map_err(|e| CliError::Failed(format!("{}: {e}", input.display())))?;
    let bytes = if pdf {
        to_pdf(
            &layout,
            theme.theme(),
            options.staff_space_mm,
            &PdfFonts::with_music(music),
            imported.song.title(),
        )
        .map_err(|e| CliError::Failed(format!("{}: {e}", input.display())))?
    } else if png {
        let page = page.unwrap_or(1);
        let index = page
            .checked_sub(1)
            .filter(|page| *page < layout.pages.len());
        let Some(index) = index else {
            return Err(CliError::Usage(format!(
                "there is no page {page}; the score has {}\n",
                layout.pages.len()
            )));
        };
        let dpi = dpi.map_or(PNG_DPI, f32::from);
        page_to_png(
            &layout,
            index,
            theme.theme(),
            options.staff_space_mm,
            dpi,
            transparent,
            &PdfFonts::with_music(music),
        )
        .map_err(|e| CliError::Failed(format!("{}: {e}", input.display())))?
    } else {
        to_svg_with_music(&layout, theme.theme(), options.staff_space_mm, music).into_bytes()
    };
    std::fs::write(output, bytes)
        .map_err(|e| CliError::Failed(format!("cannot write {}: {e}", output.display())))?;
    let what = match numbers.as_slice() {
        [number] => format!("track {number}"),
        _ if all => "all tracks".to_owned(),
        _ => format!(
            "tracks {}",
            numbers
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(", ")
        ),
    };
    Ok(format!(
        "Rendered {what} of {} to {}.\n",
        input.display(),
        output.display()
    ))
}
