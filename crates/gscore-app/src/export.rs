//! The formats the File › Export menu offers: a printed score (PDF, PNG, SVG), a Standard
//! MIDI File, MusicXML for other notation programs, the song rendered to audio (WAV, FLAC,
//! MP3, Ogg Vorbis, M4A), and the Guitar Pro formats an existing song can be converted to.

use gscore_audio::AudioFileFormat;
use gscore_session::FileFormat;

/// One entry of the Export menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    /// The score as the page view shows it, on pages.
    Pdf,
    /// The same pages as images, one file per page.
    Png,
    /// The same pages as SVG images, one file per page.
    Svg,
    /// A Standard MIDI File of every track.
    Midi,
    /// The score as MusicXML, for other notation programs.
    MusicXml,
    /// The string tracks as ASCII tablature, as `gscore-cli dump` prints them.
    Ascii,
    /// The song rendered to audio, in one of the audio file formats.
    Audio(AudioFileFormat),
    /// The selected bars alone, as one PNG image.
    Selection,
    /// Guitar Pro 7+.
    Gp,
    /// Guitar Pro 6 (`.gpx`).
    Gpx,
    /// Guitar Pro 5.
    Gp5,
    /// Guitar Pro 4.
    Gp4,
    /// Guitar Pro 3.
    Gp3,
}

impl ExportFormat {
    /// Every entry, in menu order (the audio formats form a submenu where the first is).
    pub(crate) const ALL: [ExportFormat; 17] = [
        ExportFormat::Pdf,
        ExportFormat::Png,
        ExportFormat::Svg,
        ExportFormat::Selection,
        ExportFormat::Midi,
        ExportFormat::MusicXml,
        ExportFormat::Ascii,
        ExportFormat::Audio(AudioFileFormat::Wav),
        ExportFormat::Audio(AudioFileFormat::Flac),
        ExportFormat::Audio(AudioFileFormat::Mp3),
        ExportFormat::Audio(AudioFileFormat::Ogg),
        ExportFormat::Audio(AudioFileFormat::M4a),
        ExportFormat::Gp,
        ExportFormat::Gpx,
        ExportFormat::Gp5,
        ExportFormat::Gp4,
        ExportFormat::Gp3,
    ];

    /// Whether this build can export it: the browser build has no audio export yet (the
    /// SoundFont and the engine live in the audio worklet, and an offline render would
    /// hold the page).
    pub(crate) fn available(self) -> bool {
        !(cfg!(target_arch = "wasm32") && matches!(self, ExportFormat::Audio(_)))
    }

