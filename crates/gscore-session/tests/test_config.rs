//! The keymap file from before M26, read once for the import into the settings: missing,
//! readable, unreadable and oversized files.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
#![allow(unused_crate_dependencies)]

use std::path::PathBuf;

use gscore_session::read_legacy_keymap;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("gscore-config-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn old_keymap_files_are_read_or_explained() {
    let dir = temp_dir("keymap");
    let path = dir.join("keymap.txt");

    assert_eq!(read_legacy_keymap(&path), Ok(None));

    std::fs::write(&path, "F2 = undo\n").unwrap();
    assert_eq!(
        read_legacy_keymap(&path),
        Ok(Some("F2 = undo\n".to_owned()))
    );

    std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
    assert!(
        read_legacy_keymap(&path)
            .unwrap_err()
            .contains("cannot read")
    );

    std::fs::write(&path, vec![b'#'; 300 * 1024]).unwrap();
    assert!(read_legacy_keymap(&path).unwrap_err().contains("too large"));

    std::fs::remove_dir_all(&dir).unwrap();
}
