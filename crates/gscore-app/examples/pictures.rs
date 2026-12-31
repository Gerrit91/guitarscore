//! Takes the pictures of the README and the manual (`cargo xtask pictures`), offscreen, with
//! no window: the app opens made-up songs, is operated as a user does, and the part a page
//! shows is cut out. The parts are found by their windows, panels and labels, so a picture
//! follows when the layout changes. A picture that looks as before is not written again.
//!
//! ```text
//! cargo xtask pictures [NAME]... [--check]
//! ```

// An example is a small tool: failing loudly with a message is fine here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss,
    clippy::indexing_slicing,
    unused_crate_dependencies
)]

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use clap::Parser;
use egui::{Align2, Color32, FontId, Key, Modifiers, Order, Pos2, Rect, Stroke, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable};
use gscore_app::{GuitarScoreApp, PracticeChoice, VideoPlayer, VideoStatus};
use gscore_edit::{Command, Editor, parse_line};
use gscore_model::{MeasureIndex, TrackIndex};
use gscore_session::{FileFormat, SaveOptions};
use image::RgbaImage;

/// How long opening a file may take.
const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
/// The song most pictures show: several tracks and sections, from the test data.
const BAND: &str = "testdata/basic/multi_staff.gp";

#[derive(Debug, Parser)]
#[command(about = "Take the pictures of the README and the manual")]
struct Cli {
    /// Only these pictures, such as `palette`
    names: Vec<String>,
    /// Write nothing; fail if a picture looks different
    #[arg(long)]
    check: bool,
}

type App = Harness<'static, GuitarScoreApp>;

/// One picture: its file under `docs/media` and how it is taken.
struct Picture {
    file: &'static str,
    take: fn(&Songs) -> RgbaImage,
    /// The part that is different every time (a clock), left out of the comparison: shares
    /// of the width.
    clock: Option<(f32, f32)>,
}

const fn picture(file: &'static str, take: fn(&Songs) -> RgbaImage) -> Picture {
    Picture {
        file,
        take,
        clock: None,
    }
}

const PICTURES: [Picture; 24] = [
    picture("editor.png", |_| whole(&mut band(1440.0, 900.0, 1.0))),
    picture("practice.png", |_| practice(false)),
    picture("practice-drawer.png", |_| practice(true)),
    picture("manual/overview.png", |_| overview()),
    picture("manual/palette.png", |_| palette()),
    picture("manual/score.png", |_| score()),
    picture("manual/tracks.png", |_| tracks()),
    picture("manual/mixer.png", |_| mixer()),
    picture("manual/sound-chain.png", |_| {
        let mut app = band(1440.0, 900.0, 1.5);
        click(&mut app, "Sound chain for Rhythm Guitar");
        window(&mut app)
    }),
    picture("manual/command-palette.png", |_| {
        let mut app = band(1440.0, 900.0, 1.5);
        menu(&mut app, "Tools", "Command palette…");
        let rect = open_lists(&app).expand(1.0);
        cut(&mut app, rect)
    }),
    picture("manual/tuner.png", |_| {
        let mut app = band(1200.0, 800.0, 1.5);
        menu(&mut app, "Tools", "Tuner…");
        window(&mut app)
    }),
    picture("manual/speed.png", |_| {
        let mut app = band(1200.0, 800.0, 1.5);
        opened_list(&mut app, "Speed steps", 90.0)
    }),
    picture("manual/export.png", |_| {
        let mut app = band(1200.0, 800.0, 1.5);
        click(&mut app, "File");
        opened_list(&mut app, "Export", 0.0)
    }),
    picture("manual/new-track.png", |songs| {
        let mut app = open(&songs.train, 1100.0, 900.0, 2.0);
        app.state_mut().open_new_track();
        app.run_steps(20);
        window(&mut app)
    }),
    picture("manual/stems.png", stems),
    picture("manual/shortcuts.png", shortcuts),
    Picture {
        file: "manual/history.png",
        take: history,
        clock: Some((0.06, 0.14)),
    },
    picture("manual/design-mode.png", design_mode),
    picture("manual/layout-manager.png", layout_manager),
    picture("manual/layout-page.png", layout_page),
    picture("manual/compare.png", compare),
    picture("manual/merge.png", merge),
    picture("manual/sync-strip.png", sync_strip),
    picture("manual/sync-video.png", sync_video),
];

fn main() {
    let Cli { names, check } = Cli::parse();
    let known: Vec<&str> = PICTURES.iter().map(Picture::name).collect();
    for name in &names {
        assert!(
            known.contains(&name.as_str()),
            "no picture `{name}`; there are: {}",
            known.join(", ")
        );
    }
    let wanted: Vec<&Picture> = PICTURES
        .iter()
        .filter(|picture| names.is_empty() || names.iter().any(|name| name == picture.name()))
        .collect();
    let songs = Songs::write(
        &std::env::temp_dir().join(format!("guitarscore-pictures-{}", std::process::id())),
    );
    let next = AtomicUsize::new(0);
    let changed = Mutex::new(Vec::new());
    // Each picture has an app of its own, so several are taken at a time.
    std::thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| {
                while let Some(picture) = wanted.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let image = (picture.take)(&songs);
                    if picture.keep(&image, check) {
                        changed.lock().unwrap().push(picture.file);
                    }
                }
            });
        }
    });
    let _ = std::fs::remove_dir_all(&songs.folder);
    let mut changed = changed.into_inner().unwrap();
    changed.sort_unstable();
    for file in &changed {
        println!(
            "{} docs/media/{file}",
            if check { "outdated:" } else { "wrote" }
        );
    }
    println!("{} of {} pictures changed", changed.len(), wanted.len());
    if check && !changed.is_empty() {
        eprintln!("`cargo xtask pictures` takes them again");
        std::process::exit(1);
    }
}

