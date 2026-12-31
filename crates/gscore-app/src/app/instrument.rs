//! The instrument symbols a track can have: which one a track shows, and how each is drawn
//! with the painter (GuitarScore's own work, like the other icons).
//!
//! The symbol is a display choice (`gscore_model::InstrumentSymbol`); it does not change the
//! played sound. A track without a chosen symbol gets one derived from its GP7 instrument
//! type and General MIDI program.

use egui::{Color32, Painter, Rect};
use gscore_model::{InstrumentKind, InstrumentSymbol, Song, TrackIndex, TrackSound, TrackView};

mod outlines;

use super::vector_icon;

/// The symbol of `track`: the one the user chose, else one derived from its instrument type
/// and the program of `sound`.
pub(crate) fn derived(track: &TrackView<'_>, sound: Option<TrackSound>) -> InstrumentSymbol {
    if let Some(symbol) = track.symbol() {
        return symbol;
    }
    let drums = track.is_percussion() || track.instrument_kind() == InstrumentKind::Drums;
    if let Some(sound) = sound
        && let Some(symbol) =
            super::instruments::program_symbol(sound.program, drums, track.string_count())
    {
        return symbol;
    }
    if drums {
        return InstrumentSymbol::Drums;
    }
    let name = track
        .instrument_name()
        .unwrap_or_default()
        .to_ascii_lowercase();
    // Some imports supply only the instrument name.
    if let Some(symbol) = InstrumentSymbol::ALL
        .into_iter()
        .find(|symbol| symbol.name().eq_ignore_ascii_case(&name))
    {
        return symbol;
    }
    let named = [
        ("bassoon", InstrumentSymbol::Bassoon),
        ("contrabass", InstrumentSymbol::Contrabass),
        ("upright bass", InstrumentSymbol::UprightBass),
        ("bass", InstrumentSymbol::Bass),
        ("mandolin", InstrumentSymbol::Mandolin),
        ("accordion", InstrumentSymbol::Accordion),
        ("tuba", InstrumentSymbol::Tuba),
        ("clarinet", InstrumentSymbol::Clarinet),
        ("oboe", InstrumentSymbol::Oboe),
        ("banjo", InstrumentSymbol::Banjo),
        ("ukulele", InstrumentSymbol::Ukulele),
        ("violin", InstrumentSymbol::Violin),
        ("cello", InstrumentSymbol::Cello),
        ("trumpet", InstrumentSymbol::Trumpet),
        ("trombone", InstrumentSymbol::Trombone),
        ("horn", InstrumentSymbol::FrenchHorn),
        ("soprano sax", InstrumentSymbol::SopranoSax),
        ("alto sax", InstrumentSymbol::AltoSax),
        ("tenor sax", InstrumentSymbol::TenorSax),
        ("baritone sax", InstrumentSymbol::BaritoneSax),
        ("sax", InstrumentSymbol::Saxophone),
        ("flute", InstrumentSymbol::Flute),
        ("piano", InstrumentSymbol::Piano),
        ("organ", InstrumentSymbol::Organ),
        ("synth", InstrumentSymbol::Synth),
        ("voice", InstrumentSymbol::Voice),
        ("vocal", InstrumentSymbol::Voice),
        ("singer", InstrumentSymbol::Voice),
        ("choir", InstrumentSymbol::Choir),
        ("acoustic", InstrumentSymbol::AcousticGuitar),
        ("nylon", InstrumentSymbol::AcousticGuitar),
        ("steel", InstrumentSymbol::AcousticGuitar),
        ("guitar", InstrumentSymbol::ElectricGuitar),
    ];
    if let Some((_, symbol)) = named.iter().find(|(word, _)| name.contains(word)) {
        return *symbol;
    }
    match track.instrument_kind() {
        InstrumentKind::Strings => InstrumentSymbol::ElectricGuitar,
        InstrumentKind::Drums => InstrumentSymbol::Drums,
        InstrumentKind::Other => InstrumentSymbol::Other,
    }
}

/// Up to three distinct instrument symbols used by the tracks of `song`, in track order.
pub(crate) fn song_symbols(song: &Song) -> Vec<InstrumentSymbol> {
    let mut symbols = Vec::new();
    for index in 0..song.track_count() {
        let track = TrackIndex::new(index);
        let Some(view) = song.track(track) else {
            continue;
        };
        let symbol = derived(&view, song.track_sound(track));
        if !symbols.contains(&symbol) {
            symbols.push(symbol);
            if symbols.len() == 3 {
                break;
            }
        }
    }
    symbols
}

