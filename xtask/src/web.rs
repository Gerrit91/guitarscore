//! `cargo xtask web`: builds the browser build and assembles the static site.
//!
//! The output is exactly the files a static host serves:
//!
//! ```text
//! index.html          the page (canvas + loading screen)
//! guitarscore.js      wasm-bindgen's glue
//! guitarscore_bg.wasm the app
//! assets/             icon and optional runtime assets (SoundFonts)
//! manifest.json       installable app metadata
//! sw.js               service worker (offline app shell)
//! recovery.js         the page's store of copies of unsaved songs (IndexedDB)
//! youtube.js          the YouTube player a song can link (M27)
//! ```
//!
//! `--smoke` opens the built page in a headless Chromium, waits for the editor's ready
//! marker, checks the SoundFont, an edit, the crash screen and the recovery of its copy at
//! the next visit, and saves screenshots.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

mod drum_kits;
mod page_checks;
mod sf3;
mod soundfont;

use crate::{TaskResult, cmd, sounds};

/// Where the build goes unless `--out` says otherwise.
const DEFAULT_OUT: &str = "dist/web";

pub(crate) fn run(root: &Path, options: Options) -> TaskResult {
    if options.out.as_os_str().is_empty() {
        return Err("--out needs a directory".to_owned());
    }
    let out = root.join(&options.out);
    // First, as it can fail: the builds take minutes.
    if options.drum_kits.is_none() {
        sounds::install(root, &[sounds::DRUM_KITS], None).map_err(|e| {
            format!("{e}\n--drum-kits DIR takes the kits of a folder; an empty one builds without")
        })?;
    }
    if matches!(options.soundfont_source(), soundfont::Source::Bundled) {
        sounds::install(root, &[soundfont::LISTED], None)
            .map_err(|e| format!("{e}\n--soundfont PATH ships another one, --no-soundfont none"))?;
    }
    println!(
        "web: building for wasm32-unknown-unknown ({})",
        options.profile()
    );
    let wasm = build(root, &options)?;
    // Start from an empty directory so files from an older layout cannot linger.
    if out.exists() {
        std::fs::remove_dir_all(&out)
            .map_err(|e| format!("cannot clear {}: {e}", out.display()))?;
    }
    bindgen(&wasm, &out, "guitarscore")?;
    let worklet = build_worklet(root, &options)?;
    bindgen(&worklet, &out, "worklet_synth")?;
    copy_shell(root, &out)?;
    soundfont::install(root, &out, &options.soundfont_source())?;
    let kits = options.drum_kits.clone();
    drum_kits::install(&kits.unwrap_or_else(|| root.join(drum_kits::FOLDER)), &out)?;
    stamp_build(&out)?;
    if !options.no_wasm_opt {
        optimise(&out.join("guitarscore_bg.wasm"))?;
    }
    report_sizes(&out)?;
    soundfont::report_size(&out);
    if options.smoke {
        smoke(&out)?;
    }
    println!("web: wrote {}", out.display());
    Ok(())
}

/// What `cargo xtask web` was asked to do. The fields are clap arguments: their doc
/// comments are the help of `cargo xtask web --help`.
#[derive(Debug, Clone, clap::Args)]
pub(crate) struct Options {
    /// Where the static site is assembled (relative to the workspace root)
    #[arg(long, value_name = "DIR", default_value = DEFAULT_OUT)]
    out: PathBuf,
    /// Build without optimisations (faster, much larger)
    #[arg(long)]
    debug: bool,
    /// Skip binaryen's `wasm-opt` (it is optional, but the size matters for the web)
    #[arg(long)]
    no_wasm_opt: bool,
    /// Open the result in a headless browser and check that it starts
    #[arg(long)]
    smoke: bool,
    /// Ship this .sf2 as it is instead of the bundled GeneralUser GS
    #[arg(long, value_name = "PATH", conflicts_with = "no_soundfont")]
    soundfont: Option<PathBuf>,
    /// The folder of the recorded drum kits (default: assets/drum-kits, downloaded if missing)
    #[arg(long, value_name = "DIR")]
    drum_kits: Option<PathBuf>,
    /// Ship no SoundFont
    #[arg(long)]
    no_soundfont: bool,
}

