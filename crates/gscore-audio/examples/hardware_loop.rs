//! Plays two tracks through a real interface, the second one through a hardware loop, after
//! measuring the loop's delay. For checks by ear or with a recording of the outputs: left is
//! the dry track, right what came back, and both must start together.
//! `cargo run -p gscore-audio --example hardware_loop -- OUTPUT-ID SEND RETURN [STARTS]`

#![allow(unused_crate_dependencies)]

use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use gscore_audio::hardware_loop::{LoopChannels, LoopMode, LoopRoute};
use gscore_audio::loop_board::LoopBoard;
use gscore_audio::{ChainKnobs, SynthPlayer, testing::sine_soundfont};
use gscore_guitar::{BlockKind, ChainSpec, External};
use gscore_model::TrackIndex;
use gscore_model::testing::{TestNote, song_with_notes_on_tracks};
use gscore_play::{Player, Sequence};

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let output = args.next().ok_or("an output's id")?;
    let send = args.next().ok_or("the send's channel")?.parse()?;
    let back = args.next().ok_or("the return's channel")?.parse()?;
    let starts = args.next().map_or(Ok(1), |text| text.parse())?;
    let route = LoopRoute {
        send: LoopChannels::Mono(send),
        back: Some(LoopChannels::Mono(back)),
    };
    let mut song = song_with_notes_on_tracks(2, &[(1, &[TestNote::new(3, 2)])])?;
    let _ = song.set_track_pan(TrackIndex::new(0), 0)?;
    let _ = song.set_track_pan(TrackIndex::new(1), 127)?;
    let font = std::env::temp_dir().join(format!("gscore-loop-{}.sf2", std::process::id()));
    std::fs::write(&font, sine_soundfont("Test Sine"))?;
    let mut delay = None;
    for start in 1..=starts {
        let board = Arc::new(LoopBoard::default());
        let mut player = SynthPlayer::start_with_loops(
            &font,
            None,
            Some(output.clone()),
            Some(Arc::clone(&board)),
        )?;
        while player.is_loading() {
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("start {start}: {:?} {:?}", board.status(), board.no_input());
        board.measure(route)?;
        let found = loop {
            if let Some(found) = board.take_measured() {
                break found?;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        println!("  measured {found:?}");
        // The first start's delay stays, as in the app.
        let ms = *delay.get_or_insert(found.frames as f32 * 1000.0 / found.rate as f32);
        board.set(0, Some(route), ms);
        let mut spec = ChainSpec::default();
        if let Some(place) = spec.blocks.first_mut() {
            let source = board.source(0, LoopMode::Return, Arc::default());
            *place = Some(BlockKind::External(External(source)));
        }
        player.load(Arc::new(Sequence::new(&song, None)?))?;
        player.set_chain(1, spec, ChainKnobs::default())?;
        std::thread::sleep(Duration::from_millis(300));
        // The first round lines the loop up, the second one is a clean start.
        for _ in 0..2 {
            player.play()?;
            std::thread::sleep(Duration::from_millis(900));
            player.stop()?;
            std::thread::sleep(Duration::from_millis(900));
        }
        println!("  down {}, error {:?}", board.is_down(0), player.error());
    }
    std::fs::remove_file(&font)?;
    Ok(())
}
