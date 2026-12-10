//! GuitarScore addition: an entry in the `.gp` archive saying GuitarScore wrote it.
//!
//! A save uses it to tell a file it wrote itself from one Guitar Pro (or another program)
//! wrote last: only the second gets a `.bak` before it is overwritten, so going back to
//! the other program's version stays possible without leaving a backup beside every song
//! GuitarScore keeps. The score itself carries no such sign: the writer copies Guitar Pro's
//! own version header, and the state block in the notes is the user's text to Guitar Pro,
//! which keeps it. Guitar Pro is expected to rebuild the archive from its own data when it
//! saves, dropping an entry it does not know (to be confirmed with Guitar Pro 7).

/// The entry's name.
pub(crate) const WRITER_MARK: &str = "Content/GuitarScore";
/// The entry's bytes: the same in every save, so a song still saves to the same bytes.
pub(crate) const WRITER_MARK_TEXT: &[u8] = b"Written by GuitarScore.\n";

/// The most of the entry that is read.
const MAX_MARK_BYTES: u64 = 1024;

/// Whether `data` is a `.gp` archive GuitarScore wrote: it opens as a ZIP container and
/// holds the [`WRITER_MARK`] entry. Anything else (another format, a broken archive, a
/// Guitar Pro save) is `false`.
pub fn written_by_guitarscore(data: &[u8]) -> bool {
    let Ok(mut archive) = crate::io::archive::open(data, "GP7 file") else {
        return false;
    };
    matches!(
        crate::io::archive::read(
            &mut archive,
            WRITER_MARK,
            MAX_MARK_BYTES,
            "GuitarScore mark"
        ),
        Ok(Some(_))
    )
}