    /// What the menu and the dialog title call it.
    pub(crate) fn label(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "PDF",
            ExportFormat::Png => "Images (PNG)",
            ExportFormat::Svg => "Images (SVG)",
            ExportFormat::Selection => "Selected bars (PNG)",
            ExportFormat::Midi => "MIDI (.mid)",
            ExportFormat::MusicXml => "MusicXML (.musicxml)",
            ExportFormat::Ascii => "ASCII tab (.txt)",
            ExportFormat::Audio(AudioFileFormat::Wav) => "Audio (WAV)",
            ExportFormat::Audio(AudioFileFormat::Flac) => "Audio (FLAC, lossless)",
            ExportFormat::Audio(AudioFileFormat::Mp3) => "Audio (MP3)",
            ExportFormat::Audio(AudioFileFormat::Ogg) => "Audio (Ogg Vorbis)",
            ExportFormat::Audio(AudioFileFormat::M4a) => "Audio (M4A, AAC)",
            ExportFormat::Gp => "Guitar Pro 7 (.gp)",
            ExportFormat::Gpx => "Guitar Pro 6 (.gpx)",
            ExportFormat::Gp5 => "Guitar Pro 5 (.gp5)",
            ExportFormat::Gp4 => "Guitar Pro 4 (.gp4)",
            ExportFormat::Gp3 => "Guitar Pro 3 (.gp3)",
        }
    }

    /// What a submenu entry calls it: an audio format without the "Audio" its menu says.
    pub(crate) fn short_label(self) -> &'static str {
        match self {
            ExportFormat::Audio(AudioFileFormat::Wav) => "WAV",
            ExportFormat::Audio(AudioFileFormat::Flac) => "FLAC (lossless)",
            ExportFormat::Audio(AudioFileFormat::Mp3) => "MP3",
            ExportFormat::Audio(AudioFileFormat::Ogg) => "Ogg Vorbis",
            ExportFormat::Audio(AudioFileFormat::M4a) => "M4A (AAC)",
            other => other.label(),
        }
    }

    /// The file name extension (without the dot).
    pub(crate) fn extension(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "pdf",
            ExportFormat::Png | ExportFormat::Selection => "png",
            ExportFormat::Svg => "svg",
            ExportFormat::Midi => "mid",
            ExportFormat::MusicXml => "musicxml",
            ExportFormat::Ascii => "txt",
            ExportFormat::Audio(audio) => audio.extension(),
            ExportFormat::Gp => "gp",
            ExportFormat::Gpx => "gpx",
            ExportFormat::Gp5 => "gp5",
            ExportFormat::Gp4 => "gp4",
            ExportFormat::Gp3 => "gp3",
        }
    }

    /// The Guitar Pro format, for the score formats.
    pub(crate) fn score_format(self) -> Option<FileFormat> {
        match self {
            ExportFormat::Pdf
            | ExportFormat::Png
            | ExportFormat::Svg
            | ExportFormat::Selection
            | ExportFormat::Midi
            | ExportFormat::MusicXml
            | ExportFormat::Ascii
            | ExportFormat::Audio(_) => None,
            ExportFormat::Gp => Some(FileFormat::Gp),
            ExportFormat::Gpx => Some(FileFormat::Gpx),
            ExportFormat::Gp5 => Some(FileFormat::Gp5),
            ExportFormat::Gp4 => Some(FileFormat::Gp4),
            ExportFormat::Gp3 => Some(FileFormat::Gp3),
        }
    }

    /// Whether the format is an older Guitar Pro version that cannot hold everything the
    /// song may use, so the user is warned before choosing it.
    pub(crate) fn loses_details(self) -> Option<&'static str> {
        match self {
            ExportFormat::Pdf
            | ExportFormat::Png
            | ExportFormat::Svg
            | ExportFormat::Selection
            | ExportFormat::Midi
            | ExportFormat::MusicXml
            | ExportFormat::Ascii
            | ExportFormat::Audio(_)
            | ExportFormat::Gp
            | ExportFormat::Gpx => None,
            ExportFormat::Gp5 | ExportFormat::Gp4 | ExportFormat::Gp3 => Some(
                "An older Guitar Pro version holds less than the song may use. The export \
                 says how many details it could not keep.",
            ),
        }
    }
}

/// `path` with `format`'s extension: kept when it already has it (any case), added
/// otherwise.
pub(crate) fn with_extension(path: std::path::PathBuf, format: ExportFormat) -> std::path::PathBuf {
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(format.extension()))
    {
        path
    } else {
        path.with_extension(format.extension())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_path_gets_its_extension_once() {
        use std::path::PathBuf;
        let pdf = |name: &str| with_extension(PathBuf::from(name), ExportFormat::Pdf);
        assert_eq!(pdf("song"), PathBuf::from("song.pdf"));
        assert_eq!(pdf("song.PDF"), PathBuf::from("song.PDF"));
        assert_eq!(pdf("song.gp"), PathBuf::from("song.pdf"));
    }

    #[test]
    fn every_export_has_a_unique_extension_and_the_score_formats_map_to_their_file_format() {
        let mut seen = Vec::new();
        for format in ExportFormat::ALL {
            // The selected bars are an image as the pages are.
            let image = format == ExportFormat::Selection;
            assert_eq!(seen.contains(&format.extension()), image, "{format:?}");
            seen.push(format.extension());
            assert_eq!(
                format.score_format().is_some(),
                !matches!(
                    format,
                    ExportFormat::Pdf
                        | ExportFormat::Png
                        | ExportFormat::Svg
                        | ExportFormat::Selection
                        | ExportFormat::Midi
                        | ExportFormat::MusicXml
                        | ExportFormat::Ascii
                        | ExportFormat::Audio(_)
                )
            );
        }
    }
}
