//! A single tone or drum preset in a file of its own (a `.json` file), for sharing one
//! sound: for a tone the strings' sound, the chain after them and what plays them, as a
//! saved tone keeps them, plus the impulse responses (WAV files) its blocks load; for a
//! drum preset its kit and whole mix in the same file marked as a drum preset. JSON, with
//! the WAV files in Base64 (the same as the song's own state uses).
//!
//! Importing writes the impulse responses into a folder of this machine's (named by their
//! content, so the same file imported twice is kept once) and points the blocks there.

use std::path::{Path, PathBuf};

use gscore_sound_state::drum_preset::DrumPreset;
use serde::{Deserialize, Serialize};

use crate::settings::ChainPreset;

/// The file name extension of a preset file.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const EXTENSION: &str = "json";
/// What the file says it is, so another JSON file is not taken for a tone.
const FORMAT: &str = "guitarscore-tone";
/// The format's version; a newer file is refused with a message rather than misread.
const VERSION: u32 = 1;
/// The largest preset file read (impulse responses are short; this is generous).
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub(crate) const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// The largest impulse response put into a file.
const MAX_IMPULSE_BYTES: u64 = 16 * 1024 * 1024;

/// Whether a preset file holds a tone or a drum preset. Files saved before drum presets
/// had no mark and are tones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mark {
    #[default]
    Tone,
    Drum,
}

impl Mark {
    /// Whether the mark is the tone mark, which is left out of tone files.
    fn is_tone(&self) -> bool {
        matches!(self, Self::Tone)
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct PresetFile {
    format: String,
    version: u32,
    /// `"drum"` for a drum preset; absent for a tone (as in files saved before this mark).
    #[serde(default, skip_serializing_if = "Mark::is_tone")]
    kind: Mark,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tone: Option<ChainPreset>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    drum: Option<DrumPreset>,
    /// The impulse responses the blocks load, by place.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    impulses: Vec<Impulse>,
}

#[derive(Debug, Serialize, Deserialize)]
struct Impulse {
    /// The chain's place whose block loads it.
    #[serde(default)]
    place: usize,
    /// For a drum preset: the part whose chain holds it (`None`: the bus).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    part: Option<usize>,
    /// For a drum preset: the kit's shared room block.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    room: bool,
    /// Its file name where it came from (for the name it is kept under).
    name: String,
    /// The WAV file, in Base64.
    wav: String,
}

/// A tone file read: the tone, with its blocks pointing at this machine's copies of its
/// impulse responses, and the blocks whose file could not be kept.
#[derive(Debug)]
pub(crate) struct Imported {
    pub(crate) preset: ChainPreset,
    /// The impulse responses that are missing (their file names), for a message.
    pub(crate) missing: Vec<String>,
}

/// A drum preset file read: the preset, with its blocks pointing at this machine's copies
/// of its impulse responses, and the blocks whose file could not be kept.
#[derive(Debug)]
pub(crate) struct ImportedDrum {
    pub(crate) preset: DrumPreset,
    /// The impulse responses that are missing (their file names), for a message.
    pub(crate) missing: Vec<String>,
}

fn read_impulse(path: &Path) -> Result<Vec<u8>, ()> {
    let metadata = std::fs::metadata(path).map_err(|_| ())?;
    if metadata.len() > MAX_IMPULSE_BYTES {
        return Err(());
    }
    std::fs::read(path).map_err(|_| ())
}

/// `preset` as a tone file, with the impulse responses its blocks load read from disk.
/// The second value names the files that could not be read (the tone is written without
/// them, its blocks keep their paths).
pub(crate) fn write(preset: &ChainPreset) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut impulses = Vec::new();
    let mut unreadable = Vec::new();
    for (place, block) in preset.chain.blocks.iter().enumerate() {
        let Some(path) = &block.file else {
            continue;
        };
        let name = file_name(path);
        match read_impulse(path) {
            Ok(bytes) => impulses.push(Impulse {
                place,
                part: None,
                room: false,
                name,
                wav: crate::base64::encode(&bytes),
            }),
            Err(()) => unreadable.push(name),
        }
    }
    let file = PresetFile {
        format: FORMAT.to_owned(),
        version: VERSION,
        kind: Mark::Tone,
        tone: Some(preset.clone()),
        drum: None,
        impulses,
    };
    let json = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
    Ok((json, unreadable))
}

/// `preset` as a drum preset file, with the impulse responses its blocks load read from
/// disk. The second value names the files that could not be read (the preset is written
/// without them, its blocks keep their paths).
pub(crate) fn write_drum(preset: &DrumPreset) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut impulses = Vec::new();
    let mut unreadable = Vec::new();
    for (part, sound) in preset.parts.iter().enumerate() {
        for (place, block) in sound.chain.blocks.iter().enumerate() {
            let Some(path) = &block.file else {
                continue;
            };
            let name = file_name(path);
            match read_impulse(path) {
                Ok(bytes) => impulses.push(Impulse {
                    place,
                    part: Some(part),
                    room: false,
                    name,
                    wav: crate::base64::encode(&bytes),
                }),
                Err(()) => unreadable.push(name),
            }
        }
    }
    for (place, block) in preset.bus.blocks.iter().enumerate() {
        let Some(path) = &block.file else {
            continue;
        };
        let name = file_name(path);
        match read_impulse(path) {
            Ok(bytes) => impulses.push(Impulse {
                place,
                part: None,
                room: false,
                name,
                wav: crate::base64::encode(&bytes),
            }),
            Err(()) => unreadable.push(name),
        }
    }
    if let Some(path) = &preset.room.file {
        let name = file_name(path);
        match read_impulse(path) {
            Ok(bytes) => impulses.push(Impulse {
                place: 0,
                part: None,
                room: true,
                name,
                wav: crate::base64::encode(&bytes),
            }),
            Err(()) => unreadable.push(name),
        }
    }
    let file = PresetFile {
        format: FORMAT.to_owned(),
        version: VERSION,
        kind: Mark::Drum,
        tone: None,
        drum: Some(preset.clone()),
        impulses,
    };
    let json = serde_json::to_vec_pretty(&file).map_err(|error| error.to_string())?;
    Ok((json, unreadable))
}