impl Picture {
    /// What the command line calls it.
    fn name(&self) -> &'static str {
        let file = self.file.rsplit('/').next().unwrap_or(self.file);
        file.trim_end_matches(".png")
    }

    /// Writes `image` if it looks different from the file (not when only asked to `check`).
    /// Whether it does.
    fn keep(&self, image: &RgbaImage, check: bool) -> bool {
        let path = root().join("docs/media").join(self.file);
        let same = image::open(&path).is_ok_and(|old| self.same(&old.to_rgba8(), image));
        if !same && !check {
            let file = std::fs::File::create(&path)
                .unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
            let encoder = image::codecs::png::PngEncoder::new_with_quality(
                std::io::BufWriter::new(file),
                image::codecs::png::CompressionType::Best,
                image::codecs::png::FilterType::Adaptive,
            );
            // Only a picture with see-through corners needs them stored.
            let image = image::DynamicImage::ImageRgba8(image.clone());
            let clear = image.as_rgba8().unwrap().pixels().any(|p| p.0[3] < 255);
            let image = if clear { image } else { image.to_rgb8().into() };
            image
                .write_with_encoder(encoder)
                .unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
        }
        !same
    }

    /// Whether two pictures look alike. Another graphics card rounds edges differently, so a
    /// few pixels a little off count as the same.
    fn same(&self, old: &RgbaImage, new: &RgbaImage) -> bool {
        if old.dimensions() != new.dimensions() {
            return false;
        }
        let width = new.width() as f32;
        let clock = self.clock.map(|(from, to)| (from * width)..(to * width));
        let differ = old
            .enumerate_pixels()
            .zip(new.pixels())
            .filter(|((x, _, old), new)| {
                let timed = clock
                    .as_ref()
                    .is_some_and(|part| part.contains(&(*x as f32)));
                !timed && (0..4).any(|i| old.0[i].abs_diff(new.0[i]) > 40)
            })
            .count();
        differ < 12
    }
}

/// The repository's folder.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

// ---------------------------------------------------------------------------------------
// The songs, made up for the pictures.

/// The songs' files.
struct Songs {
    folder: PathBuf,
    /// "Night Train": verse, solo and chorus of one guitar.
    train: PathBuf,
    /// Its riff alone, with a few signs, and as two players changed it.
    riff: PathBuf,
    base: PathBuf,
    mine: PathBuf,
    theirs: PathBuf,
    /// A recording of "Night Train", and when its bars start.
    recording: PathBuf,
    bars: Vec<i64>,
}

type Bar = (&'static [(u8, u8)], &'static str);

/// Bars as `(string, fret)` of each beat, and the beats' length.
const RIFF: [Bar; 4] = [
    (
        &[
            (6, 0),
            (6, 0),
            (5, 2),
            (6, 0),
            (4, 2),
            (5, 2),
            (6, 3),
            (6, 2),
        ],
        "1/8",
    ),
    (
        &[
            (6, 0),
            (6, 0),
            (5, 2),
            (6, 0),
            (4, 2),
            (4, 0),
            (5, 2),
            (5, 0),
        ],
        "1/8",
    ),
    (
        &[
            (5, 3),
            (5, 3),
            (4, 2),
            (5, 3),
            (3, 0),
            (4, 2),
            (5, 3),
            (5, 2),
        ],
        "1/8",
    ),
    (
        &[
            (4, 0),
            (4, 0),
            (3, 2),
            (4, 0),
            (2, 3),
            (3, 2),
            (4, 0),
            (5, 2),
        ],
        "1/8",
    ),
];
#[rustfmt::skip]
const SOLO: [Bar; 2] = [
    (&[(2, 12), (2, 15), (1, 12), (2, 15), (2, 12), (3, 14), (2, 12), (3, 14),
       (3, 12), (4, 14), (3, 12), (4, 14), (4, 12), (5, 14), (4, 12), (4, 14)], "1/16"),
    (&[(3, 12), (3, 14), (2, 12), (2, 15), (1, 12), (1, 15), (1, 12), (2, 15),
       (1, 12), (2, 15), (2, 12), (3, 14), (2, 12), (3, 14), (3, 12), (4, 14)], "1/16"),
];
const CHORUS: [Bar; 2] = [
    (&[(5, 3), (4, 5), (3, 5), (4, 5)], "1/4"),
    (&[(6, 3), (5, 5), (4, 5), (5, 5)], "1/4"),
];
/// The tempo of each bar of the recording: a band that speeds up into the solo.
const TEMPOS: [u32; 20] = [
    118, 121, 119, 122, 123, 120, 124, 121, 126, 125, 127, 124, 121, 119, 122, 120, 118, 121, 117,
    115,
];
/// What the recording has before its first note, in microseconds.
const COUNTED_IN: i64 = 1_800_000;

