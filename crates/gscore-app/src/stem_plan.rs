//! What a stem export writes: which tracks and mixer buses get a file, the files' names and
//! format, and how much of the mix is in them.

use gscore_audio::{StemName, WavDepth, WavFormat, distinct_file_names};

/// What one file of the export holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StemSource {
    /// A track of the song, by its index.
    Track(usize),
    /// What a mixer bus gives back, by its place in [`gscore_audio::BUS_STEM_NAMES`].
    Bus(usize),
}

/// One file of the export.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StemFile {
    pub(crate) source: StemSource,
    /// Its name, without ".wav"; no two files of a plan share one.
    pub(crate) name: String,
    pub(crate) mono: bool,
}

/// A whole stem export.
// Read by the writer only, which the browser build does not have.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct StemPlan {
    pub(crate) files: Vec<StemFile>,
    pub(crate) sample_rate: u32,
    pub(crate) depth: WavDepth,
    /// Whether each track's file has its share of the buses in it. The buses then have no
    /// files of their own: their sound would be there twice.
    pub(crate) wet: bool,
    /// Whether the mixer's volume and pan (and their automation) are in the files.
    pub(crate) mixer: bool,
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
impl StemPlan {
    /// The tracks that get a file, in the plan's order.
    pub(crate) fn tracks(&self) -> Vec<(usize, &StemFile)> {
        self.files
            .iter()
            .filter_map(|file| match file.source {
                StemSource::Track(track) => Some((track, file)),
                StemSource::Bus(_) => None,
            })
            .collect()
    }

    /// The buses that get a file; none in a wet export.
    pub(crate) fn buses(&self) -> Vec<(usize, &StemFile)> {
        self.files
            .iter()
            .filter_map(|file| match file.source {
                StemSource::Bus(bus) if !self.wet => Some((bus, file)),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn format(&self, file: &StemFile) -> WavFormat {
        WavFormat {
            depth: self.depth,
            mono: file.mono,
        }
    }

    /// The volume and pan a track is rendered with instead of its own, if any. One channel
    /// has no place to the left or right: a mono track is taken from the middle, or one
    /// panned to a side would come out quieter.
    pub(crate) fn faders(&self, mono: bool) -> (Option<u8>, Option<u8>) {
        /// The fader at 0 dB.
        const FULL: u8 = 127;
        const MIDDLE: u8 = 64;
        (
            (!self.mixer).then_some(FULL),
            (!self.mixer || mono).then_some(MIDDLE),
        )
    }
}

/// The names of files made by `pattern`, except where the user typed one (`typed`): fit for a
/// file system, no two alike. `files` are each file's track or bus name and its number.
pub(crate) fn file_names(
    song: &str,
    pattern: &str,
    files: &[(String, usize)],
    typed: &[Option<String>],
) -> Vec<String> {
    let names: Vec<String> = files
        .iter()
        .enumerate()
        .map(|(index, (track, number))| {
            let own = typed.get(index).and_then(Option::as_ref);
            own.filter(|own| !own.trim().is_empty())
                .cloned()
                .unwrap_or_else(|| {
                    StemName {
                        song,
                        track,
                        number: *number,
                    }
                    .with(pattern)
                })
        })
        .collect();
    distinct_file_names(&names)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::*;

    #[test]
    fn a_typed_name_stands_and_an_emptied_one_follows_the_pattern_again() {
        let files = [("Guitar".to_owned(), 1), ("Bass".to_owned(), 2)];
        let names =
            |typed: &[Option<String>]| file_names("Song", "{number} {track}", &files, typed);
        assert_eq!(names(&[None, None]), ["01 Guitar", "02 Bass"]);
        assert_eq!(
            names(&[Some("DI".into()), Some("  ".into())]),
            ["DI", "02 Bass"]
        );
        assert_eq!(names(&[Some("x".into()), Some("X".into())]), ["x", "X (2)"]);
    }

    #[test]
    fn a_wet_export_has_no_files_of_the_buses() {
        let file = |source| StemFile {
            source,
            name: String::new(),
            mono: false,
        };
        let mut plan = StemPlan {
            files: vec![file(StemSource::Track(1)), file(StemSource::Bus(0))],
            sample_rate: 48_000,
            depth: WavDepth::Int24,
            wet: false,
            mixer: true,
        };
        assert_eq!((plan.tracks().len(), plan.buses().len()), (1, 1));
        assert_eq!(plan.faders(false), (None, None));
        assert_eq!(plan.faders(true), (None, Some(64)));
        plan.wet = true;
        plan.mixer = false;
        assert_eq!((plan.tracks().len(), plan.buses().len()), (1, 0));
        assert_eq!(plan.faders(false), (Some(127), Some(64)));
    }
}