/// Reads the file's envelope and its mark, refusing another format or a newer version.
fn envelope(bytes: &[u8]) -> Result<(serde_json::Value, Mark), String> {
    let value: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|_| "this is not a tone file".to_owned())?;
    if value.get("format").and_then(serde_json::Value::as_str) != Some(FORMAT) {
        return Err("this is not a GuitarScore tone file".to_owned());
    }
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0);
    if version > u64::from(VERSION) {
        return Err("this file was saved by a newer GuitarScore; update to import it".to_owned());
    }
    let mark = match value.get("kind").and_then(serde_json::Value::as_str) {
        None | Some("tone") => Mark::Tone,
        Some("drum") => Mark::Drum,
        Some(_) => return Err("this file has an unknown kind of preset".to_owned()),
    };
    Ok((value, mark))
}

/// Reads a tone file, writing its impulse responses into `impulse_dir` (made if needed);
/// without a folder they count as missing.
pub(crate) fn read(bytes: &[u8], impulse_dir: Option<&Path>) -> Result<Imported, String> {
    let (value, mark) = envelope(bytes)?;
    if mark == Mark::Drum {
        return Err("This is a drum preset; open it on a drum track".to_owned());
    }
    let file: PresetFile = serde_json::from_value(value)
        .map_err(|error| format!("the tone file is damaged: {error}"))?;
    let Some(mut preset) = file.tone else {
        return Err("the tone file is damaged: the tone is missing".to_owned());
    };
    if preset.name.trim().is_empty() {
        "Imported tone".clone_into(&mut preset.name);
    }
    let mut missing = Vec::new();
    let mut kept = vec![false; preset.chain.blocks.len()];
    for impulse in &file.impulses {
        let Some(block) = preset.chain.blocks.get_mut(impulse.place) else {
            continue;
        };
        let Some(wav) = crate::base64::decode(&impulse.wav) else {
            missing.push(impulse.name.clone());
            continue;
        };
        let kept_at = impulse_dir
            .ok_or_else(|| "no folder".to_owned())
            .and_then(|dir| keep_impulse(&wav, &impulse.name, dir));
        match kept_at {
            Ok(path) => {
                block.file = Some(path);
                if let Some(slot) = kept.get_mut(impulse.place) {
                    *slot = true;
                }
            }
            Err(_) => missing.push(impulse.name.clone()),
        }
    }
    // A block that loads a file the tone did not bring, and that is not here either.
    for (block, kept) in preset.chain.blocks.iter().zip(kept) {
        if let Some(path) = &block.file
            && !kept
            && !path.exists()
        {
            note_missing(&mut missing, path);
        }
    }
    Ok(Imported { preset, missing })
}

