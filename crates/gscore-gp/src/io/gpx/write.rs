//! Writing GP6 (`.gpx`) and GP7+ (`.gp`) containers.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use super::{
    BCFS_MAGIC, BCFZ_MAGIC, ENTRY_BLOCKS, ENTRY_FILE_SIZE, ENTRY_NAME_LENGTH, SECTOR_SIZE,
};
use crate::io::GpError;
use crate::io::error::GpResult;

/// Block indices that fit into one BCFS directory sector (after the entry's 0x94-byte
/// header).
pub(super) const MAX_BCFS_BLOCKS: usize = (SECTOR_SIZE - ENTRY_BLOCKS) / 4;

/// Bit-level writer (MSB-first within each byte, matching `BitStream` read order).
struct BitWriter {
    data: Vec<u8>,
    current: u8,
    /// Bits filled (0-7); bit 7 is written first.
    used: u8,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter {
            data: Vec::new(),
            current: 0,
            used: 0,
        }
    }

    fn write_bit(&mut self, bit: bool) {
        let shift = 7_u8.saturating_sub(self.used);
        self.current |= u8::from(bit) << shift;
        self.used = self.used.saturating_add(1);
        if self.used == 8 {
            self.data.push(self.current);
            self.current = 0;
            self.used = 0;
        }
    }

    /// Write `count` bits MSB-first (matches `read_bits`).
    fn write_bits_msb(&mut self, value: u32, count: u32) {
        for i in (0..count).rev() {
            self.write_bit((value >> i) & 1 == 1);
        }
    }

    /// Write `count` bits LSB-first (matches `read_bits_reversed`).
    fn write_bits_lsb(&mut self, value: u32, count: u32) {
        for i in 0..count {
            self.write_bit((value >> i) & 1 == 1);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.used > 0 {
            self.data.push(self.current);
        }
        self.data
    }
}

/// Encode `data` as a valid BCFZ container (store-only, no back-references): literal
/// blocks of up to 3 bytes, each a 0 flag, the size (2 bits LSB-first) and the bytes (8 bits
/// MSB-first).
pub(super) fn compress_bcfz(data: &[u8]) -> GpResult<Vec<u8>> {
    let length = i32::try_from(data.len())
        .map_err(|_| GpError::WriteError(format!("{} bytes do not fit a GPX file", data.len())))?;
    let mut bits = BitWriter::new();
    for block in data.chunks(3) {
        bits.write_bit(false); // literal flag
        bits.write_bits_lsb(u32::try_from(block.len()).unwrap_or(3), 2);
        for &byte in block {
            bits.write_bits_msb(u32::from(byte), 8);
        }
    }
    let compressed = bits.finish();

    let mut out = Vec::with_capacity(compressed.len().saturating_add(8));
    out.extend_from_slice(BCFZ_MAGIC);
    out.extend_from_slice(&length.to_le_bytes());
    out.extend(compressed);
    Ok(out)
}

/// Writes `bytes` into `disk` at `offset`; the caller sized `disk` to hold it.
fn put(disk: &mut [u8], offset: usize, bytes: &[u8]) -> GpResult<()> {
    offset
        .checked_add(bytes.len())
        .and_then(|end| disk.get_mut(offset..end))
        .map(|slot| slot.copy_from_slice(bytes))
        .ok_or_else(|| GpError::WriteError(format!("BCFS: no room at offset {offset}")))
}

/// Pack a single file into a BCFS virtual filesystem (uncompressed BCFZ input).
///
/// Layout (after the 4-byte "BCFS" magic, all in 0x1000-byte sectors):
///   sector 0: blank (header)
///   sector 1: file directory entry for `filename`
///   sectors 2+: file data
///
/// GuitarScore fix: the block index table must fit into the directory sector (at most
/// [`MAX_BCFS_BLOCKS`] blocks, about 4 MB); larger files are refused. Writing the extra
/// indices overwrote the start of the file data and produced an unreadable file.
pub(super) fn pack_bcfs(filename: &str, file_data: &[u8]) -> GpResult<Vec<u8>> {
    let file_size = file_data.len();
    let num_data_sectors = file_size.div_ceil(SECTOR_SIZE);
    if num_data_sectors > MAX_BCFS_BLOCKS {
        return Err(GpError::FormatError(format!(
            "{filename} is {file_size} bytes; a GPX container holds at most {} bytes",
            MAX_BCFS_BLOCKS.saturating_mul(SECTOR_SIZE)
        )));
    }
    // At most MAX_BCFS_BLOCKS + 2 sectors of 4 KiB: none of this can overflow.
    let disk_size = num_data_sectors
        .saturating_add(2)
        .saturating_mul(SECTOR_SIZE);
    let mut disk = vec![0u8; disk_size];

    // Sector 1: the directory entry: type 2, the name (null-terminated), size, blocks.
    let entry = SECTOR_SIZE;
    put(&mut disk, entry, &2i32.to_le_bytes())?;
    let name = filename.as_bytes();
    let name = name
        .get(..name.len().min(ENTRY_NAME_LENGTH))
        .unwrap_or_default();
    put(&mut disk, entry.saturating_add(4), name)?;
    let size = i32::try_from(file_size).unwrap_or(i32::MAX);
    put(
        &mut disk,
        entry.saturating_add(ENTRY_FILE_SIZE),
        &size.to_le_bytes(),
    )?;
    for i in 0..num_data_sectors {
        let index = i32::try_from(i.saturating_add(2)).unwrap_or(i32::MAX);
        let offset = entry
            .saturating_add(ENTRY_BLOCKS)
            .saturating_add(i.saturating_mul(4));
        put(&mut disk, offset, &index.to_le_bytes())?;
    }

    // Sectors 2+: file content
    for (i, chunk) in file_data.chunks(SECTOR_SIZE).enumerate() {
        put(
            &mut disk,
            i.saturating_add(2).saturating_mul(SECTOR_SIZE),
            chunk,
        )?;
    }

    let mut out = Vec::with_capacity(disk_size.saturating_add(4));
    out.extend_from_slice(BCFS_MAGIC);
    out.extend(disk);
    Ok(out)
}

