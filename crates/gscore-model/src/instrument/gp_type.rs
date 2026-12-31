//! The instrument types Guitar Pro 7 knows, for each of our symbols. It has far fewer: a music
//! box is a vibraphone there, and an accordion an organ.

use super::InstrumentSymbol;

/// Guitar Pro's type for the instrument `symbol` stands for; `None` for the general symbol.
pub(super) fn type_of(symbol: InstrumentSymbol) -> Option<&'static str> {
    use InstrumentSymbol as Own;
    Some(match symbol {
        Own::ElectricGuitar
        | Own::JazzGuitar
        | Own::OverdrivenGuitar
        | Own::DistortionGuitar
        | Own::SevenStringGuitar
        | Own::EightStringGuitar
        | Own::BaritoneGuitar
        | Own::MutedGuitar
        | Own::GuitarHarmonics => "electricGuitar",
        Own::AcousticGuitar => "steelGuitar",
        Own::NylonGuitar => "nylonGuitar",
        Own::Ukulele | Own::Shamisen => "ukulele",
        Own::Banjo | Own::Dulcimer | Own::Sitar => "banjo",
        Own::Mandolin => "mandolin",
        Own::Bass | Own::PickedBass | Own::SlapBass | Own::FiveStringBass | Own::SlapBassTwo => {
            "electricBass"
        }
        Own::FretlessBass | Own::UprightBass => "acousticBass",
        Own::Drums
        | Own::RoomKit
        | Own::PowerKit
        | Own::ElectronicKit
        | Own::DrumMachine
        | Own::JazzKit
        | Own::BrushKit
        | Own::OrchestraKit
        | Own::EffectsKit => "drumKit",
        Own::Piano | Own::BrightPiano | Own::HonkyTonk => "acousticPiano",
        Own::ElectricPiano | Own::ElectricGrand | Own::ElectricPianoTwo => "electricPiano",
        Own::Harpsichord | Own::Clavinet => "harpsichord",
        Own::Organ
        | Own::RockOrgan
        | Own::Accordion
        | Own::PercussiveOrgan
        | Own::ChurchOrgan
        | Own::ReedOrgan
        | Own::Bandoneon => "electricOrgan",
        Own::Synth
        | Own::SquareLead
        | Own::Calliope
        | Own::Chiff
        | Own::Charang
        | Own::SynthVoice
        | Own::Fifths
        | Own::BrassLead
        | Own::Brightness
        | Own::Goblins
        | Own::EchoDrops => "leadSynthesizer",
        Own::SynthPad
        | Own::OrchestraHit
        | Own::Fantasia
        | Own::Polysynth
        | Own::SpaceVox
        | Own::BowedGlass
        | Own::MetalPad
        | Own::HaloPad
        | Own::SweepPad
        | Own::IceRain
        | Own::Soundtrack
        | Own::Crystal
        | Own::Atmosphere => "padSynthesizer",
        Own::Voice | Own::Choir | Own::SynthChoir => "voice",
        Own::Violin
        | Own::StringEnsemble
        | Own::TremoloStrings
        | Own::PizzicatoStrings
        | Own::SlowStrings
        | Own::SynthStrings
        | Own::SynthStringsTwo
        | Own::Fiddle => "violin",
        Own::Viola => "viola",
        Own::Cello => "cello",
        Own::Contrabass => "contrabass",
        Own::Trumpet
        | Own::MutedTrumpet
        | Own::BrassEnsemble
        | Own::SynthBrass
        | Own::SynthBrassTwo
        | Own::SciFi => "trumpet",
        Own::FrenchHorn => "frenchHorn",
        Own::Trombone => "trombone",
        Own::Tuba => "tuba",
        Own::Flute | Own::PanFlute | Own::Shakuhachi | Own::Ocarina | Own::Shanai => "flute",
        Own::Oboe => "oboe",
        Own::Clarinet => "clarinet",
        Own::Bassoon | Own::Bagpipes => "bassoon",
        Own::SopranoSax | Own::AltoSax | Own::TenorSax | Own::BaritoneSax | Own::Saxophone => {
            "saxophone"
        }
        Own::Celesta | Own::Agogo | Own::ReverseCymbal => "celesta",
        Own::Glockenspiel
        | Own::MusicBox
        | Own::Vibraphone
        | Own::TubularBell
        | Own::SteelDrums => "vibraphone",
        Own::Marimba
        | Own::Xylophone
        | Own::Kalimba
        | Own::TinkleBell
        | Own::Woodblock
        | Own::Taiko
        | Own::MelodicTom
        | Own::SynthDrum => "xylophone",
        Own::Harmonica
        | Own::Recorder
        | Own::Bottle
        | Own::Whistle
        | Own::FretNoise
        | Own::BreathNoise
        | Own::Seashore
        | Own::Bird
        | Own::Telephone
        | Own::Helicopter
        | Own::Applause => "recorder",
        Own::SynthBass | Own::SynthBassTwo => "synthBass",
        Own::Harp | Own::Koto => "harp",
        Own::Timpani | Own::Gunshot => "timpani",
        Own::EnglishHorn => "englishHorn",
        Own::Piccolo => "piccolo",
        Own::Other => return None,
    })
}