impl Options {
    fn profile(&self) -> &'static str {
        if self.debug { "debug" } else { "release" }
    }

    /// Which SoundFont the site ships. clap rejects `--soundfont` together with
    /// `--no-soundfont`, so a given file wins over both defaults.
    fn soundfont_source(&self) -> soundfont::Source {
        match (&self.soundfont, self.no_soundfont) {
            (Some(path), _) => soundfont::Source::Local(path.clone()),
            (None, true) => soundfont::Source::None,
            (None, false) => soundfont::Source::Bundled,
        }
    }
}

/// Compiles the app for wasm and returns the module's path.
fn build(root: &Path, options: &Options) -> Result<PathBuf, String> {
    let mut args = vec![
        "build",
        "--package",
        "gscore-app",
        "--lib",
        "--target",
        "wasm32-unknown-unknown",
        "--no-default-features",
        "--features",
        "web",
    ];
    // The `web` profile (Cargo.toml): optimised for size, the download is what matters.
    if !options.debug {
        args.extend(["--profile", "web"]);
    }
    cmd::run_status(&cmd::cargo(), &args, root)?;
    let profile = if options.debug { "debug" } else { "web" };
    let wasm = root
        .join("target")
        .join("wasm32-unknown-unknown")
        .join(profile)
        .join("gscore_app.wasm");
    if !wasm.is_file() {
        return Err(format!(
            "the build did not produce {} (did the crate name or lib target change?)",
            wasm.display()
        ));
    }
    Ok(wasm)
}

/// Compiles the AudioWorklet synthesizer (a second wasm module for the audio thread).
fn build_worklet(root: &Path, options: &Options) -> Result<PathBuf, String> {
    let mut args = vec![
        "build",
        "--package",
        "gscore-worklet",
        "--lib",
        "--target",
        "wasm32-unknown-unknown",
    ];
    if !options.debug {
        args.push("--release");
    }
    cmd::run_status(&cmd::cargo(), &args, root)?;
    let profile = if options.debug { "debug" } else { "release" };
    let wasm = root
        .join("target")
        .join("wasm32-unknown-unknown")
        .join(profile)
        .join("gscore_worklet.wasm");
    if !wasm.is_file() {
        return Err(format!(
            "the build did not produce {} (did the worklet crate change?)",
            wasm.display()
        ));
    }
    Ok(wasm)
}

/// Writes the JavaScript glue and the wasm module into `out`.
fn bindgen(wasm: &Path, out: &Path, name: &str) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("cannot create {}: {e}", out.display()))?;
    let Some(bindgen) = which(&["wasm-bindgen"]) else {
        return Err("`wasm-bindgen` was not found.\n\
             Install it with `cargo install wasm-bindgen-cli --version 0.2.130` (the version \
             must match the `wasm-bindgen` crate), or download the release from \
             https://github.com/wasm-bindgen/wasm-bindgen/releases and put it on PATH."
            .to_owned());
    };
    let out_dir = out.to_string_lossy().into_owned();
    let wasm_name = wasm.to_string_lossy().into_owned();
    cmd::run_status(
        &bindgen,
        &[
            "--target",
            "web",
            "--out-dir",
            &out_dir,
            "--out-name",
            name,
            "--no-typescript",
            &wasm_name,
        ],
        Path::new("."),
    )?;
    let glue = format!("{name}.js");
    let module = format!("{name}_bg.wasm");
    for file in [glue, module] {
        if !out.join(&file).is_file() {
            return Err(format!("wasm-bindgen did not write {file}"));
        }
    }
    Ok(())
}

