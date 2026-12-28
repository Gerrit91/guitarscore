//! Keeps the settings of a track's sounds (tone, kit, sends, ...) with their sounds when an
//! edit deletes or moves one: the model carries them as text it does not read.

use gscore_edit::Command;
use gscore_model::Song;
use gscore_sound_state::state::TrackSound;

/// `command` as it is to run on `song`: with the sounds' settings following a sound it
/// deletes or moves, as one undo step. Whoever runs a command that a user gave runs this one.
/// A command that does neither, or cannot run, is returned as it is.
pub fn with_sound_settings(song: &Song, command: Command) -> Command {
    match &command {
        Command::DeleteTrackSound { .. } | Command::MoveTrackSound { .. } => {
            match settings_after(song, &command) {
                Some(settings) => Command::Batch {
                    commands: vec![command, settings],
                },
                None => command,
            }
        }
        Command::Batch { commands } if commands.iter().any(changes_sound_list) => {
            // Each one sees the song the ones before it leave.
            let mut song = song.clone();
            let mut out = Vec::with_capacity(commands.len());
            for each in commands {
                let each = with_sound_settings(&song, each.clone());
                if each.apply(&mut song).is_err() {
                    return command;
                }
                out.push(each);
            }
            Command::Batch { commands: out }
        }
        _ => command,
    }
}

fn changes_sound_list(command: &Command) -> bool {
    match command {
        Command::DeleteTrackSound { .. } | Command::MoveTrackSound { .. } => true,
        Command::Batch { commands } => commands.iter().any(changes_sound_list),
        _ => false,
    }
}

/// The command that puts the settings of the track's sounds in the order `command` leaves;
/// `None` when it cannot run or there are none.
fn settings_after(song: &Song, command: &Command) -> Option<Command> {
    let (Command::DeleteTrackSound { track, .. } | Command::MoveTrackSound { track, .. }) = command
    else {
        return None;
    };
    song.track(*track)?.sound_state()?;
    let mut order: Vec<usize> = (0..song.sound_count(*track)).collect();
    match command {
        Command::DeleteTrackSound { sound, .. } => {
            let sound = sound.checked_sub(1)?;
            if order.len() < 2 || sound >= order.len() {
                return None;
            }
            let _ = order.remove(sound);
        }
        Command::MoveTrackSound { sound, to, .. } => {
            let (sound, to) = (sound.checked_sub(1)?, to.checked_sub(1)?);
            if sound >= order.len() || to >= order.len() {
                return None;
            }
            let moved = order.remove(sound);
            order.insert(to, moved);
        }
        _ => return None,
    }
    let settings = TrackSound::of_song(song, track.get()).reordered(&order);
    Some(Command::SetTrackSound {
        track: *track,
        state: settings.json(),
    })
}

#[cfg(test)]
mod tests {
    use super::with_sound_settings;
    use gscore_edit::{Command, Editor};
    use gscore_model::{Song, TrackIndex};
    use gscore_sound_state::state::TrackSound;

    const TRACK: TrackIndex = TrackIndex::new(0);

    /// A track with four sounds, each with a trim of its own to know its settings by.
    fn song() -> Song {
        let bytes = include_bytes!("../../../testdata/basic/steel_guitar_dadgad.gp");
        let mut song = gscore_io::import_guitar_pro_from_bytes(bytes).unwrap().song;
        for name in ["B", "C", "D"] {
            let command = Command::AddTrackSound {
                track: TRACK,
                name: name.to_owned(),
                program: Some(27),
                path: None,
            };
            let _ = command.apply(&mut song).unwrap();
        }
        let mut sounds = TrackSound::of_song(&song, 0);
        for (index, trim) in [1.0, 2.0, 3.0, 4.0].into_iter().enumerate() {
            let mut sound = sounds.sound(index).unwrap();
            sound.trim_db = Some(trim);
            sounds.set_sound(index, &sound);
        }
        let _ = song.set_track_sound_state(TRACK, sounds.json()).unwrap();
        song
    }

    /// Each sound's name with its settings' trim.
    fn sounds(song: &Song) -> Vec<(String, Option<f32>)> {
        let settings = TrackSound::of_song(song, 0);
        let entries = song.sound_entries(TRACK).into_iter().enumerate();
        entries
            .map(|(index, entry)| (entry.name, settings.sound(index).unwrap().trim_db))
            .collect()
    }

    #[test]
    fn a_sound_keeps_its_settings_wherever_the_list_changes() {
        let delete = |sound| Command::DeleteTrackSound {
            track: TRACK,
            sound,
        };
        let shift = |sound, to| Command::MoveTrackSound {
            track: TRACK,
            sound,
            to,
        };
        let known = sounds(&song());
        let mut commands: Vec<Command> = (1..=4).map(delete).collect();
        commands.extend((1..=4).flat_map(|from| (1..=4).map(move |to| shift(from, to))));
        commands.push(Command::Batch {
            commands: vec![delete(1), shift(1, 3), delete(2)],
        });
        for command in commands {
            let mut editor = Editor::new(song());
            let wanted = {
                let mut song = song();
                let _ = command.apply(&mut song).unwrap();
                song.sound_entries(TRACK)
                    .into_iter()
                    .map(|entry| entry.name)
            };
            let command = with_sound_settings(editor.song(), command);
            editor.execute(command.clone()).unwrap();
            let after = sounds(editor.song());
            assert!(
                after.iter().all(|sound| known.contains(sound)),
                "{command:?}: {after:?}"
            );
            assert!(
                after.iter().map(|(name, _)| name.clone()).eq(wanted),
                "{command:?}"
            );
            assert!(editor.undo().unwrap().is_some());
            assert_eq!(sounds(editor.song()), known, "{command:?} undone");
        }
    }

    #[test]
    fn a_command_that_cannot_run_says_so_itself() {
        let song = song();
        for sound in [0, 5] {
            let command = Command::DeleteTrackSound {
                track: TRACK,
                sound,
            };
            assert_eq!(with_sound_settings(&song, command.clone()), command);
        }
    }
}