/// Reads a drum preset file, writing its impulse responses into `impulse_dir` (made if
/// needed); without a folder they count as missing.
pub(crate) fn read_drum(bytes: &[u8], impulse_dir: Option<&Path>) -> Result<ImportedDrum, String> {
    let (value, mark) = envelope(bytes)?;
    if mark != Mark::Drum {
        return Err("This is a tone; open it on a guitar track".to_owned());
    }
    let file: PresetFile = serde_json::from_value(value)
        .map_err(|error| format!("the drum preset file is damaged: {error}"))?;
    let Some(mut preset) = file.drum else {
        return Err("the drum preset file is damaged: the drum preset is missing".to_owned());
    };
    if preset.name.trim().is_empty() {
        "Imported drum preset".clone_into(&mut preset.name);
    }
    let mut missing = Vec::new();
    for impulse in &file.impulses {
        let Some(wav) = crate::base64::decode(&impulse.wav) else {
            missing.push(impulse.name.clone());
            continue;
        };
        let kept_at = impulse_dir
            .ok_or_else(|| "no folder".to_owned())
            .and_then(|dir| keep_impulse(&wav, &impulse.name, dir));
        let path = match kept_at {
            Ok(path) => path,
            Err(_) => {
                missing.push(impulse.name.clone());
                continue;
            }
        };
        let block = if impulse.room {
            Some(&mut preset.room)
        } else if let Some(part) = impulse.part {
            preset
                .parts
                .get_mut(part)
                .and_then(|sound| sound.chain.blocks.get_mut(impulse.place))
        } else {
            preset.bus.blocks.get_mut(impulse.place)
        };
        if let Some(block) = block {
            block.file = Some(path);
        }
    }
    // Files the preset loads that the file did not bring, and that are not here either.
    for sound in &preset.parts {
        for block in &sound.chain.blocks {
            if let Some(path) = &block.file
                && !path.exists()
            {
                note_missing(&mut missing, path);
            }
        }
    }
    for block in &preset.bus.blocks {
        if let Some(path) = &block.file
            && !path.exists()
        {
            note_missing(&mut missing, path);
        }
    }
    if let Some(path) = &preset.room.file
        && !path.exists()
    {
        note_missing(&mut missing, path);
    }
    Ok(ImportedDrum { preset, missing })
}

/// Records `path`'s file name as missing, once.
fn note_missing(missing: &mut Vec<String>, path: &Path) {
    let name = file_name(path);
    if !missing.contains(&name) {
        missing.push(name);
    }
}

