//! Every test that draws holds the GPU lock: several software Vulkan devices at once crash
//! the whole test program on the CI runner, now and then and without naming a test.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// What builds a renderer.
const DRAWS: &[&str] = &[".snapshot(", ".wgpu()", ".render()", ".try_snapshot("];

struct Function {
    test: bool,
    body: String,
}

/// The functions of a source file formatted by rustfmt, by name: a body ends at the closing
/// brace that stands as far in as its `fn`.
fn functions(source: &str) -> BTreeMap<String, Function> {
    let mut found = BTreeMap::new();
    let mut test = false;
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        let text = line.trim_start();
        if text == "#[test]" {
            test = true;
        }
        let Some((before, after)) = text.split_once("fn ") else {
            continue;
        };
        if !(before.is_empty() || before.starts_with("pub")) {
            continue;
        }
        let name: String = after
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        let end = format!("{}}}", &line[..line.len() - text.len()]);
        let mut body = String::new();
        if !text.ends_with('}') {
            // A helper's `if gpu { builder.wgpu() }` draws for the tests that ask for it, and
            // those take a snapshot.
            let body_lines = lines.by_ref().take_while(|line| *line != end);
            for line in body_lines.filter(|line| !line.contains("if gpu {")) {
                body.push_str(line);
                body.push('\n');
            }
        }
        found.insert(name, Function { test, body });
        test = false;
    }
    found
}

/// The functions that have one of `words`, or call one that does.
fn reaching(functions: &BTreeMap<String, Function>, words: &[&str]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    loop {
        let more: Vec<String> = functions
            .iter()
            .filter(|(name, _)| !found.contains(*name))
            .filter(|(_, function)| {
                let calls = |name: &String| {
                    let call = format!("{name}(");
                    function.body.match_indices(&call).any(|(at, _)| {
                        !function.body[..at]
                            .ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == '.')
                    })
                };
                words.iter().any(|word| function.body.contains(word)) || found.iter().any(calls)
            })
            .map(|(name, _)| name.clone())
            .collect();
        if more.is_empty() {
            return found;
        }
        found.extend(more);
    }
}

fn sources(folder: &Path, into: &mut Vec<PathBuf>) {
    // A folder that cannot be read shows in the number of tests found.
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        }
    }
}

#[test]
fn every_test_that_draws_holds_the_gpu_lock() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    sources(&root.join("tests"), &mut files);
    sources(&root.join("src"), &mut files);
    let mut missing = Vec::new();
    let mut drawing = 0_usize;
    for file in files {
        let functions = functions(&std::fs::read_to_string(&file).unwrap());
        let locked = reaching(&functions, &["lock_gpu()"]);
        for name in reaching(&functions, DRAWS) {
            if functions[&name].test {
                drawing += 1;
                if !locked.contains(&name) {
                    let file = file.strip_prefix(root).unwrap_or(&file);
                    missing.push(format!("{}: {name}", file.display()));
                }
            }
        }
    }
    assert!(drawing > 100, "only {drawing} tests that draw were found");
    assert!(
        missing.is_empty(),
        "these tests draw: begin them with `let _gpu = common::lock_gpu();`\n{}",
        missing.join("\n")
    );
}
