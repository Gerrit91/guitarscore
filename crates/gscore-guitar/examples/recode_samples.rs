//! Rewrites the recorded pluck sets and air (`plucks/data` in a checkout of
//! `guitarscore-sounds`) in the current format, without the recordings: each file is read,
//! written anew and read back, and must give exactly the samples it had.
//!
//! ```text
//! cargo run --release -p gscore-guitar --example recode_samples -- FOLDER
//! ```

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::cast_precision_loss,
    clippy::float_arithmetic
)]

// Dev-dependencies are shared by every example and test; `stats_alloc` belongs to the
// no-allocation test, this marks it for the example's unused-dependency check.
use stats_alloc as _;

use std::path::{Path, PathBuf};

use gscore_guitar::{AirFile, PluckFile};

fn recode<T: PartialEq>(path: &Path, decode: fn(&[u8]) -> Option<T>, encode: fn(&T) -> Vec<u8>) {
    let old = std::fs::read(path).unwrap();
    let file = decode(&old).unwrap_or_else(|| panic!("{} does not read", path.display()));
    let new = encode(&file);
    let back = decode(&new).expect("the new file reads");
    assert!(back == file, "{}: the samples changed", path.display());
    std::fs::write(path, &new).unwrap();
    println!(
        "{}: {} -> {} bytes ({:.0} %)",
        path.display(),
        old.len(),
        new.len(),
        100.0 * new.len() as f64 / old.len() as f64
    );
}

fn main() {
    let data = PathBuf::from(std::env::args().nth(1).expect("the plucks' folder"));
    let mut plucks: Vec<_> = std::fs::read_dir(&data)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_some_and(|e| e == "gspk"))
        .collect();
    plucks.sort();
    for path in plucks {
        recode(&path, PluckFile::decode, PluckFile::encode);
    }
    recode(
        &data.join("steel-air.gsar"),
        AirFile::decode,
        AirFile::encode,
    );
}