/// Writes `wav` into `dir` under a name made of `name` and its content's checksum (the
/// same file is kept once), unless it is there already.
fn keep_impulse(wav: &[u8], name: &str, dir: &Path) -> Result<PathBuf, String> {
    let stem = Path::new(name)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| {
            stem.chars()
                .map(|c| {
                    if c.is_alphanumeric() || c == '-' || c == '_' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect::<String>()
        })
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "impulse".to_owned());
    let path = dir.join(format!("{stem}-{:08x}.wav", crc32fast::hash(wav)));
    if !path.exists() {
        std::fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        std::fs::write(&path, wav).map_err(|error| error.to_string())?;
    }
    Ok(path)
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain_settings::{BlockChoice, BlockSetting, ChainSetting, DrumPart};

    fn preset(file: Option<PathBuf>) -> ChainPreset {
        let mut chain = ChainSetting::default();
        if let Some(slot) = chain.blocks.get_mut(0) {
            *slot = BlockSetting::of(BlockChoice::Amp);
        }
        if let Some(slot) = chain.blocks.get_mut(2) {
            let mut room = BlockSetting::of(BlockChoice::Room);
            room.file = file;
            *slot = room;
        }
        ChainPreset {
            name: "Shared Lead".to_owned(),
            kind: "electric".to_owned(),
            sound: crate::settings::StringSound::default(),
            chain,
            engine: "electric".to_owned(),
        }
    }

    fn drum_preset() -> DrumPreset {
        let mut preset = DrumPreset::built_in()
            .first()
            .cloned()
            .expect("a built-in drum preset");
        preset.name = "Shared Kit".to_owned();
        preset.description = "My mix".to_owned();
        preset.room_send = 42;
        if let Some(part) = preset
            .parts
            .iter_mut()
            .find(|part| part.part() == Some(DrumPart::Snare))
        {
            part.level = 99;
            part.pan = 33;
            if let Some(block) = part.chain.blocks.get_mut(0) {
                *block = BlockSetting::of(BlockChoice::Amp);
            }
        }
        preset
    }

    fn temp(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("gscore-tone-file-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a temp dir");
        dir
    }

    #[test]
    fn a_tone_with_its_impulse_response_comes_back_on_another_machine() {
        let here = temp("export");
        let wav = here.join("Big Hall.wav");
        std::fs::write(&wav, b"RIFF fake wav data").expect("the wav");
        let original = preset(Some(wav.clone()));
        let (bytes, unreadable) = write(&original).expect("written");
        assert!(unreadable.is_empty());
        // The other machine: the original file is gone.
        std::fs::remove_dir_all(&here).expect("removed");
        let there = temp("import");
        let imported = read(&bytes, Some(&there)).expect("read");
        assert!(imported.missing.is_empty(), "{:?}", imported.missing);
        assert_eq!(imported.preset.name, "Shared Lead");
        let file = imported
            .preset
            .chain
            .blocks
            .get(2)
            .and_then(|block| block.file.clone())
            .expect("the room's file");
        assert!(file.starts_with(&there), "{}", file.display());
        assert_eq!(std::fs::read(&file).expect("kept"), b"RIFF fake wav data");
        // Everything else is the tone as it was.
        let mut expected = original;
        if let Some(block) = expected.chain.blocks.get_mut(2) {
            block.file = Some(file);
        }
        assert_eq!(imported.preset, expected);
        let _ = std::fs::remove_dir_all(&there);
    }

    #[test]
    fn a_missing_impulse_response_is_named_and_other_json_is_refused() {
        let dir = temp("missing");
        let (bytes, unreadable) =
            write(&preset(Some(dir.join("gone.wav")))).expect("written without it");
        assert_eq!(unreadable, ["gone.wav"]);
        let imported = read(&bytes, Some(&dir)).expect("read");
        assert_eq!(imported.missing, ["gone.wav"]);

        assert!(read(b"{\"name\": \"x\"}", Some(&dir)).is_err());
        assert!(read(b"not json", Some(&dir)).is_err());
        let newer = br#"{"format": "guitarscore-tone", "version": 99, "tone": {}}"#;
        assert!(
            read(newer, Some(&dir))
                .err()
                .is_some_and(|error| error.contains("newer"))
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_drum_preset_comes_back_and_carries_its_impulse_responses() {
        let here = temp("drum-export");
        let wav = here.join("Kit Room.wav");
        std::fs::write(&wav, b"RIFF drum room").expect("the wav");
        let mut original = drum_preset();
        original.room.file = Some(wav.clone());
        let (bytes, unreadable) = write_drum(&original).expect("written");
        assert!(unreadable.is_empty());
        assert!(
            serde_json::from_slice::<serde_json::Value>(&bytes)
                .expect("json")
                .get("kind")
                .and_then(serde_json::Value::as_str)
                == Some("drum")
        );
        std::fs::remove_dir_all(&here).expect("removed");
        let there = temp("drum-import");
        let imported = read_drum(&bytes, Some(&there)).expect("read");
        assert!(imported.missing.is_empty(), "{:?}", imported.missing);
        let room = imported.preset.room.file.clone().expect("the room's file");
        assert!(room.starts_with(&there), "{}", room.display());
        assert_eq!(std::fs::read(&room).expect("kept"), b"RIFF drum room");
        let mut expected = original;
        expected.room.file = Some(room);
        assert_eq!(imported.preset, expected);
        let _ = std::fs::remove_dir_all(&there);
    }

    #[test]
    fn the_wrong_kind_is_refused_in_both_directions() {
        let dir = temp("wrong-kind");
        let (tone, _) = write(&preset(None)).expect("tone written");
        let (drum, _) = write_drum(&drum_preset()).expect("drum preset written");
        assert_eq!(
            read(&drum, Some(&dir)).expect_err("a drum preset on a tone"),
            "This is a drum preset; open it on a drum track"
        );
        assert_eq!(
            read_drum(&tone, Some(&dir)).expect_err("a tone on a drum preset"),
            "This is a tone; open it on a guitar track"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn damaged_and_unknown_files_are_refused_and_an_unknown_kit_is_kept() {
        let dir = temp("drum-damaged");
        let (bytes, _) = write_drum(&drum_preset()).expect("written");
        assert!(read_drum(b"not json", Some(&dir)).is_err());
        assert!(read_drum(br#"{"format": "something-else", "version": 1}"#, Some(&dir)).is_err());
        let mut damaged: serde_json::Value = serde_json::from_slice(&bytes).expect("json");
        damaged["drum"]["kit"] = serde_json::json!(7);
        let error = read_drum(&serde_json::to_vec(&damaged).expect("json"), Some(&dir))
            .expect_err("damaged");
        assert!(error.contains("damaged"), "{error}");
        let mut missing = damaged;
        missing["drum"]["kit"] = serde_json::json!("soundfont");
        missing.as_object_mut().expect("object").remove("drum");
        assert!(read_drum(&serde_json::to_vec(&missing).expect("json"), Some(&dir)).is_err());

        let mut future = drum_preset();
        future.kit = "future-kit".to_owned();
        let (bytes, _) = write_drum(&future).expect("written");
        let imported = read_drum(&bytes, Some(&dir)).expect("unknown kit still reads");
        assert_eq!(imported.preset.kit, "future-kit");
        assert_eq!(imported.preset.unknown_kit(), Some("future-kit"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
