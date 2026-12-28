//! How loud each drum of a kit file is beside the SoundFont's own: for matching a new kit's
//! levels. Prints JSON: by MIDI key, how many dB to add to the kit's drum.
//!
//! `cargo run -p gscore-audio --example drum_levels -- FONT.sf2 KIT.gsdk`

use std::path::Path;
use std::sync::Arc;

use gscore_audio::{DrumKit, SoundBank, SynthEngine};
use gscore_play::{Channel, MidiEvent};

const RATE: u32 = 48_000;

/// The loudness of one hit (LUFS), listened to for a second.
fn level(bank: &SoundBank, key: u8) -> Result<f64, String> {
    let mut engine = SynthEngine::new(bank, RATE).map_err(|e| e.to_string())?;
    engine.send_event(MidiEvent::NoteOn {
        channel: Channel::PERCUSSION,
        key,
        velocity: 111,
    });
    let frames = RATE as usize;
    let (mut left, mut right) = (vec![0.0; frames], vec![0.0; frames]);
    engine.render(&mut left, &mut right);
    let loudness = gscore_audio::integrated_loudness(&left, &right, RATE);
    Ok(f64::from(loudness.unwrap_or(-99.0)))
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [font, kit] = args.as_slice() else {
        return Err("give a SoundFont and a kit file".to_owned());
    };
    let own = SoundBank::open(Path::new(font)).map_err(|e| e.to_string())?;
    let kit = Arc::new(DrumKit::open(Path::new(kit)).map_err(|e| e.to_string())?);
    let with_kit = own.clone().with_kit(Some(Arc::clone(&kit)));
    let mut lines = Vec::new();
    for key in (35..=59).filter(|key| kit.has(*key)) {
        let (font, kit) = (level(&own, key)?, level(&with_kit, key)?);
        eprintln!("{key}: SoundFont {font:.1}, kit {kit:.1}");
        lines.push(format!("\"{key}\": {:.2}", font - kit));
    }
    println!("{{{}}}", lines.join(", "));
    Ok(())
}
