//! `tones render`: built-in tones playing their kind's reference phrase into WAV files, to
//! listen to them side by side (the phrase `normalize` levels them on).
//!
//! This runs only in the tool (the `tones` example), never in the application.

use std::collections::HashMap;

use super::*;

/// What `render` was asked to do.
#[derive(Debug, Default, Args)]
pub(super) struct RenderArgs {
    #[command(flatten)]
    options: Options,
    /// The folder the files go to
    #[arg(long, value_name = "DIR", required = true)]
    out: PathBuf,
    /// Only the tone of this name
    #[arg(long, value_name = "NAME")]
    tone: Option<String>,
    /// Only the tones of this kind: nylon, steel, electric, bass
    #[arg(long, value_name = "KIND", value_parser = parse_kind)]
    kind: Option<StringKind>,
    /// Play these single notes instead (STRING:FRET, string 1 the highest, each a whole
    /// note)
    #[arg(long, value_name = "S:F,...", value_parser = parse_notes)]
    notes: Option<measure::Notes>,
    /// The dynamic of the single notes (ppp to fff; default mf)
    #[arg(long, value_name = "D", value_parser = parse_dynamic, requires = "notes")]
    dynamic: Option<gscore_model::Dynamic>,
}

/// Parses `render`'s arguments on their own (tests), through the same clap definition the
/// root command uses.
#[cfg(test)]
pub(super) fn parse_render(args: &[String]) -> Result<RenderArgs, String> {
    parse_flat("render", args)
}

fn parse_kind(text: &str) -> Result<StringKind, String> {
    match text {
        "nylon" => Ok(StringKind::Nylon),
        "steel" => Ok(StringKind::Steel),
        "electric" => Ok(StringKind::Electric),
        "bass" => Ok(StringKind::Bass),
        other => Err(format!("`{other}` is not a kind of string")),
    }
}

fn parse_notes(text: &str) -> Result<measure::Notes, String> {
    let notes = text
        .split(',')
        .map(|note| {
            let (string, fret) = note.split_once(':')?;
            Some((string.trim().parse().ok()?, fret.trim().parse().ok()?))
        })
        .collect::<Option<Vec<(u8, u8)>>>()
        .filter(|notes| !notes.is_empty())
        .ok_or_else(|| format!("`{text}` is not a list of STRING:FRET"))?;
    Ok(measure::Notes {
        notes,
        dynamic: None,
    })
}

fn parse_dynamic(text: &str) -> Result<gscore_model::Dynamic, String> {
    gscore_model::Dynamic::ALL
        .into_iter()
        .find(|dynamic| dynamic.id().eq_ignore_ascii_case(text))
        .ok_or_else(|| format!("`{text}` is not a dynamic (ppp to fff)"))
}

pub(super) fn run_render(args: RenderArgs) -> Result<(), String> {
    let RenderArgs {
        options,
        out,
        tone: only_tone,
        kind,
        notes,
        dynamic,
    } = args;
    let mut notes = notes;
    if let Some(dynamic) = dynamic {
        notes.get_or_insert_with(measure::Notes::default).dynamic = Some(dynamic);
    }
    std::fs::create_dir_all(&out)
        .map_err(|error| format!("cannot create {}: {error}", out.display()))?;
    let file = load_library(&tones_path(options.file.as_deref()))?;
    let soundfont = gscore_audio::find_soundfont()
        .ok_or_else(|| "no SoundFont found (set GSCORE_SOUNDFONT)".to_owned())?;
    let bank = gscore_audio::SoundBank::open(&soundfont).map_err(|e| e.to_string())?;
    let mut impulses = HashMap::new();
    let mut written = 0_usize;
    for entry in &file.tones {
        let Some(tone) = entry.built_in().map(|built| built.tone) else {
            continue;
        };
        if only_tone.as_ref().is_some_and(|name| *name != entry.name)
            || kind.is_some_and(|kind| kind != tone.kind)
        {
            continue;
        }
        let (wav, skipped) = measure::render_phrase(&tone, notes.as_ref(), &bank, &mut impulses)?;
        let name: String = entry
            .name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let path = out.join(format!("{name}.wav"));
        std::fs::write(&path, wav)
            .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
        for impulse in skipped {
            println!("  {}: left out {impulse}", entry.name);
        }
        println!("{}", path.display());
        written = written.saturating_add(1);
    }
    if written == 0 {
        return Err("no tone matched".to_owned());
    }
    Ok(())
}
