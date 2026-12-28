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

    /// Who recorded it.
    pub fn author(self) -> &'static str {
        match self {
            RecordedKit::Muldjord => "DrumGizmo",
            RecordedKit::Virtuosity => "Versilian Studios and Karoryfer Samples",
        }
    }

    /// Its name and who recorded it, as the app lists it.
    pub fn title(self) -> String {
        format!("{} by {}", self.name(), self.author())
    }

    /// What it is good for.
    pub fn description(self) -> &'static str {
        match self {
            RecordedKit::Muldjord => "A recorded kit for metal and rock",
            RecordedKit::Virtuosity => "A recorded kit for jazz and quieter music",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_kit_is_found_by_its_id_and_place() {
        for (index, kit) in RecordedKit::ALL.into_iter().enumerate() {
            assert_eq!(RecordedKit::from_id(kit.id()), Some(kit));
            assert_eq!(kit.index(), index);
        }
        assert_eq!(RecordedKit::from_id("soundfont"), None);
    }
}
