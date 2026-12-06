//! Renders the app offscreen to a PNG, with no window and no focus stealing (AGENTS.md
//! "Verify UI changes visually"):
//!
//! ```text
//! cargo run -p gscore-app --example snapshot -- <file> <out.png> [--dark] [--track N] [--zoom Z] [--size WxH] [--settings] [--history] [--mixer] [--new-track] [--practice] [--scale S] [--click LABEL]...
//! ```

// An example is a small tool: failing loudly with a message is fine here.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::arithmetic_side_effects,
    unused_crate_dependencies
)]

use std::path::PathBuf;
use std::time::{Duration, Instant};

use clap::Parser;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use gscore_app::{GuitarScoreApp, PracticeChoice, ThemeChoice};

/// How long to wait for the file to open.
const OPEN_TIMEOUT: Duration = Duration::from_secs(30);

/// What the command line asked for.
#[derive(Debug, Parser)]
#[command(
    name = "snapshot",
    about = "Render the app offscreen to a PNG (no window, no focus stealing)"
)]
struct Cli {
    /// The Guitar Pro file to open
    #[arg(value_name = "FILE")]
    file: PathBuf,
    /// The PNG to write
    #[arg(value_name = "OUT")]
    out: PathBuf,
    /// Use the dark theme
    #[arg(long)]
    dark: bool,
    /// The track to show (1-based)
    #[arg(long, value_name = "N", default_value_t = 1)]
    track: usize,
    /// The zoom
    #[arg(long, value_name = "Z", default_value_t = 1.0)]
    zoom: f32,
    /// The window size
    #[arg(long, value_name = "WxH", default_value = "1100x800", value_parser = parse_size)]
    size: Size,
    /// Open the settings window
    #[arg(long)]
    settings: bool,
    /// Open the history window, after a few edits
    #[arg(long)]
    history: bool,
    /// Show the grid's mixer
    #[arg(long)]
    mixer: bool,
    /// Open the new-track dialog
    #[arg(long)]
    new_track: bool,
    /// Turn the practice view on
    #[arg(long)]
    practice: bool,
    /// The pixels-per-point scale
    #[arg(long, value_name = "S", default_value_t = 1.0)]
    scale: f32,
    /// Click the widget with this accessibility label before the picture (may be repeated)
    #[arg(long = "click", value_name = "LABEL")]
    clicks: Vec<String>,
}

/// The window size, from `--size WIDTHxHEIGHT`.
#[derive(Debug, Clone, Copy)]
struct Size {
    width: f32,
    height: f32,
}

fn parse_size(text: &str) -> Result<Size, String> {
    let (width, height) = text
        .split_once('x')
        .ok_or_else(|| format!("`{text}` is not WIDTHxHEIGHT"))?;
    let width = width
        .trim()
        .parse()
        .map_err(|_| format!("`{text}` has no width"))?;
    let height = height
        .trim()
        .parse()
        .map_err(|_| format!("`{text}` has no height"))?;
    Ok(Size { width, height })
}

fn main() {
    let Cli {
        file,
        out,
        dark,
        track,
        zoom,
        size,
        settings,
        history,
        mixer,
        new_track,
        practice,
        scale,
        clicks,
    } = Cli::parse();

    let mut harness = Harness::builder()
        .with_size(egui::vec2(size.width, size.height))
        .with_pixels_per_point(scale)
        .wgpu()
        .build_eframe(|cc| GuitarScoreApp::new(&cc.egui_ctx, Some(file.clone())));
    let started = Instant::now();
    while harness.state().is_busy() {
        assert!(started.elapsed() < OPEN_TIMEOUT, "opening timed out");
        harness.step();
        std::thread::sleep(Duration::from_millis(10));
    }
    if history {
        // A few edits, the last one undone, so the history shows every kind of row.
        for label in ["1/8", "Rest", "1/4"] {
            harness.get_by_label(label).click();
            harness.run();
        }
        harness.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
        harness.run();
    }
    {
        let app = harness.state_mut();
        {
            let view = app.view_mut();
            view.theme = if dark {
                ThemeChoice::Dark
            } else {
                ThemeChoice::Light
            };
            view.set_zoom(zoom);
            view.grid_mixer = mixer;
        }
        app.set_shown_track(track.saturating_sub(1));
        if settings {
            app.open_settings();
        }
        if history {
            app.open_history();
        }
        if new_track {
            app.open_new_track();
        }
        if practice {
            app.set_practice_view(PracticeChoice::On);
        }
    }
    harness.run();
    // Widgets to click before the picture, by accessibility label (opens a dialog).
    for label in &clicks {
        harness.get_by_label(label).click();
        harness.run();
    }
    if let Some(notice) = harness.state().notice() {
        eprintln!("notice: {notice}");
    }
    let image = harness
        .render()
        .unwrap_or_else(|e| panic!("cannot render: {e}"));
    image
        .save(&out)
        .unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
    println!("wrote {}", out.display());
}
