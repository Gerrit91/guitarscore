//! End-to-end checks of `gscore-cli diff` and `diff-text`: real edited songs, the sound
//! block, and the real git and Subversion external-diff invocations.

#![allow(
    clippy::panic,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing
)]
#![allow(unused_crate_dependencies)]

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use gscore_io::{FileFormat, export_to_bytes, import_guitar_pro_from_bytes};
use gscore_model::Song;
use gscore_play::StringKind;
use gscore_sound_state::chain_settings::{BlockChoice, BlockSetting, ChainSetting, Tone};
use gscore_sound_state::settings::{PresetTone, StringSound};
use gscore_sound_state::state::{SongState, TrackIdentity, TrackSound, TrackState, encode};

fn testdata(relative: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata")
        .join(relative)
}

fn temp_dir(name: &str) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or_default();
    let dir = std::env::temp_dir().join(format!(
        "gscore-diff-tool-{name}-{}-{nanos}-{n}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn gscore() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_gscore-cli"))
}

fn run(program: &Path, args: &[OsString], cwd: Option<&Path>) -> Output {
    let mut command = Command::new(program);
    command.args(args);
    if let Some(cwd) = cwd {
        command.current_dir(cwd);
    }
    command.output().unwrap_or_else(|error| {
        panic!("cannot run {}: {error}", program.display());
    })
}

fn ok(program: &Path, args: &[OsString], cwd: Option<&Path>) -> Output {
    let output = run(program, args, cwd);
    assert!(
        output.status.success(),
        "{} {:?} failed: {}\n{}",
        program.display(),
        args,
        String::from_utf8_lossy(&output.stderr),
        String::from_utf8_lossy(&output.stdout)
    );
    output
}

fn args(list: &[&str]) -> Vec<OsString> {
    list.iter().map(OsString::from).collect()
}

fn edit_song(input: &Path, output: &Path, command: &str) {
    ok(
        &gscore(),
        &[
            OsString::from("edit"),
            input.as_os_str().to_owned(),
            OsString::from("-o"),
            output.as_os_str().to_owned(),
            OsString::from("-c"),
            OsString::from(command),
        ],
        None,
    );
}

fn load_song(path: &Path) -> Song {
    let bytes = std::fs::read(path).unwrap();
    import_guitar_pro_from_bytes(&bytes).unwrap().song
}

fn steel_song_with_amp(gain: f32) -> Song {
    let base = load_song(&testdata("basic/steel_guitar_dadgad.gp"));
    let mut amp = BlockSetting::of(BlockChoice::Amp);
    amp.drive = gain;
    let mut chain = ChainSetting::default();
    chain.blocks[0] = amp;
    let tone = PresetTone::of(
        25,
        &Tone {
            kind: StringKind::Steel,
            sound: StringSound::from(gscore_guitar::GuitarModel::Steel.strings()),
            chain,
        },
    );
    let state = SongState::new(
        vec![TrackState {
            track: 0,
            identity: TrackIdentity::of(&base, 0),
            sound: TrackSound {
                tone: Some(tone),
                ..TrackSound::default()
            },
        }],
        Default::default(),
        Vec::new(),
        None,
    )
    .expect("the sound state is not empty");
    base.with_notes(encode(base.notes().map(str::to_owned), Some(&state)))
}

fn save_song(song: &Song, path: &Path) {
    let bytes = export_to_bytes(song, FileFormat::Gp).expect("a GP7 file");
    std::fs::write(path, bytes).expect("write the song");
}