impl Songs {
    fn write(folder: &Path) -> Self {
        std::fs::create_dir_all(folder).expect("a folder for the songs");
        let at = |name: &str| folder.join(name);
        let empty = root().join("testdata/basic/note_lengths.gp");

        let train: Vec<Bar> = [&RIFF[..], &RIFF, &SOLO, &SOLO]
            .concat()
            .into_iter()
            .chain(CHORUS.into_iter().cycle().take(8))
            .collect();
        let mut script = notes(&train);
        for (measure, title) in [(1, "Verse"), (9, "Solo"), (13, "Chorus")] {
            let _ = writeln!(script, "set_section measure={measure} title={title}");
        }
        edit(&empty, &at("Night Train.gp"), &script);
        edit(&empty, &at("base.gp"), &notes(&RIFF));
        edit(
            &at("base.gp"),
            &at("riff.gp"),
            "set_song_text field=title text=%%\n\
             set_song_text field=artist text=%%\n\
             set_note_effect measure=1 beat=7 string=6 effect=hammer value=true\n\
             set_note_effect measure=2 beat=5 string=4 effect=hammer value=true\n\
             set_beat_text measure=2 beat=5 text=%%build%20up",
        );
        let higher = "clear_note measure=4 beat=7 string=4\nset_fret measure=4 beat=7 string=3 fret=4\n\
                      clear_note measure=4 beat=8 string=5\nset_fret measure=4 beat=8 string=3";
        edit(
            &at("base.gp"),
            &at("mine.gp"),
            &format!("set_fret measure=2 beat=8 string=5 fret=3\n{higher} fret=4"),
        );
        edit(
            &at("base.gp"),
            &at("theirs.gp"),
            &format!("{higher} fret=7"),
        );

        let mut bars = vec![COUNTED_IN];
        for tempo in TEMPOS {
            bars.push(bars.last().unwrap() + 240_000_000 / i64::from(tempo));
        }
        record(&at("rehearsal.wav"), &train, &bars);
        Self {
            train: at("Night Train.gp"),
            riff: at("riff.gp"),
            base: at("base.gp"),
            mine: at("mine.gp"),
            theirs: at("theirs.gp"),
            recording: at("rehearsal.wav"),
            bars,
            folder: folder.to_owned(),
        }
    }
}

/// The edits that make the test song `note_lengths.gp` one guitar playing `bars`.
fn notes(bars: &[Bar]) -> String {
    let mut script = String::from(
        "set_song_text field=title text=%%Night%20Train\n\
         set_song_text field=artist text=%%Example%20Band\n\
         set_song_text field=subtitle text=%%\n\
         set_song_text field=album text=%%\n\
         rename_track name=Guitar\n\
         set_track_program program=30\n\
         set_time_signature measure=9 numerator=4 denominator=4\n",
    );
    // Its own nine bars make room for new ones.
    script.push_str(&"insert_measure measure=10\n".repeat(bars.len()));
    script.push_str(&"delete_measure measure=1\n".repeat(9));
    for (measure, (beats, duration)) in bars.iter().enumerate() {
        let measure = measure + 1;
        for (beat, (string, fret)) in beats.iter().enumerate() {
            let beat = beat + 1;
            let _ = writeln!(
                script,
                "insert_beat measure={measure} beat={beat} duration={duration}\n\
                 set_fret measure={measure} beat={beat} string={string} fret={fret}"
            );
        }
        let rest = beats.len() + 1;
        let _ = writeln!(script, "delete_beat measure={measure} beat={rest}");
    }
    script
}

/// Saves the song `from` with the commands of `script` as `to`.
fn edit(from: &Path, to: &Path, script: &str) {
    let imported = gscore_session::open(from).unwrap_or_else(|e| panic!("{}: {e}", from.display()));
    let mut editor = Editor::new(imported.song);
    for line in script.lines() {
        run(&mut editor, line);
    }
    let options = SaveOptions {
        format: FileFormat::Gp,
        allow_losses: true,
    };
    gscore_session::save(editor.song(), to, options)
        .unwrap_or_else(|e| panic!("{}: {e}", to.display()));
}

/// Applies one command line.
fn run(editor: &mut Editor, line: &str) {
    let command = parse_line(line)
        .unwrap_or_else(|e| panic!("{line}: {e}"))
        .expect("a command");
    editor
        .execute(command)
        .unwrap_or_else(|e| panic!("{line}: {e}"));
}

/// Writes `song` as if a band had played it with its bars starting at `starts`
/// (microseconds): plucked tones, as a 16-bit WAV file.
fn record(path: &Path, song: &[Bar], starts: &[i64]) {
    const RATE: f32 = 22_050.0;
    /// The strings' open notes in hertz, the highest first.
    const OPEN: [f32; 6] = [329.6, 246.9, 196.0, 146.8, 110.0, 82.4];
    let seconds = |micros: i64| micros as f32 / 1e6;
    let length = seconds(*starts.last().unwrap()) + 1.5;
    let mut sound = vec![0.0_f32; (length * RATE) as usize];
    for ((beats, _), bar) in song.iter().zip(starts.windows(2)) {
        let step = seconds(bar[1] - bar[0]) / beats.len() as f32;
        for (beat, (string, fret)) in beats.iter().enumerate() {
            let pitch = OPEN[usize::from(*string) - 1] * (f32::from(*fret) / 12.0).exp2();
            let from = ((seconds(bar[0]) + beat as f32 * step) * RATE) as usize;
            // The first beat of a bar is louder; a longer note rings longer.
            let loud = if beat == 0 { 0.5 } else { 0.3 };
            for (i, sample) in sound[from..].iter_mut().take(RATE as usize).enumerate() {
                let t = i as f32 / RATE;
                let turn = t * pitch * std::f32::consts::TAU;
                let tone = turn.sin() + 0.5 * (2.0 * turn).sin() + 0.3 * (3.0 * turn).sin();
                *sample += tone * loud * (-t * 1.6 / step).exp();
            }
        }
    }
    let data: Vec<u8> = sound
        .iter()
        .flat_map(|sample| ((sample.clamp(-1.0, 1.0) * 30_000.0) as i16).to_le_bytes())
        .collect();
    let (rate, size) = (RATE as u32, data.len() as u32);
    let mut wav = Vec::with_capacity(data.len() + 44);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(size + 36).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(b"\x02\0\x10\0data");
    wav.extend_from_slice(&size.to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).expect("the recording");
}

