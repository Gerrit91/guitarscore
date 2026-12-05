//! How our reading of GP3-5 files compares with Guitar Pro's own: a local folder (not in
//! the repository, the songs are not ours to ship) holds `originals/`, our `.gp` save of
//! each in `ours/`, and Guitar Pro 7's save of each in `guitar-pro-saved/`. Both `.gp`
//! files are read and compared song by song; every difference is a place where Guitar Pro
//! reads the original otherwise than we do.
//!
//! `GSCORE_GP_REFERENCE_DIR=<folder> cargo test -p gscore-io --test
//! test_guitar_pro_reference -- --ignored --nocapture`

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::print_stdout)]

#[test]
#[ignore = "needs GSCORE_GP_REFERENCE_DIR, a folder of Guitar Pro's own conversions"]
fn guitar_pro_reads_the_originals_as_we_do() {
    let root = std::env::var("GSCORE_GP_REFERENCE_DIR").unwrap();
    let mut names: Vec<String> = std::fs::read_dir(format!("{root}/guitar-pro-saved"))
        .unwrap()
        .flatten()
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.ends_with(".gp"))
        .collect();
    names.sort();
    let mut total = 0;
    for name in names {
        let Ok(ours) = std::fs::read(format!("{root}/ours/{name}")) else {
            println!("== {name}: no save of ours");
            continue;
        };
        let read = |bytes: &[u8]| gscore_io::import_guitar_pro_from_bytes(bytes).unwrap().song;
        let guitar_pro = read(&std::fs::read(format!("{root}/guitar-pro-saved/{name}")).unwrap());
        let differences = gscore_model::differences(&guitar_pro, &read(&ours));
        total += differences.len();
        println!(
            "== {name}: {} difference(s) (Guitar Pro's reading first)",
            differences.len()
        );
        for difference in &differences {
            println!("   {difference}");
        }
    }
    println!("{total} difference(s) in all");
    assert_eq!(total, 0);
}
