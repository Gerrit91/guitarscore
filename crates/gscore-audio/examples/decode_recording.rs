//! Decodes a recording as the app does and prints what it found and how long it took:
//! `cargo run --release -p gscore-audio --example decode_recording -- FILE`.

fn main() {
    let Some(path) = std::env::args_os().nth(1) else {
        eprintln!("usage: decode_recording FILE");
        std::process::exit(2);
    };
    let start = std::time::Instant::now();
    match gscore_audio::decode_recording(std::path::Path::new(&path), &|| false) {
        Ok(recording) => println!(
            "{} Hz, {} channel(s), {:.1} s, {} overview entries, {} damaged packets, decoded in {:.2} s",
            recording.sample_rate(),
            recording.channels(),
            recording.duration_micros() as f64 / 1e6,
            recording.peaks().len(),
            recording.damaged(),
            start.elapsed().as_secs_f64()
        ),
        Err(error) => {
            eprintln!("{error}");
            std::process::exit(1);
        }
    }
}