// ---------------------------------------------------------------------------------------
// Operating the app.

/// The app with a window of `width` by `height` points at `scale` pixels per point.
fn start(
    (width, height): (f32, f32),
    scale: f32,
    app: impl FnOnce(&egui::Context) -> GuitarScoreApp,
) -> App {
    let mut app = Harness::builder()
        .with_size(vec2(width, height))
        .with_pixels_per_point(scale)
        .with_step_dt(1.0 / 60.0)
        .wgpu()
        .build_eframe(|cc| app(&cc.egui_ctx));
    settle(&mut app);
    app
}

/// The app with `file` open.
fn open(file: &Path, width: f32, height: f32, scale: f32) -> App {
    let file = file.to_owned();
    start((width, height), scale, |ctx| {
        GuitarScoreApp::new(ctx, Some(file))
    })
}

/// The app with the song of several tracks.
fn band(width: f32, height: f32, scale: f32) -> App {
    open(&root().join(BAND), width, height, scale)
}

/// Waits until the app has nothing left to do, and a little for what fades in.
fn settle(app: &mut App) {
    let started = Instant::now();
    app.step();
    while app.state().is_busy() {
        assert!(started.elapsed() < OPEN_TIMEOUT, "the app stays busy");
        std::thread::sleep(Duration::from_millis(5));
        app.step();
    }
    app.run_steps(40);
}

fn click(app: &mut App, label: &str) {
    app.get_by_label(label).click();
    app.run_steps(20);
}

/// Chooses an entry of a menu; its label also holds the shortcut.
fn menu(app: &mut App, menu: &str, entry: &str) {
    click(app, menu);
    app.get_by_label_contains(entry).click();
    app.run_steps(20);
}

fn press(app: &mut App, modifiers: Modifiers, key: Key) {
    app.key_press_modifiers(modifiers, key);
    app.run_steps(4);
}

/// Types a letter that is also a shortcut.
fn letter(app: &mut App, key: Key, text: &str) {
    app.event(egui::Event::Text(text.to_owned()));
    press(app, Modifiers::NONE, key);
}

/// Applies a command line to the open song.
fn command(app: &mut App, line: &str) {
    let command = parse_line(line).unwrap().expect("a command");
    let editor = app.state_mut().document_mut().unwrap().editor_mut();
    editor.execute_command(command).unwrap();
}

// ---------------------------------------------------------------------------------------
// Cutting pictures out.

/// The whole window.
fn whole(app: &mut App) -> RgbaImage {
    let mut image = app
        .render()
        .unwrap_or_else(|e| panic!("cannot render: {e}"));
    // The renderer leaves a little transparency at some edges; the app has none.
    for pixel in image.pixels_mut() {
        pixel.0[3] = 255;
    }
    image
}

/// The part `rect` of the window, in points.
fn cut(app: &mut App, rect: Rect) -> RgbaImage {
    let scale = app.ctx.pixels_per_point();
    let image = whole(app);
    let rect = rect.intersect(Rect::from_min_size(
        Pos2::ZERO,
        vec2(image.width() as f32, image.height() as f32) / scale,
    ));
    let pixel = |points: f32| (points * scale).round() as u32;
    let (x, y) = (pixel(rect.left()), pixel(rect.top()));
    let (width, height) = (pixel(rect.right()) - x, pixel(rect.bottom()) - y);
    image::imageops::crop_imm(&image, x, y, width, height).to_image()
}

/// The place of the topmost window of the app.
fn window_rect(app: &App) -> Rect {
    app.ctx
        .memory(|memory| {
            let top = memory.areas().top_layer_id(Order::Middle)?;
            memory.area_rect(top.id)
        })
        .expect("an open window")
}

/// The topmost window, without the empty room some leave at their end.
fn window(app: &mut App) -> RgbaImage {
    let rect = window_rect(app);
    let image = cut(app, rect);
    // Inside the window's outline, and beside the corner that resizes it.
    let corner = (20.0 * app.ctx.pixels_per_point()) as u32;
    let plain = |y: u32| {
        let first = image.get_pixel(4, y);
        (4..image.width() - corner).all(|x| image.get_pixel(x, y) == first)
    };
    let last = (0..image.height() - 4).rev().find(|y| !plain(*y));
    let margin = (16.0 * app.ctx.pixels_per_point()) as u32;
    let height = (last.unwrap_or(image.height()) + margin).min(image.height());
    image::imageops::crop_imm(&image, 0, 0, image.width(), height).to_image()
}

/// The place of a panel, by its name in the app.
fn panel_rect(app: &App, name: &str) -> Rect {
    let id = app
        .ctx
        .viewport_id()
        .root_ui_id()
        .with_salt(egui::IdSalt::new(name));
    egui::containers::panel::PanelState::load(&app.ctx, id)
        .unwrap_or_else(|| panic!("no panel {name}"))
        .outer_rect
}