/// Serialize a `Song` to GP6 (.gpx) bytes.
pub(crate) fn write_gpx_bytes(song: &crate::io::Song) -> GpResult<Vec<u8>> {
    use crate::io::gpif_export::SongGpifExportOps;
    let xml = song.write_gpif_xml()?;
    let bcfs = pack_bcfs("score.gpif", xml.as_bytes())?;
    compress_bcfz(&bcfs)
}

/// Serialize a `Song` to GP7+ (.gp) bytes (ZIP archive with `Content/score.gpif`).
pub(crate) fn write_gp_bytes(song: &crate::io::Song) -> GpResult<Vec<u8>> {
    use crate::io::gpif_export::SongGpifExportOps;
    use std::io::Write as _;
    use zip::write::SimpleFileOptions;

    let xml = gp7_gpif(&song.write_gpif_xml()?, song.gpif_audio_tracks.as_deref())?;
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    // Every entry dated 1980-01-01 (ZIP's earliest date), as Guitar Pro's own archives
    // carry no date either: the same song saves to the same bytes. With the clock's time,
    // two saves a moment apart differed whenever a 2-second step fell between them.
    let options = SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(zip::DateTime::default());
    // GuitarScore addition: the `Content/` folder entry, as Guitar Pro's own archives have.
    zip.add_directory("Content/", options)
        .map_err(|e| format!("Zip write error: {e}"))?;
    zip.start_file("Content/score.gpif", options)
        .map_err(|e| format!("Zip write error: {e}"))?;
    zip.write_all(xml.as_bytes())
        .map_err(|e| format!("Zip data write error: {e}"))?;
    // GuitarScore addition: which staves each track shows.
    zip.start_file(super::part_configuration::PART_CONFIGURATION, options)
        .map_err(|e| format!("Zip write error: {e}"))?;
    zip.write_all(&super::part_configuration::write(&song.tracks))
        .map_err(|e| format!("Zip data write error: {e}"))?;
    // GuitarScore addition: which tracks are shown when all are shown together.
    zip.start_file(super::layout_configuration::LAYOUT_CONFIGURATION, options)
        .map_err(|e| format!("Zip write error: {e}"))?;
    zip.write_all(&super::layout_configuration::write(
        song.layout_configuration.as_ref(),
        &song.tracks,
    ))
    .map_err(|e| format!("Zip data write error: {e}"))?;
    // GuitarScore addition: the page setup, in the file's own style sheet when it had one.
    if let Some(sheet) = super::stylesheet::for_saving(song.stylesheet.as_ref(), &song.page_setup) {
        zip.start_file(super::stylesheet::STYLESHEET, options)
            .map_err(|e| format!("Zip write error: {e}"))?;
        zip.write_all(&super::stylesheet::write(&sheet))
            .map_err(|e| format!("Zip data write error: {e}"))?;
    }
    // GuitarScore addition: the embedded backing-track audio, written back to the path
    // their `<Assets>` entry names (checked, so a hostile file cannot escape `Content/`).
    if let (Some(bytes), Some(path)) = (&song.backing_track_audio, &song.backing_track_audio_path)
        && let Some(path) = safe_asset_path(path)
    {
        zip.start_file(path, options)
            .map_err(|e| format!("Zip write error: {e}"))?;
        zip.write_all(bytes)
            .map_err(|e| format!("Zip data write error: {e}"))?;
    }
    // GuitarScore addition: the container's version. Guitar Pro refuses an archive without
    // it ("Failed to open file"), whatever the score inside (checked with Guitar Pro 7,
    // 2026-11-18).
    zip.start_file(GP_VERSION_FILE, options)
        .map_err(|e| format!("Zip write error: {e}"))?;
    zip.write_all(GP_VERSION.as_bytes())
        .map_err(|e| format!("Zip data write error: {e}"))?;
    let cursor = zip.finish().map_err(|e| format!("Zip finish error: {e}"))?;
    Ok(cursor.into_inner())
}

