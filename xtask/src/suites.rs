//! The workspace's test suites side by side. `cargo test` starts a test program only when
//! the one before has ended, and most keep few cores busy. Here cargo builds them and says
//! how it would start each one ([`record`] stands in as its runner), and then several run at
//! once, each with an empty home folder of its own.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::TaskResult;
use crate::runner::Place;

/// The suites that measure time or depend on a watchdog, as `crate/suite`: they run one by
/// one after the others, so a busy machine does not make them fail.
const ALONE: [&str; 7] = [
    "gscore-audio/test_guitars",
    "gscore-audio/test_midi_out",
    "gscore-audio/test_split_channels",
    "gscore-cli/test_diff_bench",
    "gscore-guitar/test_amp",
    "gscore-guitar/test_reverb",
    "gscore-plugin/test_remote",
];

/// The hidden task cargo starts in place of each test program.
pub(crate) const RECORD: &str = "record-test";

/// One test program (or the doc tests) and how to start it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Suite {
    name: String,
    folder: PathBuf,
    program: Vec<String>,
    environment: Vec<(String, String)>,
}

impl Suite {
    /// As written by [`record`]: the folder, how many arguments, the arguments, then the
    /// environment, with a zero byte after each.
    fn read(text: &str) -> Option<Self> {
        let mut parts = text.split_terminator('\0').map(str::to_owned);
        let folder = PathBuf::from(parts.next()?);
        let count: usize = parts.next()?.parse().ok()?;
        let program: Vec<String> = parts.by_ref().take(count).collect();
        let environment = parts.filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            Some((name.to_owned(), value.to_owned()))
        });
        Some(Suite {
            name: name(&folder, Path::new(program.first()?))?,
            folder,
            program,
            environment: environment.collect(),
        })
    }

    fn alone(&self) -> bool {
        ALONE.contains(&self.name.as_str())
    }
}

/// `crate/suite` of the test `program` started in the crate's `folder`: its file name
/// without the hash cargo adds.
fn name(folder: &Path, program: &Path) -> Option<String> {
    let stem = program.file_stem()?.to_str()?;
    let suite = stem.rsplit_once('-').map_or(stem, |(suite, _)| suite);
    Some(format!("{}/{suite}", folder.file_name()?.to_str()?))
}

/// Writes down in `folder` how cargo starts the test program `args`, instead of starting it.
pub(crate) fn record(folder: &Path, args: &[String]) -> TaskResult {
    let current = std::env::current_dir().map_err(|e| format!("no current folder: {e}"))?;
    let mut parts = vec![
        current.to_string_lossy().into_owned(),
        args.len().to_string(),
    ];
    parts.extend(args.iter().cloned());
    for (name, value) in std::env::vars_os() {
        if let (Ok(name), Ok(value)) = (name.into_string(), value.into_string()) {
            parts.push(format!("{name}={value}"));
        }
    }
    let mut text = parts.join("\0");
    text.push('\0');
    let file = folder.join(std::process::id().to_string());
    std::fs::write(&file, text).map_err(|e| format!("cannot write {}: {e}", file.display()))
}

/// Builds all tests and runs them, `jobs` suites at a time. Unless given, that is three
/// eighths of the cores: each suite has threads of its own, and six on 16 cores were three
/// times as fast as one by one (2026-12-25). Every suite runs, also after a failure.
pub(crate) fn run(root: &Path, place: &Place, jobs: Option<usize>) -> TaskResult {
    let started = Instant::now();
    // The examples too: a plugin that crashes on purpose is one.
    println!("==> cargo test --workspace --no-run");
    cargo(place, root, &["test", "--workspace", "--no-run"])?;
    let built = started.elapsed();

    let mut suites = listed(root, place)?;
    let missing: Vec<&str> = ALONE
        .into_iter()
        .filter(|name| !suites.iter().any(|suite| suite.name == *name))
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "no such test suite, correct `ALONE` in xtask/src/suites.rs: {}",
            missing.join(", ")
        ));
    }
    suites.push(Suite {
        name: "doc-tests".to_owned(),
        folder: root.to_path_buf(),
        program: ["test", "--workspace", "--doc", "--no-fail-fast"]
            .iter()
            .fold(
                vec![crate::cmd::cargo().to_string_lossy().into_owned()],
                |mut all, arg| {
                    all.push((*arg).to_owned());
                    all
                },
            ),
        environment: Vec::new(),
    });
    let times = place.folder().join("times");
    longest_first(
        &mut suites,
        &std::fs::read_to_string(&times).unwrap_or_default(),
    );
    let (alone, together): (Vec<Suite>, Vec<Suite>) = suites.into_iter().partition(Suite::alone);
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let jobs = jobs.unwrap_or(cores.saturating_mul(3) / 8).max(1);
    println!(
        "==> {} test suites, {jobs} at a time, then {} alone",
        together.len(),
        alone.len()
    );
    let mut done = side_by_side(place, together, jobs);
    done.extend(side_by_side(place, alone, 1));

    let lines = done
        .iter()
        .map(|(name, time, _)| format!("{} {name}\n", time.as_millis()));
    let _ = std::fs::write(&times, lines.collect::<String>());
    let failed: Vec<&str> = done
        .iter()
        .filter(|(.., passed)| !passed)
        .map(|(name, ..)| name.as_str())
        .collect();
    println!(
        "==> {} test suites in {} s, built in {} s",
        done.len(),
        started.elapsed().saturating_sub(built).as_secs(),
        built.as_secs()
    );
    if failed.is_empty() {
        Ok(())
    } else {
        Err(format!("test suites failed: {}", failed.join(", ")))
    }
}