/// Paints a single monochrome silhouette at the requested size.
pub(crate) fn paint(painter: &Painter, rect: Rect, symbol: InstrumentSymbol, ink: Color32) {
    // The MIDI lists can contain the whole bank. Rasterize only visible rows.
    if painter.clip_rect().intersects(rect) {
        vector_icon::paint(painter, rect, symbol.id(), outlines::outline(symbol), ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;
    use gscore_model::testing;

    #[test]
    fn a_chosen_symbol_wins_and_a_drum_kit_is_drums() {
        let mut song = testing::song(&[testing::GUITAR_6], 8).unwrap();
        let track = TrackIndex::new(0);
        let _ = song.set_track_program(track, 29).unwrap();
        let view = song.track(track).unwrap();
        assert_eq!(
            derived(&view, song.track_sound(track)),
            InstrumentSymbol::OverdrivenGuitar,
            "an overdriven guitar"
        );
        let _ = song.set_track_program(track, 25).unwrap();
        let view = song.track(track).unwrap();
        assert_eq!(
            derived(&view, song.track_sound(track)),
            InstrumentSymbol::AcousticGuitar,
            "a steel string guitar"
        );
        let _ = song
            .set_track_symbol(track, Some(InstrumentSymbol::Banjo))
            .unwrap();
        let view = song.track(track).unwrap();
        assert_eq!(
            derived(&view, song.track_sound(track)),
            InstrumentSymbol::Banjo
        );
    }

    #[test]
    fn saxophone_programs_have_four_distinct_silhouettes() {
        let mut song = testing::song(&[testing::GUITAR_6], 1).unwrap();
        let track = TrackIndex::new(0);
        for (program, symbol) in [
            (64, InstrumentSymbol::SopranoSax),
            (65, InstrumentSymbol::AltoSax),
            (66, InstrumentSymbol::TenorSax),
            (67, InstrumentSymbol::BaritoneSax),
        ] {
            let _ = song.set_track_program(track, program).unwrap();
            assert_eq!(
                derived(&song.track(track).unwrap(), song.track_sound(track)),
                symbol
            );
        }
    }

    #[test]
    fn a_band_icon_groups_three_distinct_instruments_in_track_order() {
        let mut song = testing::song(&[testing::GUITAR_6; 5], 1).unwrap();
        for (index, symbol) in [
            InstrumentSymbol::ElectricGuitar,
            InstrumentSymbol::ElectricGuitar,
            InstrumentSymbol::Drums,
            InstrumentSymbol::Bass,
            InstrumentSymbol::Voice,
        ]
        .into_iter()
        .enumerate()
        {
            let _ = song
                .set_track_symbol(TrackIndex::new(index), Some(symbol))
                .unwrap();
        }
        assert_eq!(
            song_symbols(&song),
            vec![
                InstrumentSymbol::ElectricGuitar,
                InstrumentSymbol::Drums,
                InstrumentSymbol::Bass
            ],
            "up to three distinct symbols, in track order"
        );
        assert!(song_symbols(&testing::song(&[], 1).unwrap()).is_empty());
    }

    /// Every symbol at the sizes the app uses (18 and 24 px) and large, light and dark,
    /// so a change to one is seen next to the others.
    #[test]
    fn the_symbols_match_their_snapshot() {
        let _gpu = crate::test_support::lock_gpu();
        let mut harness = egui_kittest::Harness::builder()
            .with_size(egui::vec2(
                18.0 * 72.0 + 16.0,
                2.0 * InstrumentSymbol::ALL.len().div_ceil(18) as f32 * 128.0,
            ))
            .wgpu()
            .build_ui(|ui| {
                for (dark, ground, ink) in [
                    (false, Color32::WHITE, Color32::from_gray(30)),
                    (true, Color32::from_gray(36), Color32::from_gray(225)),
                ] {
                    let _ = dark;
                    for symbols in InstrumentSymbol::ALL.chunks(18) {
                        let (row, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 120.0),
                            egui::Sense::hover(),
                        );
                        ui.painter().rect_filled(row, 0.0, ground);
                        for (index, symbol) in symbols.iter().copied().enumerate() {
                            let x = row.left() + 8.0 + index as f32 * 72.0;
                            let large = Rect::from_min_size(
                                pos2(x, row.top() + 6.0),
                                egui::vec2(64.0, 64.0),
                            );
                            paint(ui.painter(), large, symbol, ink);
                            let medium = Rect::from_min_size(
                                pos2(x + 4.0, row.top() + 82.0),
                                egui::vec2(24.0, 24.0),
                            );
                            paint(ui.painter(), medium, symbol, ink);
                            let small = Rect::from_min_size(
                                pos2(x + 38.0, row.top() + 85.0),
                                egui::vec2(18.0, 18.0),
                            );
                            paint(ui.painter(), small, symbol, ink);
                        }
                    }
                }
            });
        harness.run();
        harness.snapshot("instrument_symbols");
    }
}
