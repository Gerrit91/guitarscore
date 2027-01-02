//! Guitar Pro reading and writing: lyric.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::io::*;

pub(crate) trait SongLyricOps {
    fn read_lyrics(&self, data: &[u8], seek: &mut usize) -> GpResult<Lyrics>;
    fn write_lyrics(&self, data: &mut Vec<u8>) -> GpResult<()>;
}

/// A lyric line as it is kept: spaces and line breaks around it say nothing (a tab does: it
/// leaves a beat without a syllable).
pub(crate) fn lyric_text(text: &str) -> String {
    text.trim_matches([' ', '\r', '\n']).to_owned()
}

impl SongLyricOps for Song {
    /// Read lyrics.
    ///
    /// First, read an `i32` that points to the track lyrics are bound to. Then it is followed by 5 lyric lines. Each one consists of
    /// number of starting measure encoded in`i32` and`int-size-string` holding text of the lyric line.
    fn read_lyrics(&self, data: &[u8], seek: &mut usize) -> GpResult<Lyrics> {
        // GuitarScore fix: the file counts tracks from 1, and the words went to the track
        // after theirs. 0 (or -1) names none; they stay on the first track then.
        let track = read_int(data, seek)?.saturating_sub(1).max(0);
        let mut lyrics = Lyrics {
            track_choice: u8::try_from(track).unwrap_or(u8::MAX),
            ..Default::default()
        };
        for i in 0..5u8 {
            let starting_measure = u16::try_from(read_int(data, seek)?.max(0)).unwrap_or(u16::MAX);
            lyrics.lines.push((
                i,
                starting_measure,
                lyric_text(&read_int_size_string(data, seek)?),
            ));
        }
        Ok(lyrics)
    }
    fn write_lyrics(&self, data: &mut Vec<u8>) -> GpResult<()> {
        // Counted from 1; 0 without words.
        let words = self
            .lyrics
            .lines
            .iter()
            .any(|(_, _, text)| !text.is_empty());
        let track = i32::from(self.lyrics.track_choice).saturating_add(1);
        write_i32(data, if words { track } else { 0 });
        // GuitarScore fix: always write the 5 lines the format has; songs read from GP6/GP7
        // have none, and indexing them panicked. Missing lines start at measure 1, empty.
        for i in 0..5 {
            let (measure, text) = self
                .lyrics
                .lines
                .get(i)
                .map_or((1, ""), |(_, measure, text)| (*measure, text.as_str()));
            write_i32(data, measure.to_i32_gp("lyrics line measure")?);
            write_int_size_string(data, text);
        }
        Ok(())
    }
}

// GuitarScore regression test (see docs/guitarpro.md).
#[cfg(test)]
mod tests {
    use crate::io::Song;

    #[test]
    fn songs_without_lyric_lines_can_be_written_as_gp5() {
        // Songs read from GP6/GP7 have no lyric lines; the GP5 writer used to panic.
        let mut song = Song::default();
        song.tracks.push(Default::default());
        song.measure_headers.push(Default::default());
        song.tracks[0].measures.push(Default::default());
        assert!(song.lyrics.lines.is_empty());
        let bytes = song.write((5, 1, 0), None).expect("written");
        let mut reread = Song::default();
        reread.read_gp5(&bytes).expect("read back");
        assert_eq!(reread.lyrics.lines.len(), 5);
    }
}
