//! `cargo run -p gscore-web --example web_snapshot -- URL SECONDS OUT.rgba [SCRIPT]`: opens
//! `URL` off screen (no window), runs `SCRIPT` in it after a second, waits `SECONDS`,
//! prints the page's console and writes its last picture as raw RGBA (the size on stdout).
//! A check of the bundled Chromium without the app. `GSCORE_WEB_SIZE=WxH` sets the page's
//! size (640x360 otherwise), `GSCORE_WEB_SCALE=2` its pixels per logical pixel (1).

use std::time::{Duration, Instant};

fn main() -> std::process::ExitCode {
    if let Some(code) = gscore_web::run_helper_process() {
        return std::process::ExitCode::from(u8::try_from(code).unwrap_or(1));
    }
    env_logger_free_stderr();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(url), Some(seconds), Some(out)) = (args.first(), args.get(1), args.get(2)) else {
        eprintln!("usage: web_snapshot URL SECONDS OUT.rgba [SCRIPT]");
        return std::process::ExitCode::from(2);
    };
    let seconds: f64 = seconds.parse().unwrap_or(5.0);
    // `GSCORE_WEB_SIZE=1920x1080`: another page size than 640×360.
    let size = std::env::var("GSCORE_WEB_SIZE")
        .ok()
        .and_then(|size| {
            let (width, height) = size.split_once('x')?;
            Some((width.parse().ok()?, height.parse().ok()?))
        })
        .unwrap_or((640, 360));
    let cache = std::env::temp_dir().join("gscore-web-snapshot");
    let view = match gscore_web::WebView::open(
        url,
        &["youtube.com", "google.com"],
        size,
        std::env::var("GSCORE_WEB_SCALE")
            .ok()
            .and_then(|scale| scale.parse().ok())
            .unwrap_or(1.0),
        Some(&cache),
    ) {
        Ok(view) => view,
        Err(error) => {
            eprintln!("{error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let start = Instant::now();
    let mut scripted = false;
    while start.elapsed().as_secs_f64() < seconds {
        gscore_web::pump();
        for line in view.take_console() {
            println!("console: {line}");
        }
        if !scripted && start.elapsed() > Duration::from_secs(1) {
            scripted = true;
            if let Some(script) = args.get(3) {
                view.run_script(script);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let picture = view.picture();
    println!(
        "picture {}x{} (paint {})",
        picture.width, picture.height, picture.serial
    );
    let _ = std::fs::write(out, picture.rgba.as_slice());
    drop(view);
    for _ in 0..50 {
        gscore_web::pump();
        std::thread::sleep(Duration::from_millis(10));
    }
    gscore_web::shut_down();
    std::process::ExitCode::SUCCESS
}

/// The crate's log lines to stderr (no logger crate for one example).
fn env_logger_free_stderr() {
    struct Stderr;
    impl log::Log for Stderr {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record<'_>) {
            if record.target().starts_with("gscore") {
                eprintln!("{}: {}", record.level(), record.args());
            }
        }
        fn flush(&self) {}
    }
    static LOGGER: Stderr = Stderr;
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(log::LevelFilter::Info);
}