/// The place of the track grid or its mixer: between the side panels or the sync strip and
/// the status bar.
fn grid_rect(app: &App) -> Rect {
    let status = panel_rect(app, "status");
    let above = if app.state().view().show_sync_strip {
        panel_rect(app, "media_strip")
    } else {
        panel_rect(app, "edit_palette")
    };
    Rect::from_min_max(pos2(0.0, above.bottom()), status.right_top())
}

fn rect_of(app: &App, label: &str) -> Rect {
    app.get_all_by_label(label).next().expect("a label").rect()
}

/// The place of the lists open above the windows.
fn open_lists(app: &App) -> Rect {
    app.ctx
        .memory(|memory| {
            memory
                .layer_ids()
                .filter(|layer| layer.order == Order::Foreground)
                .filter(|layer| memory.areas().is_visible(layer))
                .filter_map(|layer| memory.area_rect(layer.id))
                .reduce(Rect::union)
        })
        .expect("an open list")
}

/// Clicks `label`, which opens a list, and takes every list that is open. `above` more
/// points show the control it belongs to.
fn opened_list(app: &mut App, label: &str, above: f32) -> RgbaImage {
    app.get_by_label_contains(label).click();
    app.run_steps(20);
    let mut rect = open_lists(app);
    if above > 0.0 {
        rect = rect.union(rect_of(app, label).expand2(vec2(above, 10.0)));
    }
    cut(app, rect.expand(2.0))
}

/// Draws over the next pictures of `app`.
fn draw(app: &mut App, paint: impl FnOnce(&egui::Painter)) {
    let layer = egui::LayerId::new(Order::Debug, egui::Id::unique("pictures"));
    paint(&app.ctx.layer_painter(layer));
    app.step();
}

/// A numbered mark, for the table below the picture.
fn mark(painter: &egui::Painter, at: Pos2, number: usize, radius: f32) {
    painter.circle(
        at,
        radius,
        Color32::from_rgb(214, 40, 60),
        Stroke::new(radius / 8.0, Color32::WHITE),
    );
    let font = FontId::proportional(radius * 1.3);
    let text = number.to_string();
    // Twice, a hair apart: the app's font has no bold face here.
    for shift in [-0.25, 0.25] {
        let at = at + vec2(shift, 0.0);
        painter.text(
            at,
            Align2::CENTER_CENTER,
            &text,
            font.clone(),
            Color32::WHITE,
        );
    }
}

// ---------------------------------------------------------------------------------------
// The pictures.

fn practice(drawer: bool) -> RgbaImage {
    // The desktop's title bar is above the phone's part of the window.
    let mut app = band(390.0, 810.0, 2.0);
    app.state_mut().set_practice_view(PracticeChoice::On);
    app.run_steps(20);
    if drawer {
        click(&mut app, "More controls");
        app.remove_cursor();
        app.run_steps(20);
    }
    let bar = panel_rect(&app, "practice_title_bar");
    let screen = Rect::from_min_max(bar.left_bottom(), app.ctx.content_rect().max);
    phone(&cut(&mut app, screen))
}

/// `screen` (at two pixels per point) as a phone shows it: with a phone's strips above and
/// below, round corners, and a frame around it. Outside it is see-through.
fn phone(screen: &RgbaImage) -> RgbaImage {
    /// The strips above and below the app, and the frame.
    const ABOVE: u32 = 96;
    const BELOW: u32 = 44;
    const FRAME: u32 = 22;
    const EDGE: f32 = 3.0;
    /// The screen's corners.
    const ROUND: f32 = 92.0;
    let body = image::Rgba([22, 23, 26, 255]);
    let edge = image::Rgba([92, 96, 104, 255]);
    // The strips are colored as the app's own bar at the bottom.
    let bar = *screen.get_pixel(4, screen.height() - 4);
    let light = image::Rgba([226, 228, 232, 255]);
    let (wide, high) = (screen.width(), screen.height() + ABOVE + BELOW);
    let mut picture = RgbaImage::new(wide + 2 * FRAME, high + 2 * FRAME);
    let mut shown = RgbaImage::from_pixel(wide, high, bar);
    image::imageops::replace(&mut shown, screen, 0, i64::from(ABOVE));
    let all = Rect::from_min_size(
        Pos2::ZERO,
        vec2(picture.width() as f32, picture.height() as f32),
    );
    let glass = all.shrink(FRAME as f32);
    let middle = all.center().x;
    let camera = Rect::from_center_size(pos2(middle, glass.top() + 48.0), vec2(196.0, 50.0));
    let home = Rect::from_center_size(pos2(middle, glass.bottom() - 20.0), vec2(260.0, 9.0));
    for (x, y, pixel) in picture.enumerate_pixels_mut() {
        let at = pos2(x as f32 + 0.5, y as f32 + 0.5);
        let mut color = image::Rgba([edge.0[0], edge.0[1], edge.0[2], 0]);
        let outer = ROUND + FRAME as f32;
        blend(&mut color, edge, inside(all, outer, at));
        blend(&mut color, body, inside(all.shrink(EDGE), outer - EDGE, at));
        if glass.contains(at) {
            let own = *shown.get_pixel(x - FRAME, y - FRAME);
            blend(&mut color, own, inside(glass, ROUND, at));
        }
        blend(&mut color, body, inside(camera, 25.0, at));
        blend(&mut color, light, inside(home, 4.5, at));
        *pixel = color;
    }
    picture
}