/// GuitarScore addition: the score as Guitar Pro 7 writes it into a `.gp` archive: the
/// version header (`GPVersion`, `GPRevision`, `Encoding`) first, and the (empty) audio
/// tracks before the tracks. Without the header Guitar Pro 7 reads the score as an older
/// one and crashes on a song with a drum kit (testdata/basic/multi_staff.gp, checked in
/// Guitar Pro, 2026-11-18). The `.gpx` writer keeps the GP6 score without them.
fn gp7_gpif(xml: &str, audio_tracks: Option<&str>) -> GpResult<String> {
    let header = format!(
        "<GPVersion>{GP7_GPIF_VERSION}</GPVersion>\
         <GPRevision required=\"12021\" recommended=\"12023\">12025</GPRevision>\
         <Encoding><EncodingDescription>GP7</EncodingDescription></Encoding>"
    );
    // Insert the header after `<GPIF>` and the audio tracks after `</MasterTrack>` and its
    // backing track (the first `<Tracks>` in the document is the one inside
    // `<MasterTrack>`, not the score's, so it cannot be used as the insertion point).
    let (Some(root), Some(master_end)) = (
        xml.find("<GPIF>"),
        xml.find("</MasterTrack>")
            .map(|at| at.saturating_add("</MasterTrack>".len())),
    ) else {
        return Err("the score has no <GPIF> or </MasterTrack> element"
            .to_owned()
            .into());
    };
    let after_root = root.saturating_add("<GPIF>".len());
    // A backing track stays right after the master track, before the audio tracks, as
    // Guitar Pro 8 writes them.
    let master_end = xml
        .get(master_end..)
        .filter(|rest| rest.starts_with("<BackingTrack>"))
        .and_then(|rest| rest.find("</BackingTrack>"))
        .map_or(master_end, |end| {
            master_end
                .saturating_add(end)
                .saturating_add("</BackingTrack>".len())
        });
    let mut out = String::with_capacity(xml.len().saturating_add(header.len()).saturating_add(32));
    out.push_str(xml.get(..after_root).unwrap_or_default());
    out.push_str(&header);
    out.push_str(xml.get(after_root..master_end).unwrap_or_default());
    // The file's own audio tracks when it had any, an empty list otherwise (Guitar Pro 7
    // expects the element after the master track and before the tracks).
    out.push_str(audio_tracks.unwrap_or("<AudioTracks></AudioTracks>"));
    out.push_str(xml.get(master_end..).unwrap_or_default());
    Ok(out)
}

/// GuitarScore addition: an embedded asset's path, if it is inside `Content/Assets/` and
/// cannot climb out of it (`..`, an absolute path, a backslash). The path comes from an
/// untrusted file.
fn safe_asset_path(path: &str) -> Option<&str> {
    const PREFIX: &str = "Content/Assets/";
    let rest = path.strip_prefix(PREFIX)?;
    let hostile = rest.is_empty()
        || rest.contains("..")
        || rest.contains('\\')
        || rest.starts_with('/')
        || rest.contains(':');
    (!hostile).then_some(path)
}

/// GuitarScore addition: the score version in Guitar Pro 7's own files (testdata).
const GP7_GPIF_VERSION: &str = "7.6.0";

/// GuitarScore addition: the entry holding a `.gp` archive's container version.
const GP_VERSION_FILE: &str = "VERSION";
/// GuitarScore addition: the container version Guitar Pro 7 writes.
const GP_VERSION: &str = "7.0";

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::io::Read as _;

    use super::*;

    #[test]
    fn a_gp_archive_has_the_version_and_folder_entries_guitar_pro_needs() {
        let bytes = write_gp_bytes(&crate::io::Song::default()).unwrap();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut version = String::new();
        zip.by_name("VERSION")
            .unwrap()
            .read_to_string(&mut version)
            .unwrap();
        assert_eq!(version, "7.0");
        assert!(zip.by_name("Content/").unwrap().is_dir());
        // The score starts with Guitar Pro 7's version header, and has its audio tracks.
        let mut score = String::new();
        zip.by_name("Content/score.gpif")
            .unwrap()
            .read_to_string(&mut score)
            .unwrap();
        let header = score
            .find("<GPIF><GPVersion>7.6.0</GPVersion><GPRevision ")
            .unwrap();
        let encoding = score
            .find("<EncodingDescription>GP7</EncodingDescription>")
            .unwrap();
        let score_at = score.find("<Score>").unwrap();
        assert!(header < encoding && encoding < score_at);
        assert!(score.find("<AudioTracks></AudioTracks><Tracks>").is_some());
    }
}
