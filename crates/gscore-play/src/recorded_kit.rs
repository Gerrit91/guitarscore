//! The recorded drum kits a drum track can be played with instead of the SoundFont's.

/// A recorded drum kit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecordedKit {
    /// A metal and rock kit.
    Muldjord,
    /// A jazz kit.
    Virtuosity,
}

impl RecordedKit {
    /// Every kit, as they are listed.
    pub const ALL: [RecordedKit; 2] = [RecordedKit::Muldjord, RecordedKit::Virtuosity];

    /// Its id in a song's sound state.
    pub fn id(self) -> &'static str {
        match self {
            RecordedKit::Muldjord => "muldjord",
            RecordedKit::Virtuosity => "virtuosity",
        }
    }

    /// The kit an `id` names, if it names one.
    pub fn from_id(id: &str) -> Option<RecordedKit> {
        RecordedKit::ALL.into_iter().find(|kit| kit.id() == id)
    }

    /// Its name.
    pub fn name(self) -> &'static str {
        match self {
            RecordedKit::Muldjord => "MuldjordKit",
            RecordedKit::Virtuosity => "Virtuosity Drums",
        }
    }

    /// Its name and who recorded it, as the app lists it.
    pub fn title(self) -> &'static str {
        match self {
            RecordedKit::Muldjord => "MuldjordKit by DrumGizmo",
            RecordedKit::Virtuosity => {
                "Virtuosity Drums by Versilian Studios and Karoryfer Samples"
            }
        }
    }

    /// Its file's name.
    pub fn file_name(self) -> &'static str {
        match self {
            RecordedKit::Muldjord => "MuldjordKit.gsdk",
            RecordedKit::Virtuosity => "VirtuosityDrums.gsdk",
        }
    }

    /// Its place in [`RecordedKit::ALL`].
    pub fn index(self) -> usize {
        match self {
            RecordedKit::Muldjord => 0,
            RecordedKit::Virtuosity => 1,
        }
    }

    /// The kit that plays a drum track nobody chose one for, by its General MIDI kit: the
    /// acoustic kits are recorded ones, the electronic, brush and orchestra kits stay the
    /// SoundFont's.
    pub fn for_program(program: u8) -> Option<RecordedKit> {
        match program {
            0 | 8 | 16 => Some(RecordedKit::Muldjord),
            32 => Some(RecordedKit::Virtuosity),
            _ => None,
        }
    }
}

/// How a drum track is played.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DrumPlaying {
    /// The recorded kit (`None`: the SoundFont's drums).
    pub kit: Option<RecordedKit>,
    pub humanize: Humanize,
}

/// How a drummer's hits differ from the written ones. The default plays them exactly as
/// written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Humanize {
    /// How late a hit can land, in milliseconds (0 to [`Humanize::LATEST`]).
    pub timing: u8,
    /// How far the hits vary in strength (0-100).
    pub strength: u8,
    /// How much weaker the second of two quick hits is, as the other hand's (0-100).
    pub hands: u8,
}

impl Humanize {
    /// The most `timing`, in milliseconds.
    pub const LATEST: u8 = 30;

    /// Every value in its range.
    pub fn sanitized(self) -> Self {
        Humanize {
            timing: self.timing.min(Humanize::LATEST),
            strength: self.strength.min(100),
            hands: self.hands.min(100),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kit_is_found_by_its_id_and_place() {
        for (index, kit) in RecordedKit::ALL.into_iter().enumerate() {
            assert_eq!(RecordedKit::from_id(kit.id()), Some(kit));
            assert_eq!(kit.index(), index);
            assert!(kit.title().starts_with(kit.name()));
        }
        assert_eq!(RecordedKit::from_id("soundfont"), None);
    }
}