/// How much of the pixel at `at` is in `rect` with round corners: 0 to 1.
fn inside(rect: Rect, round: f32, at: Pos2) -> f32 {
    let core = rect.shrink(round);
    let nearest = pos2(
        at.x.clamp(core.left(), core.right()),
        at.y.clamp(core.top(), core.bottom()),
    );
    (round - at.distance(nearest) + 0.5).clamp(0.0, 1.0)
}

/// Lays `over` on `under`, as much of it as `share` says.
fn blend(under: &mut image::Rgba<u8>, over: image::Rgba<u8>, share: f32) {
    for (own, new) in under.0.iter_mut().zip(over.0) {
        *own = (f32::from(*own) * (1.0 - share) + f32::from(new) * share).round() as u8;
    }
}

fn overview() -> RgbaImage {
    let mut app = band(1440.0, 900.0, 1.5);
    let palette = panel_rect(&app, "edit_palette");
    let track = panel_rect(&app, "track_panel");
    let grid = grid_rect(&app);
    let bar = rect_of(&app, "Score view");
    let middle = (palette.right() + track.left()) / 2.0;
    let marks = [
        pos2(bar.right() + 25.0, bar.center().y),
        pos2(palette.right() - 24.0, palette.top() + 200.0),
        pos2(middle, palette.top() + 95.0),
        pos2(track.right() - 55.0, track.top() + 185.0),
        pos2(grid.right() - 360.0, grid.center().y),
    ];
    draw(&mut app, |painter| {
        for (i, at) in marks.into_iter().enumerate() {
            mark(painter, at, i + 1, 19.0);
        }
    });
    whole(&mut app)
}

fn palette() -> RgbaImage {
    // High enough for every section.
    let mut app = band(1440.0, 1800.0, 1.5);
    let panel = panel_rect(&app, "edit_palette");
    let last = app
        .root()
        .children_recursive()
        .filter(|node| node.accesskit_node().raw_bounds().is_some())
        .map(|node| node.rect())
        .filter(|rect| panel.contains_rect(*rect) && rect.height() < 60.0)
        .fold(panel.top(), |last, rect| last.max(rect.bottom()));
    cut(&mut app, panel.with_max_y(last + 12.0))
}

fn score() -> RgbaImage {
    let mut app = band(1440.0, 900.0, 1.5);
    // The first line of the page, between the title and the next line.
    cut(
        &mut app,
        Rect::from_min_max(pos2(285.0, 268.0), pos2(1125.0, 482.0)),
    )
}

fn tracks() -> RgbaImage {
    let mut app = band(1440.0, 900.0, 1.5);
    let grid = grid_rect(&app);
    cut(&mut app, grid.with_max_x(grid.left() + 740.0))
}

fn mixer() -> RgbaImage {
    let mut app = band(1440.0, 900.0, 1.5);
    app.state_mut().view_mut().grid_mixer = true;
    app.run_steps(20);
    let mixer = grid_rect(&app);
    cut(&mut app, mixer)
}

fn stems(songs: &Songs) -> RgbaImage {
    let mut app = open(&songs.train, 1100.0, 800.0, 2.0);
    let names = ["Rhythm guitar", "Lead guitar", "Bass", "Drums"];
    let editor = app.state_mut().document_mut().unwrap().editor_mut();
    for track in 0..names.len() - 1 {
        let track = TrackIndex::new(track);
        editor
            .execute_command(Command::DuplicateTrack { track })
            .unwrap();
    }
    for (track, name) in names.iter().enumerate() {
        let (track, name) = (TrackIndex::new(track), (*name).to_owned());
        editor
            .execute_command(Command::RenameTrack { track, name })
            .unwrap();
    }
    let track = TrackIndex::new(1);
    editor
        .execute_command(Command::SetTrackReverb { track, reverb: 40 })
        .unwrap();
    app.run_steps(20);
    menu(&mut app, "File", "Export");
    click(&mut app, "Stems (WAV)…");
    for name in &names[..3] {
        click(&mut app, &format!("Channels of {name}"));
        click(&mut app, "Mono");
    }
    let field = "File name of Lead guitar";
    click(&mut app, field);
    press(&mut app, Modifiers::COMMAND, Key::A);
    app.get_by_label(field).type_text("Solo guitar");
    app.hover_at(pos2(5.0, 795.0));
    app.run_steps(30);
    window(&mut app)
}

fn shortcuts(songs: &Songs) -> RgbaImage {
    let mut app = open(&songs.train, 1000.0, 700.0, 2.0);
    menu(&mut app, "File", "Settings…");
    click(&mut app, "Editor");
    app.get_by_label("Edit shortcuts…").scroll_to_me();
    app.run_steps(20);
    click(&mut app, "Edit shortcuts…");
    click(&mut app, "Filter shortcuts");
    app.get_by_label("Filter shortcuts").type_text("slide");
    app.run_steps(20);
    let change = |app: &mut App, row: usize| {
        app.query_all_by_label("Change").nth(row).unwrap().click();
        app.run_steps(20);
    };
    // One shortcut changed, one just being changed.
    change(&mut app, 2);
    press(&mut app, Modifiers::COMMAND | Modifiers::ALT, Key::I);
    app.run_steps(20);
    change(&mut app, 4);
    window(&mut app)
}

