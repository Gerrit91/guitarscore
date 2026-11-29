//! `tones render`: built-in tones playing their kind's reference phrase into WAV files, to
//! listen to them side by side (the phrase `normalize` levels them on).
//!
//! This runs only in the tool (the `tones` example), never in the application.

use std::collections::HashMap;

use super::*;

/// What `render` was asked to do.
#[derive(Debug, Default)]
pub(super) struct RenderArgs {
    options: Options,
    /// The folder the files go to.
    out: Option<PathBuf>,
    /// Only the tone of this name.
    tone: Option<String>,
    /// Only the tones of this kind (`nylon`, `steel`, `electric`, `bass`).
    kind: Option<StringKind>,
    /// Single notes instead of the reference phrase.
    notes: Option<measure::Notes>,
}

pub(super) fn parse_render(args: &[String]) -> Result<RenderArgs, String> {
    let mut render = RenderArgs::default();
    let mut rest = args.iter();
    while let Some(argument) = rest.next() {
        match argument.as_str() {
            "--file" => {
                render.options.file = Some(PathBuf::from(next_value(&mut rest, argument)?));
            }
            "--out" => render.out = Some(PathBuf::from(next_value(&mut rest, argument)?)),
            "--tone" => render.tone = Some(next_value(&mut rest, argument)?),
            "--notes" => {
                let text = next_value(&mut rest, argument)?;
                let notes = text
                    .split(',')
                    .map(|note| {
                        let (string, fret) = note.split_once(':')?;
                        Some((string.trim().parse().ok()?, fret.trim().parse().ok()?))
                    })
                    .collect::<Option<Vec<(u8, u8)>>>()
                    .filter(|notes| !notes.is_empty())
                    .ok_or_else(|| format!("`{text}` is not a list of STRING:FRET"))?;
                render
                    .notes
                    .get_or_insert_with(measure::Notes::default)
                    .notes = notes;
            }
            "--dynamic" => {
                let text = next_value(&mut rest, argument)?;
                let dynamic = gscore_model::Dynamic::ALL
                    .into_iter()
                    .find(|dynamic| dynamic.id().eq_ignore_ascii_case(&text))
                    .ok_or_else(|| format!("`{text}` is not a dynamic (ppp to fff)"))?;
                render
                    .notes
                    .get_or_insert_with(measure::Notes::default)
                    .dynamic = Some(dynamic);
            }
            "--kind" => {
                let text = next_value(&mut rest, argument)?;
                render.kind = Some(match text.as_str() {
                    "nylon" => StringKind::Nylon,
                    "steel" => StringKind::Steel,
                    "electric" => StringKind::Electric,
                    "bass" => StringKind::Bass,
                    _ => return Err(format!("`{text}` is not a kind of string\n\n{USAGE}")),
                });
            }
            other => return Err(format!("unknown option `{other}`\n\n{USAGE}")),
        }
    }
    if render
        .notes
        .as_ref()
        .is_some_and(|notes| notes.notes.is_empty())
    {
        return Err(format!("`--dynamic` needs `--notes`\n\n{USAGE}"));
    }
    if render.out.is_none() {
        return Err(format!("`render` needs `--out DIR`\n\n{USAGE}"));
    }
    Ok(render)
}

pub(super) fn run_render(args: RenderArgs) -> Result<(), String> {
    let out = args.out.unwrap_or_default();
    std::fs::create_dir_all(&out)
        .map_err(|error| format!("cannot create {}: {error}", out.display()))?;
    let file = load_library(&tones_path(args.options.file.as_deref()))?;
    let soundfont = gscore_audio::find_soundfont()
        .ok_or_else(|| "no SoundFont found (set GSCORE_SOUNDFONT)".to_owned())?;
    let bank = gscore_audio::SoundBank::open(&soundfont).map_err(|e| e.to_string())?;
    let mut impulses = HashMap::new();
    let mut written = 0_usize;
    for entry in &file.tones {
        let Some(tone) = entry.built_in().map(|built| built.tone) else {
            continue;
        };
        if args.tone.as_ref().is_some_and(|name| *name != entry.name)
            || args.kind.is_some_and(|kind| kind != tone.kind)
        {
            continue;
        }
        let (wav, skipped) =
            measure::render_phrase(&tone, args.notes.as_ref(), &bank, &mut impulses)?;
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