/// The test programs, as cargo would start them.
fn listed(root: &Path, place: &Place) -> Result<Vec<Suite>, String> {
    let folder = place.fresh("suites")?;
    let own = std::env::current_exe().map_err(|e| format!("cannot find xtask itself: {e}"))?;
    let runner = format!("target.'cfg(all())'.runner=[{own:?}, {RECORD:?}, {folder:?}]");
    let args = [
        "test",
        "--quiet",
        "--workspace",
        "--lib",
        "--bins",
        "--tests",
        "--config",
        &runner,
    ];
    cargo(place, root, &args)?;
    let entries =
        std::fs::read_dir(&folder).map_err(|e| format!("cannot read {}: {e}", folder.display()))?;
    let mut suites = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let suite = std::fs::read_to_string(&path).ok();
        let suite = suite.and_then(|text| Suite::read(&text));
        suites.push(suite.ok_or_else(|| format!("cannot read {}", path.display()))?);
    }
    if suites.is_empty() {
        return Err("cargo named no test suites".to_owned());
    }
    Ok(suites)
}

fn cargo(place: &Place, root: &Path, args: &[&str]) -> TaskResult {
    let home = place.home("cargo")?;
    let mut command = place.command(&crate::cmd::cargo(), root, &home);
    let status = command.args(args).status();
    match status {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(format!("`cargo {}` failed ({status})", args.join(" "))),
        Err(e) => Err(format!("cannot run cargo: {e}")),
    }
}

/// Orders `suites` by how long they took in `times` (`milliseconds name` lines), so a long
/// one does not start last. New ones come first.
fn longest_first(suites: &mut [Suite], times: &str) {
    let time = |suite: &Suite| -> u64 {
        let lines = times.lines().filter_map(|line| line.split_once(' '));
        let mut own = lines.filter(|(_, name)| *name == suite.name);
        let millis = own.next().and_then(|(millis, _)| millis.parse().ok());
        millis.unwrap_or(u64::MAX)
    };
    suites.sort_by_cached_key(|suite| (std::cmp::Reverse(time(suite)), suite.name.clone()));
}

/// Runs `suites`, `jobs` at a time, and prints what each said when it ends. Returns each
/// one's name, time and whether it passed.
fn side_by_side(place: &Place, suites: Vec<Suite>, jobs: usize) -> Vec<(String, Duration, bool)> {
    let waiting = Mutex::new(suites.into_iter());
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let next = waiting.lock().ok().and_then(|mut suites| suites.next());
                    let Some(suite) = next else { return };
                    let started = Instant::now();
                    let (passed, said) = run_one(place, &suite);
                    let time = started.elapsed();
                    // Held while printing, so no two suites mix their lines.
                    if let Ok(mut done) = done.lock() {
                        println!(
                            "     Running {} ({:.1} s)\n{said}",
                            suite.name,
                            time.as_secs_f32()
                        );
                        done.push((suite.name, time, passed));
                    }
                }
            });
        }
    });
    done.into_inner().unwrap_or_default()
}

/// Runs `suite` in a home folder of its own; whether it passed, and what it printed.
fn run_one(place: &Place, suite: &Suite) -> (bool, String) {
    let Some((program, args)) = suite.program.split_first() else {
        return (false, "no program".to_owned());
    };
    let home = match place.home(&suite.name.replace('/', "-")) {
        Ok(home) => home,
        Err(error) => return (false, error),
    };
    let mut command = place.command(&program.into(), &suite.folder, &home);
    for (name, value) in &suite.environment {
        if name != "HOME" && name != "XDG_RUNTIME_DIR" {
            command.env(name, value);
        }
    }
    match command.args(args).output() {
        Ok(output) => {
            let mut said = String::from_utf8_lossy(&output.stdout).into_owned();
            said.push_str(&String::from_utf8_lossy(&output.stderr));
            if !output.status.success() {
                said.push_str(&format!("{}: FAILED ({})\n", suite.name, output.status));
            }
            (output.status.success(), said)
        }
        Err(error) => (false, format!("{}: FAILED to start: {error}\n", suite.name)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn suite(name: &str) -> Suite {
        Suite {
            name: name.to_owned(),
            folder: PathBuf::new(),
            program: Vec::new(),
            environment: Vec::new(),
        }
    }

    #[test]
    fn a_recorded_suite_reads_back() {
        let text = "/w/crates/gscore-io\u{0}2\u{0}/w/target/test_share-0123abcd\u{0}--quiet\u{0}A=1=2\u{0}B=\u{0}";
        let read = Suite::read(text).unwrap();
        assert_eq!(read.name, "gscore-io/test_share");
        assert_eq!(read.folder, Path::new("/w/crates/gscore-io"));
        assert_eq!(read.program, ["/w/target/test_share-0123abcd", "--quiet"]);
        let pair = |name: &str, value: &str| (name.to_owned(), value.to_owned());
        assert_eq!(read.environment, [pair("A", "1=2"), pair("B", "")]);
        assert_eq!(Suite::read("/w\u{0}x\u{0}"), None);
    }

    #[test]
    fn the_longest_suite_starts_first_and_a_new_one_before_it() {
        let mut suites = ["a/short", "a/long", "a/new"].map(suite);
        longest_first(&mut suites, "20 a/short\n3000 a/long\n");
        assert_eq!(
            suites.map(|suite| suite.name),
            ["a/new", "a/long", "a/short"]
        );
    }
}
