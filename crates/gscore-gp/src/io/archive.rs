//! ZIP containers (GP7+ `.gp`, TuxGuitar `.tg`) through `craft-zip` (M26).
//!
//! One place holds the limits every container gets, the refusal of an archive with two entries
//! of one name (`zip` keeps one silently, so which is meant is not known), and the
//! deterministic writer (`craft-zip` dates every entry 1980-01-01, so a song saves to the same
//! bytes). The bytes come from the file and are hostile: the structure is preflighted before
//! anything is indexed, the entry count and names are bounded, and every read is capped.

use craft_zip::{Archive, Limits};

/// The most entries a container may declare. Real scores have tens; the limit stops a forged
/// central directory from being indexed and walked entry by entry.
const MAX_ENTRIES: u64 = 4096;
/// The most bytes a container's central directory may occupy.
const MAX_CENTRAL_DIRECTORY_BYTES: u64 = 8 * 1024 * 1024;
/// The longest entry name a container may have (Guitar Pro's are short; ZIP's own cap is 64 KiB).
const MAX_NAME_BYTES: u16 = 1024;

/// The most bytes all entries read from one container may expand to together. The same cap as
/// [`super::gpx::MAX_UNPACKED_BYTES`], which bounds the BCFZ/BCFS side.
pub(crate) const MAX_TOTAL_BYTES: u64 = 128 * 1024 * 1024;

/// Opens `data` as a ZIP container: the end records and central directory are preflighted, the
/// entry count and names are limited, and an archive with two entries of one name is refused.
pub(crate) fn open<'a>(data: &'a [u8], what: &str) -> Result<Archive<'a>, String> {
    craft_zip::preflight::preflight(
        data,
        craft_zip::preflight::Limits {
            max_entries: MAX_ENTRIES,
            max_central_directory_bytes: MAX_CENTRAL_DIRECTORY_BYTES,
            max_name_bytes: MAX_NAME_BYTES,
        },
    )
    .map_err(|e| format!("{what}: {e}"))?;
    let archive = Archive::open(
        data,
        Limits {
            max_entries: MAX_ENTRIES,
            max_total_bytes: MAX_TOTAL_BYTES,
        },
    )
    .map_err(|e| format!("{what}: {e}"))?;
    if archive.has_duplicate_names() {
        return Err(format!(
            "{what} has two entries with the same name; which one is meant cannot be known"
        ));
    }
    Ok(archive)
}

/// Reads entry `name` of `archive`, at most `max` bytes, or `None` when the archive has no such
/// entry. The bytes are also charged to the container's total budget.
pub(crate) fn read(
    archive: &mut Archive<'_>,
    name: &str,
    max: u64,
    what: &str,
) -> Result<Option<Vec<u8>>, String> {
    archive.read(name, max).map_err(|e| format!("{what}: {e}"))
}