/// Copies the page, manifest, service worker and runtime assets.
fn copy_shell(root: &Path, out: &Path) -> Result<(), String> {
    let source = root.join("web");
    for name in [
        "index.html",
        "manifest.json",
        "sw.js",
        "worklet.js",
        "worklet-polyfills.js",
        "worklet-check.html",
        "recovery.js",
        "youtube.js",
    ] {
        let from = source.join(name);
        let to = out.join(name);
        std::fs::copy(&from, &to)
            .map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))?;
    }
    // Optional runtime assets (the icon, SoundFonts); missing ones are fine.
    copy_tree(&source.join("assets"), &out.join("assets"))
}

/// Copies every file below `from` into `to`, creating directories. A missing source is not
/// an error (a source build without optional assets).
fn copy_tree(from: &Path, to: &Path) -> Result<(), String> {
    if !from.is_dir() {
        return Ok(());
    }
    std::fs::create_dir_all(to).map_err(|e| format!("cannot create {}: {e}", to.display()))?;
    let entries =
        std::fs::read_dir(from).map_err(|e| format!("cannot read {}: {e}", from.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", from.display()))?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if path.is_dir() {
            copy_tree(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| {
                format!(
                    "cannot copy {} to {}: {e}",
                    path.display(),
                    target.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Gives the service worker a cache name unique to this build and stamps the page with the
/// build's version and time (About shows it), so returning visitors get the new files
/// instead of the previous cache and a user can tell which build a page runs.
///
/// With `SOURCE_DATE_EPOCH` set (the reproducible-builds convention; the release and
/// preview workflows set it to the commit's time) both come from that instead of the
/// clock: the release, rebuilt for the site's root on every preview deploy, then keeps its
/// name and its visitors are not offered the same version again.
fn stamp_build(out: &Path) -> Result<(), String> {
    let seconds = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|value| value.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        });
    let version = format!("{}-{seconds}", env!("CARGO_PKG_VERSION"));
    let stamp = format!("{}|{seconds}", env!("CARGO_PKG_VERSION"));
    replace_placeholders(&out.join("sw.js"), &[("__VERSION__", version.as_str())])?;
    replace_placeholders(
        &out.join("index.html"),
        &[("__BUILD_STAMP__", stamp.as_str())],
    )
}

/// Replaces each placeholder in `path` once, failing if the file cannot be read or written.
fn replace_placeholders(path: &Path, replacements: &[(&str, &str)]) -> Result<(), String> {
    let mut text = std::fs::read_to_string(path)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    for (placeholder, value) in replacements {
        text = text.replace(placeholder, value);
    }
    std::fs::write(path, text).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Runs `wasm-opt -Oz` when it is installed; without it the build still works, just larger.
fn optimise(wasm: &Path) -> Result<(), String> {
    let Some(wasm_opt) = which(&["wasm-opt"]) else {
        eprintln!(
            "web: wasm-opt not found; the module is not size-optimised (install binaryen, \
             e.g. `pacman -S binaryen`)"
        );
        return Ok(());
    };
    let temporary = wasm.with_extension("opt.wasm");
    let input = wasm.to_string_lossy().into_owned();
    let output = temporary.to_string_lossy().into_owned();
    cmd::run_status(
        &wasm_opt,
        &["-Oz", "--strip-debug", "-o", &output, &input],
        Path::new("."),
    )?;
    std::fs::rename(&temporary, wasm).map_err(|e| format!("cannot replace {}: {e}", wasm.display()))
}

/// Prints the sizes that matter for a static host: the wasm module raw, gzipped and
/// brotli-compressed, plus the JavaScript glue.
fn report_sizes(out: &Path) -> Result<(), String> {
    for name in ["guitarscore_bg.wasm", "guitarscore.js"] {
        let path = out.join(name);
        let bytes =
            std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        if name.ends_with(".wasm") {
            let gzip = compressed_size("gzip", &["-9", "-c"], &path)?;
            let brotli = compressed_size("brotli", &["-q", "11", "-c"], &path)?;
            println!(
                "web: {name}: {} raw, {} gzip, {} brotli",
                human(u64::try_from(bytes.len()).unwrap_or(u64::MAX)),
                human(gzip),
                human(brotli)
            );
        } else {
            println!(
                "web: {name}: {}",
                human(u64::try_from(bytes.len()).unwrap_or(u64::MAX))
            );
        }
    }
    Ok(())
}

/// The size of `path` after `program` compresses it to stdout, or 0 if the program is
/// missing. The file is the compressor's argument, so a full stdout pipe cannot deadlock
/// the writer.
pub(crate) fn compressed_size(program: &str, args: &[&str], path: &Path) -> Result<u64, String> {
    let Some(program) = which(&[program]) else {
        return Ok(0);
    };
    let file = path.to_string_lossy().into_owned();
    let output = Command::new(program)
        .args(args)
        .arg(file)
        .output()
        .map_err(|e| format!("cannot run the compressor: {e}"))?;
    Ok(u64::try_from(output.stdout.len()).unwrap_or(0))
}

fn human(bytes: u64) -> String {
    let bytes = u32::try_from(bytes).map(f64::from).unwrap_or(f64::MAX);
    if bytes >= 1024.0 * 1024.0 {
        format!("{:.2} MiB", bytes / (1024.0 * 1024.0))
    } else if bytes >= 1024.0 {
        format!("{:.0} KiB", bytes / 1024.0)
    } else {
        format!("{bytes:.0} B")
    }
}

/// Opens the built page in a headless Chromium and checks that the app starts (the ready
/// marker appears). Saves a screenshot next to the build.
fn smoke(out: &Path) -> TaskResult {
    let browser =
        which(&["chromium", "chromium-browser", "google-chrome", "chrome"]).ok_or_else(|| {
            "no Chromium was found for the smoke test; install chromium (or run without \
             --smoke)"
                .to_owned()
        })?;
    let port = free_port()?;
    let out_text = out.to_string_lossy().into_owned();
    let mut server = Command::new("python3")
        .args(["-c", SMOKE_SERVER, &port.to_string(), &out_text])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start the static server: {e}"))?;
    let result = run_headless(&browser, out, port);
    let _ = server.kill();
    let _ = server.wait();
    result
}

/// A static server for the smoke test shaped like GitHub Pages: `sw.js` is kept in the
/// browser's HTTP cache for ten minutes, everything else is revalidated. Without this the
/// deploy check would pass even though a real host hands the browser the old worker script
/// from its cache; with it, `index.html`'s cache-busting `fetch` must do the work.
const SMOKE_SERVER: &str = r#"
import http.server, socketserver, sys
port, directory = int(sys.argv[1]), sys.argv[2]
class Handler(http.server.SimpleHTTPRequestHandler):
    def __init__(self, *args, **kwargs):
        super().__init__(*args, directory=directory, **kwargs)
    def end_headers(self):
        if self.path.rstrip('/').endswith('sw.js'):
            self.send_header('Cache-Control', 'public, max-age=600')
        else:
            self.send_header('Cache-Control', 'no-cache')
        super().end_headers()
    def log_message(self, *args):
        pass
class Server(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
with Server(('127.0.0.1', port), Handler) as httpd:
    httpd.serve_forever()
"#;

fn run_headless(browser: &std::ffi::OsString, out: &Path, port: u16) -> TaskResult {
    wait_for_server(port, Duration::from_secs(10))?;
    let debug_port = free_port()?;
    let mut browser = crate::cdp::Browser::start(browser, debug_port)?;
    // The app's page: wait for eframe's runner, and report what the page shows if it
    // fails (the page writes errors into #status).
    let app = "new Promise((resolve) => { const started = Date.now(); \
         const poll = () => { const body = document.body; \
         if (body && body.dataset.guitarscoreReady === 'true') return resolve('ok'); \
         const status = document.getElementById('status'); \
         const text = status ? status.textContent.trim() : ''; \
         if (text) return resolve('failed: ' + text); \
         if (Date.now() - started > 30000) return resolve('timeout: the editor did not start'); \
         setTimeout(poll, 100); }; poll(); })";
    // Listens to the audio worklet in every page, for the playback check.
    browser.before_each_page(page_checks::AUDIO_PROBE)?;
    let url = format!("http://127.0.0.1:{port}/");
    let result = browser.evaluate(&url, app)?;
    if result != "ok" {
        return Err(format!(
            "the editor did not start in the browser: {result}{}",
            console_log(browser.events())
        ));
    }
    // The stamp About shows and the last-resort cache clear must be on the page `cargo
    // xtask web` built (the smoke test would catch a stamp that is not substituted).
    let stamp = browser.eval(
        "(() => { const text = globalThis.guitarscoreBuildStamp?.text ?? ''; \
           return text + ' clear:' + (typeof globalThis.guitarscoreClearCaches); })()",
    )?;
    if !stamp.contains("built") {
        return Err(format!(
            "the page carries no build stamp ({stamp}); About cannot say which build runs"
        ));
    }
    if !stamp.contains("clear:function") {
        return Err(format!(
            "the page has no \"Clear cached app files\" action ({stamp})"
        ));
    }
    println!("web: the page carries its build stamp and the cache clear");
    // The screenshot waits for the SoundFont: until then the page's loading screen
    // covers the editor.

    // The bundled SoundFont must download and be accepted by the worklet, or the page
    // says why. This is where a wrong manifest, a failed download or a broken RIFF file
    // shows up in CI.
    let sound = "new Promise((resolve) => { const started = Date.now(); \
                  const poll = () => { const value = document.body.dataset.guitarscoreSound; \
                  if (value === 'loaded') return resolve('ok'); \
                  if (value) return resolve(value); \
                  if (Date.now() - started > 45000) return resolve('timeout; progress=' + \
                    (document.body.dataset.guitarscoreSoundProgress || 'none')); \
                  setTimeout(poll, 100); }; poll(); })";
    let started = Instant::now();
    let result = browser.eval(sound)?;
    if result != "ok" {
        return Err(format!(
            "the browser's SoundFont did not load: {result}{}",
            console_log(browser.events())
        ));
    }
    let millis = browser
        .eval("document.body.dataset.guitarscoreSoundMs || 'unknown'")
        .unwrap_or_else(|_| "unknown".to_owned());
    println!(
        "web: SoundFont loaded in {millis} ms from page start ({:.1} s after the editor marker)",
        started.elapsed().as_secs_f32()
    );
    // The loading screen fades out over 150 ms (`web/index.html`).
    browser.eval("new Promise((resolve) => setTimeout(() => resolve('ok'), 300))")?;
    browser.screenshot(&out.join("smoke.png"))?;

    // Editing: a dropped song, a typed fret, and the rescue copy the page keeps of it;
    // then the crash screen a panic shows, offering that copy (`web/page_checks.rs`).
    let copy = page_checks::edit_leaves_a_rescue_copy(&mut browser).map_err(|e| {
        format!(
            "editing in the browser: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: an edit left a rescue copy ({copy})");
    browser.screenshot(&out.join("smoke-edited.png"))?;
    let played = page_checks::space_plays_the_song(&mut browser).map_err(|e| {
        format!(
            "playing in the browser: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: Space played the song and stopped it ({played})");
    let (saved, edited) = page_checks::save_the_edited_song(&mut browser)
        .and_then(|saved| page_checks::edit_after_the_save(&mut browser).map(|()| saved))
        .map_err(|e| {
            format!(
                "saving in the browser: {e}{}",
                console_log(browser.events())
            )
        })?;
    let ink = page_checks::settings_page_preview_shows_ink(&mut browser).map_err(|e| {
        format!(
            "the settings page preview: {e}{}",
            console_log(browser.events())
        )
    })?;
    browser.screenshot(&out.join("smoke-settings-page.png"))?;
    page_checks::close_settings(&mut browser)?;
    println!("web: the settings page preview has ink ({ink})");
    let size = page_checks::an_emulated_pixel_ratio_sizes_the_canvas(&mut browser)
        .map_err(|e| format!("a phone's emulated pixel ratio: {e}"))?;
    println!("web: an emulated pixel ratio sizes the canvas ({size})");
    let tone = page_checks::tuner_plays_a_reference_tone(&mut browser, out)
        .map_err(|e| format!("the browser's tuner: {e}{}", console_log(browser.events())))?;
    println!("web: the tuner played a reference tone ({tone})");
    let heard = page_checks::tuner_listens_to_a_microphone(&mut browser, out).map_err(|e| {
        format!(
            "the browser tuner's microphone: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: the tuner read a fake microphone and explained a refusal ({heard})");
    let chosen =
        page_checks::tuner_listens_to_the_chosen_input(&mut browser, out).map_err(|e| {
            format!(
                "the browser tuner's chosen input: {e}{}",
                console_log(browser.events())
            )
        })?;
    println!("web: the tuner listened to the input chosen in the settings ({chosen})");
    page_checks::crash_screen_offers_the_copies(&mut browser).map_err(|e| {
        format!(
            "the browser's crash screen: {e}{}",
            console_log(browser.events())
        )
    })?;
    browser.screenshot(&out.join("smoke-crashed.png"))?;
    println!("web: crash screen OK");
    page_checks::the_next_visit_restores_the_copy(&mut browser, &url).map_err(|e| {
        format!(
            "recovery in the browser: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: the next visit restored the crashed page's copy");

    // A broken deploy (a file of the new build missing) must leave the running build.
    page_checks::a_broken_deploy_keeps_the_running_build(&mut browser, out, &url).map_err(|e| {
        format!(
            "a broken deploy in the browser: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: a deploy missing a file leaves the running build in charge");

    // A deploy: the next visit must run the new build, not the cached one. (Last on the
    // app page: putting the built files back looks like one more deploy to the page.)
    page_checks::new_build_takes_over(&mut browser, out, &url).map_err(|e| {
        format!(
            "a new build in the browser: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: a new build takes over at the first visit");
    page_checks::a_page_in_use_is_offered_the_update(&mut browser).map_err(|e| {
        format!(
            "an update while the page is in use: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: a page in use offers the new build, and Reload brings it in");

    // The file saved above and the mixer, in a page without anything kept: another host
    // name is another origin, with a storage of its own.
    let fresh = format!("http://localhost:{port}/");
    let reopened =
        page_checks::the_saved_file_plays_the_edit_elsewhere(&mut browser, &fresh, &saved, &edited)
            .map_err(|e| {
                format!(
                    "reopening the saved file: {e}{}",
                    console_log(browser.events())
                )
            })?;
    println!("web: the saved file plays the edit in a fresh page ({reopened})");
    let muted = page_checks::a_muted_track_goes_quiet_alone(&mut browser, out).map_err(|e| {
        format!(
            "the mixer in the browser: {e}{}",
            console_log(browser.events())
        )
    })?;
    println!("web: a muted track goes quiet alone ({muted})");

    // A song's drums ask for their recorded kit, which the worklet reads.
    if drum_kits::installed(out) {
        let kit = page_checks::a_drum_track_gets_its_recorded_kit(&mut browser)
            .map_err(|e| format!("{e}{}", console_log(browser.events())))?;
        println!("web: a drum track plays with its recorded kit ({kit})");
    }

    // The audio worklet page: its module and second wasm instance must load, the
    // SoundFont must play a note, and the analyser must see samples (not silence).
    let worklet = "new Promise((resolve) => { const started = Date.now(); \
                   const poll = () => { const body = document.body; \
                   const sound = body.dataset.workletSound; \
                   const status = document.getElementById('status'); \
                   if (sound === 'ok') return resolve('ok, rms ' + body.dataset.workletRms); \
                   if (sound === 'silent') return resolve('silent (rms ' + body.dataset.workletRms + ')'); \
                   if (body.dataset.workletCheck === 'failed') \
                     return resolve('failed: ' + (status ? status.textContent : 'unknown')); \
                   if (Date.now() - started > 60000) return resolve('timeout: step=' + \
                     (body.dataset.step || 'none') + ' status=' + (status ? status.textContent : 'none')); \
                   setTimeout(poll, 100); }; poll(); })";
    let url = format!("http://127.0.0.1:{port}/worklet-check.html");
    let result = browser.evaluate(&url, worklet)?;
    if !result.starts_with("ok") {
        return Err(format!(
            "the AudioWorklet synthesizer did not play in the browser: {result}{}",
            console_log(browser.events())
        ));
    }
    println!("web: worklet sound OK ({result})");
    browser.screenshot(&out.join("smoke-worklet.png"))?;
    println!(
        "web: smoke tests OK; screenshots at {}, {}, {} and {}",
        out.join("smoke.png").display(),
        out.join("smoke-edited.png").display(),
        out.join("smoke-settings-page.png").display(),
        out.join("smoke-worklet.png").display()
    );
    Ok(())
}

/// The browser's console messages, as a failure message's tail.
fn console_log(events: &[String]) -> String {
    if events.is_empty() {
        return String::new();
    }
    let mut message = String::from("\nThe browser's console said:");
    for event in events.iter().rev().take(8).rev() {
        message.push_str("\n  ");
        message.push_str(event);
    }
    message
}

fn wait_for_server(port: u16, timeout: Duration) -> Result<(), String> {
    let started = Instant::now();
    let address = format!("127.0.0.1:{port}");
    while started.elapsed() < timeout {
        if std::net::TcpStream::connect(&address).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(format!("the static server on {address} did not start"))
}

fn free_port() -> Result<u16, String> {
    let listener = std::net::TcpListener::bind("127.0.0.1:0")
        .map_err(|e| format!("cannot find a free port: {e}"))?;
    listener
        .local_addr()
        .map(|address| address.port())
        .map_err(|e| format!("cannot read the port: {e}"))
}

/// The first program found on `PATH`.
fn which(names: &[&str]) -> Option<std::ffi::OsString> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for name in names {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate.into_os_string());
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::Parser as _;

    /// `Options` is flattened into xtask's subcommand; the test parses it on its own.
    #[derive(Debug, clap::Parser)]
    struct Web {
        #[command(flatten)]
        options: Options,
    }

    fn parse(args: &[&str]) -> Result<Options, clap::Error> {
        let mut argv = vec!["web"];
        argv.extend_from_slice(args);
        Web::try_parse_from(argv).map(|web| web.options)
    }

    #[test]
    fn the_defaults_are_the_bundled_build() {
        let options = parse(&[]).expect("the defaults parse");
        assert_eq!(options.out, PathBuf::from(DEFAULT_OUT));
        assert!(!options.debug);
        assert!(!options.no_wasm_opt);
        assert!(!options.smoke);
        assert!(matches!(
            options.soundfont_source(),
            soundfont::Source::Bundled
        ));
        assert_eq!(options.profile(), "release");
    }

    #[test]
    fn each_option_reaches_the_build() {
        let options = parse(&["--out", "dist/other", "--debug", "--no-wasm-opt", "--smoke"])
            .expect("the options parse");
        assert_eq!(options.out, PathBuf::from("dist/other"));
        assert!(options.debug);
        assert!(options.no_wasm_opt);
        assert!(options.smoke);
        assert_eq!(options.profile(), "debug");
    }

    #[test]
    fn the_soundfont_choice_is_one_of_three() {
        assert!(matches!(
            parse(&["--soundfont", "a.sf2"])
                .expect("a local font parses")
                .soundfont_source(),
            soundfont::Source::Local(path) if path == Path::new("a.sf2")
        ));
        assert!(matches!(
            parse(&["--no-soundfont"])
                .expect("no font parses")
                .soundfont_source(),
            soundfont::Source::None
        ));
        assert!(
            parse(&["--soundfont", "a.sf2", "--no-soundfont"]).is_err(),
            "the two choices cannot be combined"
        );
        assert!(
            parse(&["--no-sound-font"]).is_err(),
            "an unknown option must not be ignored"
        );
    }
}