fn history(songs: &Songs) -> RgbaImage {
    let mut app = open(&songs.train, 1000.0, 700.0, 2.0);
    // The history has times to the second: a little pause makes them differ.
    let pause = || std::thread::sleep(Duration::from_millis(1100));
    let none = Modifiers::NONE;
    for _ in 0..5 {
        press(&mut app, none, Key::ArrowDown);
    }
    letter(&mut app, Key::P, "p");
    pause();
    press(&mut app, none, Key::ArrowRight);
    letter(&mut app, Key::Num3, "3");
    pause();
    letter(&mut app, Key::V, "v");
    pause();
    press(&mut app, none, Key::ArrowRight);
    press(&mut app, none, Key::Delete);
    pause();
    press(&mut app, Modifiers::COMMAND, Key::Insert);
    pause();
    press(&mut app, Modifiers::SHIFT, Key::ArrowRight);
    press(&mut app, Modifiers::SHIFT, Key::ArrowRight);
    press(&mut app, Modifiers::ALT | Modifiers::SHIFT, Key::ArrowUp);
    pause();
    letter(&mut app, Key::P, "p");
    for _ in 0..2 {
        press(&mut app, Modifiers::COMMAND, Key::Z);
    }
    app.state_mut().open_history();
    app.run_steps(20);
    window(&mut app)
}

fn design_mode(songs: &Songs) -> RgbaImage {
    let mut app = open(&songs.riff, 1400.0, 860.0, 2.0);
    app.state_mut().view_mut().design_mode = true;
    app.run_steps(30);
    // A text moved by hand.
    let text = app
        .get_all_by_label_contains("Text of beat")
        .next()
        .unwrap()
        .rect();
    let (from, by) = (text.center(), vec2(50.0, -16.0));
    app.drag_at(from);
    app.step();
    for part in [0.5, 1.0, 1.0] {
        app.hover_at(from + by * part);
        app.step();
    }
    app.drop_at(from + by);
    app.run_steps(30);
    // The line's own buttons are at its right end, the tab's lowest string below them.
    let end = rect_of(&app, "One bar more on this line");
    let page = pos2(end.right() - 800.0, end.top() - 40.0);
    cut(
        &mut app,
        Rect::from_min_max(page, pos2(end.right() + 8.0, end.bottom() + 162.0)),
    )
}

/// Four bars per line, two in the solo.
const LINES: [&str; 2] = [
    "set_line_rules for=track1 bars=4",
    "set_section_line_rules for=track1 measure=9 bars=2 start=line",
];

fn layout_manager(songs: &Songs) -> RgbaImage {
    let mut app = open(&songs.train, 1400.0, 860.0, 1.5);
    app.state_mut().open_score_views();
    app.run_steps(30);
    for line in LINES {
        command(&mut app, line);
    }
    app.run_steps(60);
    window(&mut app)
}

fn layout_page(songs: &Songs) -> RgbaImage {
    use gscore_layout::{Fonts, LayoutOptions, MusicFontChoice, PdfFonts, Theme};
    let mut editor = Editor::new(gscore_session::open(&songs.train).unwrap().song);
    // The page starts with the music.
    let untitled = ["title", "artist"].map(|field| format!("set_song_text field={field} text=%%"));
    for line in untitled.iter().map(String::as_str).chain(LINES) {
        run(&mut editor, line);
    }
    let song = editor.song();
    let music = MusicFontChoice::Bravura;
    let fonts = Fonts::with_music(music).unwrap();
    let options = LayoutOptions::default()
        .with_page_setup(&song.page_setup())
        .on_pages();
    let track = TrackIndex::new(0);
    let layout = gscore_layout::layout_tracks(song, &[track], track, &options, &fonts).unwrap();
    let png = gscore_layout::page_to_png(
        &layout,
        0,
        &Theme::LIGHT,
        options.staff_space_mm,
        150.0,
        false,
        &PdfFonts::with_music(music),
    )
    .unwrap();
    let page = image::load_from_memory(&png).unwrap().to_rgba8();
    // The music without the paper around it, in a thin frame.
    let (mut left, mut top, mut right, mut bottom) = (page.width(), page.height(), 0, 0);
    let music_end = page.height() * 93 / 100;
    for (x, y, pixel) in page.enumerate_pixels() {
        if pixel.0[0] < 200 && y < music_end {
            (left, right) = (left.min(x), right.max(x));
            (top, bottom) = (top.min(y), bottom.max(y));
        }
    }
    let margin = 22;
    let (width, height) = (right - left + 2 * margin, bottom - top + 2 * margin);
    let part = image::imageops::crop_imm(&page, left - margin, top - margin, width, height);
    let mut framed =
        RgbaImage::from_pixel(width + 4, height + 4, image::Rgba([190, 190, 190, 255]));
    image::imageops::replace(&mut framed, &part.to_image(), 2, 2);
    framed
}

fn compare(songs: &Songs) -> RgbaImage {
    let (before, after) = (songs.base.clone(), songs.mine.clone());
    let mut app = start((1200.0, 640.0), 1.5, move |ctx| {
        let mut app = GuitarScoreApp::new(ctx, None);
        let names = Some(("before".to_owned(), "after".to_owned()));
        app.open_diff(before, after, names, ctx);
        app
    });
    whole(&mut app)
}

fn merge(songs: &Songs) -> RgbaImage {
    let files = [&songs.base, &songs.mine, &songs.theirs].map(Clone::clone);
    let merged = songs.folder.join("song.gp");
    let mut app = start((1200.0, 700.0), 1.5, move |ctx| {
        let mut app = GuitarScoreApp::new(ctx, None);
        let [base, mine, theirs] = files;
        app.open_merge(base, mine, theirs, merged, ctx);
        app
    });
    app.get_by_label_contains("Theirs for conflict 0").click();
    settle(&mut app);
    whole(&mut app)
}

/// A video that is loaded and paused: no player runs here.
#[derive(Debug)]
struct Paused(i64);