/// `git` or `svn` is present; missing tools skip a test with a note.
fn tool_available(program: &str) -> bool {
    Command::new(program)
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

#[test]
fn editing_a_song_makes_the_cli_diff_name_the_changed_bar() {
    let dir = temp_dir("cli");
    let old = dir.join("old.gp");
    let new = dir.join("new.gp");
    std::fs::copy(testdata("basic/steel_guitar_dadgad.gp"), &old).unwrap();
    edit_song(
        &old,
        &new,
        "set_fret track=1 measure=1 beat=1 string=6 fret=7",
    );
    let output = run(
        &gscore(),
        &[
            OsString::from("diff"),
            old.as_os_str().to_owned(),
            new.as_os_str().to_owned(),
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("1 bar changed in 1 track"), "{text}");
    assert!(text.contains("bar 1"), "{text}");
    assert!(text.contains("fret 0 → 7"), "{text}");
    assert!(output.stderr.is_empty(), "{output:?}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn tab_only_prints_the_header_summary_bar_labels_and_ascii_tab() {
    let dir = temp_dir("tabonly");
    let old = dir.join("old.gp");
    let new = dir.join("new.gp");
    std::fs::copy(testdata("basic/steel_guitar_dadgad.gp"), &old).unwrap();
    edit_song(
        &old,
        &new,
        "set_fret track=1 measure=1 beat=1 string=6 fret=7",
    );
    let output = run(
        &gscore(),
        &[
            OsString::from("diff"),
            OsString::from("--tab-only"),
            old.as_os_str().to_owned(),
            new.as_os_str().to_owned(),
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("1 bar changed in 1 track"), "{text}");
    assert!(text.contains("Track 1: Steel Guitar"), "{text}");
    assert!(text.contains("bar 1"), "{text}");
    assert!(text.contains("old"), "{text}");
    assert!(text.contains("new"), "{text}");
    assert!(text.contains("D |--0-------------------------||"), "{text}");
    assert!(text.contains("D |--7-------------------------||"), "{text}");
    assert!(!text.contains("beat 1"), "{text}");
    assert!(!text.contains("fret 0"), "{text}");
    assert!(!text.contains("Sound:"), "{text}");
    assert!(!text.contains("Other changes:"), "{text}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn diff_text_prints_the_decoded_sound_block_and_unreadable_blocks() {
    let dir = temp_dir("soundtext");
    let old_path = dir.join("old.gp");
    let new_path = dir.join("new.gp");
    let unreadable_path = dir.join("unreadable.gp");
    save_song(&steel_song_with_amp(4.5), &old_path);
    save_song(&steel_song_with_amp(6.0), &new_path);
    let base = load_song(&testdata("basic/steel_guitar_dadgad.gp"));
    let unreadable = base.with_notes(vec!["::GS1:1/1:deadbeef:abc".to_owned()]);
    save_song(&unreadable, &unreadable_path);

    let old_text = ok(
        &gscore(),
        &[OsString::from("diff-text"), old_path.as_os_str().to_owned()],
        None,
    );
    let old_text = String::from_utf8_lossy(&old_text.stdout);
    assert!(old_text.contains("track 0 tone = steel"), "{old_text}");
    assert!(old_text.contains("slot 1 = Amp"), "{old_text}");
    assert!(old_text.contains("Gain = 4.5"), "{old_text}");
    assert!(old_text.contains("\nsound\n"), "{old_text}");

    let unreadable = ok(
        &gscore(),
        &[
            OsString::from("diff-text"),
            unreadable_path.as_os_str().to_owned(),
        ],
        None,
    );
    let unreadable = String::from_utf8_lossy(&unreadable.stdout);
    assert!(
        unreadable.contains("GuitarScore sound settings unreadable"),
        "{unreadable}"
    );

    let output = run(
        &gscore(),
        &[
            OsString::from("diff"),
            old_path.as_os_str().to_owned(),
            new_path.as_os_str().to_owned(),
        ],
        None,
    );
    assert_eq!(output.status.code(), Some(1));
    let diff = String::from_utf8_lossy(&output.stdout);
    assert!(diff.contains("sound changed in 1 track"), "{diff}");
    assert!(diff.contains("Gain 4.5 → 6.0"), "{diff}");
    assert!(diff.contains("Amp"), "{diff}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn git_external_diff_driver_shows_song_changes_and_plain_text_still_diffs() {
    if !tool_available("git") {
        eprintln!("git is not installed; skipping the real git diff test");
        return;
    }
    let dir = temp_dir("git");
    ok(&PathBuf::from("git"), &args(&["init", "-q"]), Some(&dir));
    ok(
        &PathBuf::from("git"),
        &args(&["config", "user.email", "test@example.com"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&["config", "user.name", "Test"]),
        Some(&dir),
    );
    ok(
        &PathBuf::from("git"),
        &args(&[
            "config",
            "diff.gscore.command",
            &format!("{} diff", gscore().display()),
        ]),
        Some(&dir),
    );
    std::fs::write(dir.join(".gitattributes"), "*.gp diff=gscore\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "one\n").unwrap();
    let song = dir.join("song.gp");
    std::fs::copy(testdata("basic/steel_guitar_dadgad.gp"), &song).unwrap();
    ok(&PathBuf::from("git"), &args(&["add", "."]), Some(&dir));
    ok(
        &PathBuf::from("git"),
        &args(&["commit", "-q", "-m", "initial"]),
        Some(&dir),
    );

    let edited = dir.join("edited.gp");
    edit_song(
        &song,
        &edited,
        "set_fret track=1 measure=1 beat=1 string=6 fret=7",
    );
    std::fs::rename(&edited, &song).unwrap();
    std::fs::write(dir.join("notes.txt"), "two\n").unwrap();

    let output = ok(
        &PathBuf::from("git"),
        &args(&["diff", "--", "song.gp"]),
        Some(&dir),
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("bar 1"), "{text}");
    assert!(text.contains("fret 0 → 7"), "{text}");
    assert!(text.contains("1 bar changed in 1 track"), "{text}");

    let tab_only = ok(
        &PathBuf::from("git"),
        &[
            OsString::from("-c"),
            OsString::from(format!(
                "diff.gscore.command={} diff --tab-only",
                gscore().display()
            )),
            OsString::from("diff"),
            OsString::from("--"),
            OsString::from("song.gp"),
        ],
        Some(&dir),
    );
    let tab_only = String::from_utf8_lossy(&tab_only.stdout);
    assert!(tab_only.contains("bar 1"), "{tab_only}");
    assert!(
        tab_only.contains("D |--7-------------------------||"),
        "{tab_only}"
    );
    assert!(!tab_only.contains("beat 1"), "{tab_only}");
    assert!(!tab_only.contains("sound changed"), "{tab_only}");

    let plain = ok(
        &PathBuf::from("git"),
        &args(&["diff", "--", "notes.txt"]),
        Some(&dir),
    );
    let plain = String::from_utf8_lossy(&plain.stdout);
    assert!(plain.contains("-one\n+two"), "{plain}");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn svn_diff_cmd_shows_song_changes_and_plain_text_still_diffs() {
    if !tool_available("svn") || !tool_available("svnadmin") {
        eprintln!("svn is not installed; skipping the real Subversion diff test");
        return;
    }
    let dir = temp_dir("svn");
    let repo = dir.join("repo");
    let wc = dir.join("wc");
    ok(
        &PathBuf::from("svnadmin"),
        &[OsString::from("create"), repo.as_os_str().to_owned()],
        None,
    );
    let url = format!("file://{}", repo.display());
    ok(
        &PathBuf::from("svn"),
        &[
            OsString::from("checkout"),
            OsString::from(url),
            wc.as_os_str().to_owned(),
        ],
        None,
    );
    let song = wc.join("song.gp");
    std::fs::copy(testdata("basic/steel_guitar_dadgad.gp"), &song).unwrap();
    std::fs::write(wc.join("notes.txt"), "one\n").unwrap();
    ok(
        &PathBuf::from("svn"),
        &args(&["add", "song.gp", "notes.txt"]),
        Some(&wc),
    );
    ok(
        &PathBuf::from("svn"),
        &args(&["commit", "--non-interactive", "-m", "initial"]),
        Some(&wc),
    );

    let edited = wc.join("edited.gp");
    edit_song(
        &song,
        &edited,
        "set_fret track=1 measure=1 beat=1 string=6 fret=7",
    );
    std::fs::rename(&edited, &song).unwrap();
    std::fs::write(wc.join("notes.txt"), "two\n").unwrap();

    let diff_cmd = gscore().display().to_string();
    // Subversion marks a `.gp` archive as binary; `--force` asks it to diff it anyway,
    // running the configured diff command.
    let output = ok(
        &PathBuf::from("svn"),
        &args(&["diff", "--force", "--diff-cmd", &diff_cmd, "song.gp"]),
        Some(&wc),
    );
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.contains("bar 1"),
        "{text}\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("fret 0 → 7"), "{text}");
    assert!(text.contains("1 bar changed in 1 track"), "{text}");

    let tab_only = ok(
        &PathBuf::from("svn"),
        &args(&[
            "diff",
            "--force",
            "--diff-cmd",
            &diff_cmd,
            "-x",
            "--tab-only",
            "song.gp",
        ]),
        Some(&wc),
    );
    let tab_only = String::from_utf8_lossy(&tab_only.stdout);
    assert!(tab_only.contains("bar 1"), "{tab_only}");
    assert!(
        tab_only.contains("D |--7-------------------------||"),
        "{tab_only}"
    );
    assert!(!tab_only.contains("beat 1"), "{tab_only}");
    assert!(!tab_only.contains("sounds:"), "{tab_only}");

    let plain = ok(
        &PathBuf::from("svn"),
        &args(&["diff", "--diff-cmd", &diff_cmd, "notes.txt"]),
        Some(&wc),
    );
    let plain = String::from_utf8_lossy(&plain.stdout);
    assert!(plain.contains("-one\n+two"), "{plain}");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Volume and pan changing within a song are music two people may disagree on: a comparison
/// names them, bar by bar, and git's text shows them.
#[test]
fn volume_and_pan_changes_show_in_every_comparison() {
    use gscore_model::{MixPoint, MixTarget};
    let dir = temp_dir("mix");
    let (old, new) = (dir.join("old.gp"), dir.join("new.gp"));
    let plain = load_song(&testdata("basic/note_lengths.gp"));
    let with = |points: &[(usize, f32, MixTarget, u8, bool)]| {
        let points: Vec<_> = points
            .iter()
            .map(|&(bar, position, target, value, gradual)| {
                let point = MixPoint {
                    position,
                    target,
                    value,
                    gradual,
                };
                (0, bar, point)
            })
            .collect();
        gscore_model::testing::with_mix_points(&plain, &points)
    };
    save_song(
        &with(&[
            (1, 0.5, MixTarget::Volume, 80, false),
            (2, 0.0, MixTarget::Pan, 20, false),
        ]),
        &old,
    );
    save_song(
        &with(&[
            (1, 0.5, MixTarget::Volume, 100, true),
            (3, 0.0, MixTarget::Volume, 40, false),
        ]),
        &new,
    );
    let run = |list: &[&str]| {
        let list: Vec<OsString> = args(list);
        let files = [&old, &new].map(|file| file.as_os_str().to_owned());
        gscore_cli::run_cli(list.into_iter().chain(files)).unwrap()
    };
    let text = run(&["diff", "--color", "never"]);
    for line in [
        "bar 2 at 50%: volume changes to 100, gradual (was 80)",
        "bar 3: pan no longer changes to 20",
        "bar 4: volume changes to 40",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    let text = gscore_cli::run_cli([OsString::from("diff-text"), new.into_os_string()]).unwrap();
    assert!(text.contains("  volume at 50% = 100, gradual\n"), "{text}");
    std::fs::remove_dir_all(dir).unwrap();
}
