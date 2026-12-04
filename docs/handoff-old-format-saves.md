# Handoff: GP7 saves that Guitar Pro 7 opens as its own (2026-12-04)

Branch `m27-browser-recording`, local, not pushed. Goal: a song saved by GuitarScore as
`.gp` opens in Guitar Pro 7 like a file Guitar Pro wrote itself: no crash, no empty bars,
every instrument known and playing, and the notes as Guitar Pro reads the original. The
owner said a save that crashes Guitar Pro is "very, very discouraging"; this is about
trust in Save, so prefer Guitar Pro's own behaviour over our own ideas.

## Ground rules

- **Facts from other projects, never their code.** alphaTab is MPL-2.0, oxiguitar and
  TabForge GPL-3.0, pyguitarpro LGPL; our crates are MIT. Read how they do a thing, write
  it ourselves. pyguitarpro may be run as a local tool (a scratch venv), never added to
  the repo or its tests.
- **Guitar Pro's own output is the reference.** When unsure, make a file, let the owner
  open and save it in Guitar Pro 7, and read what Guitar Pro wrote (see "Probes").
- **Other people's songs stay out of the repo**: the old tab collection and the reference
  files are local only (tests read them through environment variables); only names, ids
  and counts go into code, tests and docs.
- **Only names and ids from Guitar Pro**, not its preset content: the sound table holds
  paths, preset names, patches, icons; Guitar Pro's effect chain settings are not copied.

## The owner's Guitar Pro check (Windows PC, Guitar Pro 7.6)

A synced folder `guitarscore-gp-reference` (outside the repo) is shared with the owner's
Windows PC. Its `README.txt` tells the owner what to do. Layout:

| folder | what |
|---|---|
| `originals/` | 31 GP3–5 files picked from the old collection (tuplets, band files, every instrument family, lyrics, tremolo, drums); `index.tsv` says why each |
| `ours/` | our `.gp` save of each (4 originals we cannot import have none) |
| `guitar-pro-saved/` | Guitar Pro 7's own save of each original (the owner made these by hand) |
| `probes/` | 8 GP5 files whose 16 tracks play General MIDI programs 0–127, plus `probe-00-control.gp5`; `guitar-pro-saved/` Guitar Pro's saves of them; `ours/` ours |
| `*/guitar-pro-check/` | the script's `results.csv` and screenshots |

**Script:** `tools/guitar-pro-check.ps1` (a copy lies in the folder). It opens each file
as a double-click does, in a fresh Guitar Pro, waits 20 s and records `crashed`, `hung`,
`dialog`, `not loaded` (no window title names the file) or `opened`, with a full-screen
screenshot. Run by the owner:
`powershell -ExecutionPolicy Bypass -File guitar-pro-check.ps1 -Folder ours`.
Read the screenshots, not only the CSV: "opened" says nothing about empty bars or "?"
instrument icons (a contact sheet of all screenshots is quick to check).

**Regenerating `ours/`:** `gscore-cli convert <original> -o ours/<name>.gp` per file. It
refuses saves with differences (27 and 29 keep older saves for that reason) and leaves a
`.bak` of the file it replaces; delete those.

## Tests and tools in the repo

- `gscore_gp::guitar_pro_problems(xml)` (`io/gpif_check.rs`): everything known to make
  Guitar Pro 7 crash or show empty bars (dense ids, references, an articulation table and
  a sound per track, `InstrumentArticulation` + `ConcertPitch` + `TransposedPitch` per
  note, fret counts, bar counts). Runs on every test file; on a folder with
  `GSCORE_GP_CHECK_DIR=<folder> cargo test --release -p gscore-gp a_folder_of_songs --
  --ignored --nocapture`. The whole old collection (48,293 files) passed on 2026-12-04.
- `crates/gscore-io/tests/test_guitar_pro_reference.rs` (ignored): reads Guitar Pro's and
  our save of each original and lists every difference between the songs, Guitar Pro's
  reading first. `GSCORE_GP_REFERENCE_DIR=<reference folder> cargo test -p gscore-io
  --test test_guitar_pro_reference -- --ignored --nocapture`. **This is the main measure
  of the work below**: 2,800 differences at the start, 2,548 now. Re-run it after every
  fix (regenerate `ours/` first).
- `gpif_export/gm_sounds.rs`: Guitar Pro's sound for each General MIDI program, read from
  the probe saves.

## Done (commits on this branch)

| commit | what |
|---|---|
| c3a85cf6 | sharing numbers kept elements without gaps (Guitar Pro needs ids 0, 1, 2, …) |
| 40520080 | every track's `InstrumentSet` with articulations, every note's articulation and written pitches (without them: empty bars, crash on drums) |
| 388a2388 | a sound for every track, the GP3–5 file's channels, `guitar_pro_problems` |
| 2867a4cf, 365a43e3 | the check script |
| 7b61a1fd | the reference comparison test |
| 8ab5b353 | channels count within their port (GP3–5 track channel 1–16 per port; table entry = port·16 + channel); GP7 keeps both channels; drums write 9/9 |
| 7968d341 | GP3 chord diagrams: their numbers are 4-byte ints (read as bytes, every bar after a chord was empty: 2,279 of 23,107 GP3 files, 248 more did not open) |
| 41d28b64 | each program gets Guitar Pro's sound (path, preset, label, patch, icon, playing style, RSE engine; drums the drum kit) instead of `Midi/<program>`, which Guitar Pro showed as "?" |

Owner's run of 2026-12-04 17:28: all 27 saves and the 8 probe saves open, every track
has its icon, file 07 (GP3, chords) is full.

## Open, in order