impl VideoPlayer for Paused {
    fn available(&self) -> bool {
        true
    }
    fn show(&mut self, _id: &str, _rect: Rect, _zoom: f32) {}
    fn hide(&mut self) {}
    fn remove(&mut self) {}
    fn seek(&mut self, micros: i64) {
        self.0 = micros;
    }
    fn call(&mut self, _name: &str, _args: &[f64]) {}
    fn status(&mut self) -> VideoStatus {
        VideoStatus {
            ready: true,
            state: "paused".to_owned(),
            micros: self.0,
            ..VideoStatus::default()
        }
    }
}

/// "Night Train" in time with its recording and a video.
fn synced(songs: &Songs, width: f32, height: f32) -> App {
    let mut app = open(&songs.train, width, height, 2.0);
    app.state_mut().view_mut().show_sync_strip = true;
    app.state_mut()
        .set_video_player(Some(Box::new(Paused(20_080_000))));
    // The solo's first bar was set by hand.
    let points: Vec<serde_json::Value> = (0..TEMPOS.len())
        .map(|bar| serde_json::json!({"measure": bar, "media_micros": songs.bars[bar], "auto": bar != 8}))
        .collect();
    let state = serde_json::json!({
        "source": {"kind": "local", "path": songs.recording.to_string_lossy(), "name": "rehearsal.wav"},
        "points": points,
        "videos": [{"video": "aB3_dE5-gH7", "title": "Night Train (live)", "offset_micros": 2_400_000}],
    });
    let editor = app.state_mut().document_mut().unwrap().editor_mut();
    let state = Some(state.to_string());
    editor
        .execute_command(Command::SetSongMedia { state })
        .unwrap();
    settle(&mut app);
    settle(&mut app);
    if app.query_by_label("Close Notifications").is_some() {
        click(&mut app, "Close Notifications");
    }
    app
}

/// Stands in for the video's picture.
fn video(painter: &egui::Painter, rect: Rect) {
    let ink = Color32::from_rgb(205, 215, 230);
    painter.rect_filled(rect, 0.0, Color32::from_rgb(38, 52, 72));
    let c = rect.center() - vec2(0.0, 10.0);
    let corners = [
        c + vec2(-12.0, -16.0),
        c + vec2(-12.0, 16.0),
        c + vec2(17.0, 0.0),
    ];
    painter.add(egui::Shape::convex_polygon(
        corners.to_vec(),
        ink,
        Stroke::NONE,
    ));
    let font = FontId::proportional(15.0);
    painter.text(
        c + vec2(0.0, 34.0),
        Align2::CENTER_CENTER,
        "your video",
        font,
        ink,
    );
}

fn sync_strip(songs: &Songs) -> RgbaImage {
    let mut app = synced(songs, 1080.0, 860.0);
    // The strip a little higher.
    let edge = rect_of(&app, "Resize the sync strip").center();
    app.hover_at(edge);
    app.step();
    app.drag_at(edge);
    app.step();
    for up in [20.0, 45.0, 45.0] {
        app.hover_at(edge - vec2(0.0, up));
        app.step();
    }
    app.drop_at(edge - vec2(0.0, 45.0));
    app.run_steps(20);
    // The recording is heard with the video.
    click(&mut app, "Recording");
    let wave = rect_of(&app, "Sync waveform").center();
    app.hover_at(wave + vec2(140.0, 12.0));
    app.run_steps(60);
    let strip = panel_rect(&app, "media_strip");
    let grid = grid_rect(&app);
    let over = |app: &App, label: &str| pos2(rect_of(app, label).center().x, strip.top() - 14.0);
    let shown = rect_of(&app, "Sync strip");
    let marks = [
        over(&app, "Video source"),
        over(&app, "Add sync point"),
        over(&app, "Sync Automatically"),
        over(&app, "Steady tempo"),
        over(&app, "Transpose the audio"),
        pos2(shown.left() - 18.0, shown.center().y),
    ];
    let back = rect_of(&app, "Back 10 seconds");
    let picture = Rect::from_min_max(
        pos2(back.left() - 12.0, grid.top() + 2.0),
        pos2(grid.right() - 1.0, back.top() - 10.0),
    );
    let fill = app.ctx.global_style().visuals.panel_fill;
    let above = Rect::from_min_max(pos2(0.0, strip.top() - 30.0), strip.right_top());
    draw(&mut app, |painter| {
        painter.rect_filled(above, 0.0, fill);
        video(painter, picture);
        for (i, at) in marks.into_iter().enumerate() {
            mark(painter, at, i + 1, 12.0);
        }
    });
    cut(&mut app, above.union(strip).union(grid))
}

fn sync_video(songs: &Songs) -> RgbaImage {
    let mut app = synced(songs, 1080.0, 860.0);
    let editor = app.state_mut().document_mut().unwrap().editor_mut();
    let mut cursor = editor.cursor();
    cursor.measure = MeasureIndex::new(8);
    editor.set_cursor(cursor);
    app.run_steps(10);
    click(&mut app, "Sync Video…");
    app.hover_at(pos2(300.0, 300.0));
    app.run_steps(30);
    let window = window_rect(&app);
    let ruler = rect_of(&app, "Back ten seconds");
    let picture = Rect::from_min_max(
        window.left_top() + vec2(16.0, 52.0),
        pos2(window.right() - 16.0, ruler.top() - 40.0),
    );
    draw(&mut app, |painter| video(painter, picture));
    cut(&mut app, window)
}