1. **Tied notes' frets** (533 differences, 19 of 27 files). A tied note in GP3–5 takes
   the fret of the note it continues (pyguitarpro: `getTiedNoteValue`, the previous note
   on the same string in the same voice, possibly in an earlier bar); the file stores
   something else there. We keep the stored value, so Guitar Pro shows "8 tied to 3".
   Fix in the GP3–5 reader (or after reading), check with the reference test.
2. **Empty bars** (512): bars without any beat. Guitar Pro writes a rest there (a whole
   bar rest in the voice); ours shows as blank staff. Decide where: when reading GP3–5
   (Guitar Pro's reading has the rest) or when writing GP7. Check a bar like
   `30-tremolo-picking` bar 13 (time 1/4: Guitar Pro has two eighth rests).
3. **Dynamics** (462) and **accents** (156): GP3/4 notes without a dynamic, and accent
   kinds, read otherwise than Guitar Pro. Look at the original bytes of a few.
4. **Brush stroke speed** (124), harmonics, vibrato on tied notes, bend shapes, grace
   notes, slides, section marker colours: smaller groups, one by one.
5. **Non-guitar instrument types.** Piano, violin, sax, … are saved as
   `electricGuitar` with tablature. Guitar Pro gives each program its own type (the
   probe saves have it per program, column `InstrumentSet/Type`) and drops the tuning
   (no tablature). The articulation set is the same single "Pitched" one we build; the
   staff changes, so check how a piano track looks in Guitar Pro afterwards.
6. **Effect chains.** Our generated sounds have no effect chain; a "Distortion Guitar"
   probably plays clean in Guitar Pro. Owner to listen (`probes/ours/probe-2-…`, track
   "Program 30"); options: a neutral chain of our own, or leave it.
7. **11-tuplets:** Guitar Pro's own conversions read 9–13 as :8 like us; only one of its
   files (`advanced_ornaments`) has 11:4. Leave unless a file shows otherwise.
8. The 4 originals we cannot import (note values below 1/128) and the 142 GP3 files our
   reader refuses: what does Guitar Pro make of them?
9. A field-level GP3–5 audit (compare the `gscore-gp` song read from the old file with
   the one read back from our save), the `Muted` note lost in one band file.

Before handing over: `cargo xtask ci`, the Windows/macOS cross clippy.

## Saving efficiently (Save sharing: off, ready to turn on)

**Why:** our writer gives every beat its own `<Rhythm>` and writes every note, beat, voice
and bar out, even identical ones. Guitar Pro's own files refer to identical elements by id
(a repeated riff is stored once). Measured on the band songs: 3.76 MB in all unshared,
0.86 MB with Rhythms, Notes and Beats shared; Guitar Pro's own saves of them 2.38 MB
(they also hold derived note properties we leave out). A 21-track song's `score.gpif`:
5.1 MB unshared.

**How:** `gscore_gp::io::gpif_share::share_identical(xml, sharing)` shares identical
elements bottom-up (Rhythms → Notes → Beats, and with `Sharing::All` also Voices → Bars),
remapping the id lists, and numbers the kept elements 0, 1, 2, … without gaps (c3a85cf6;
Guitar Pro needs that). Two levels:

- `Sharing::GuitarPro` (Rhythms, Notes, Beats): what Guitar Pro's own files share. Meant
  for Save.
- `Sharing::All` (also Voices, Bars): smallest; only for share links, which only
  GuitarScore reads (`gscore-io::share_bytes`, Brotli on top, `#s=` fragment). Guitar Pro
  never writes shared voices or bars, so do not use it for files.

**State:** Save shared (2b9db920), then Guitar Pro 7 refused both shared files, and Save
went back to writing everything out (716db01e, which also removed the size test from
`crates/gscore-io/tests/test_testdata.rs`). The cause was ids with gaps (fixed in
c3a85cf6). The owner's check of `2-multi_staff-shared-dense-ids.gp` opened in Guitar Pro 7
(2026-12-04), so the dense-id sharing is confirmed for that file.

**To turn it on again:**
1. In `crates/gscore-gp/src/io/gpx/write.rs` (`write_gp_bytes`), share the XML again with
   `Sharing::GuitarPro` after `gp7_gpif(…)` (the lines 716db01e removed; `git show
   716db01e` has them), and restore the size test it removed.
2. `guitar_pro_problems` must still pass on every test file and on the old collection
   (`GSCORE_GP_CHECK_DIR`); it checks references and dense ids, so it covers sharing.
3. Since then the save gained articulations, written pitches and generated sounds: notes
   that differ only in those are no longer identical, so check that the size gain holds
   (band songs, the 21-track song).
4. Regenerate `ours/` and `probes/ours/` in the reference folder with sharing on and let
   the owner run the script on both; read the screenshots (full scores, icons).
5. The round trip tests (`every test song → save → read back` equal) must pass unchanged.

## What other projects do (read 2026-12-04)

- **alphaTab** (`exporter/GpifWriter.ts`, `GpifSoundMapper.ts`,
  `importer/Gp3To5Importer.ts`): writes `Midi/<program>` sounds (Guitar Pro shows those
  as "?"; we no longer do), drum notes pitch C octave −1, `FretCount` 24, GP3–5 tuplets
  3→2, 5–7→4, 9–13→8.
- **oxiguitar-guitarpro** (Rust): checked in Guitar Pro 7.6; a sound from Guitar Pro's
  library for every track; drums channel 9 port 0; 95-articulation drum kit; `FretCount`
  1..36.
- **pyguitarpro**: GP3–5 binary layouts (its chord, beat and tie handling are good
  references). Mistake to know: it reads a track's channel as an index into all 64
  channels; real files count it within the port.
- **TuxGuitar** (on disk), **TabForge** (alphaTab's writer plus patches).
