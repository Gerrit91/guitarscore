# Handoff: saving Guitar Pro 3–5 files as GP7 (2026-12-04)

A private collection of about 48,700 old tabs (GP3, GP4, GP5, a few PTB and MIDI; other
bands' songs, so never in the repo) was run through `gscore-cli convert` (import, save as
GP7, read back, compare the songs; nothing is written when they differ). The run was
stopped after 11,265 files:

- 9,877 saved with no difference;
- about 980 would change the song (the save refuses without `--allow-losses`);
- a few hundred cannot be imported (mostly "note value is not a power of two" and other
  invalid songs, PowerTab not supported).

700 of the refused files were checked again with Save not sharing anything: all differ the
same way, so these are gaps in the GP3–5 → GP7 path, not caused by the sharing pass.
Differences, by how many of those 700 files show them:

| files | difference |
|---|---|
| 171 | lyrics change (text or start bar) |
| 91 | a section marker's title or colour changes |
| 76 | a note's kind `Unknown` becomes `Normal` |
| 113 | tremolo picking appears where there was none (eighth, 16th, 32nd), or changes speed |
| 31 | a beat's note count changes |
| 20 | a grace note's speed changes (fast/normal/slow) |
| 14 | the song's tempo changes |
| 11 | tapping is lost |
| ~15 | a note's dynamic `ppp` becomes another (probably GP3/4's "no dynamic") |
| 2 | a voice's beat count changes |

How to reproduce: `gscore-cli convert <file> -o /tmp/x.gp` prints the differences. A
script that runs a folder and groups them is easy (see the session of 2026-12-04).

## What `convert` cannot see

The check compares our song model before and after the save. Something the importer reads
but the model has no place for is lost before the comparison and goes unnoticed. For GP7
files the XML audit (`gscore-cli audit`, `cargo xtask corpus`) counts every element and
covers that. For GP3–5 the same is still missing; the idea: compare the `gscore-gp` song
read from the old file with the one read back from our GP7 save, field by field (the
binary reader parses every byte into `gscore-gp`'s structs, so that is where a loss would
show).

## Empty scores in Guitar Pro 7 (fixed 2026-12-04, Guitar Pro check pending)

Our GP7 saves opened in Guitar Pro 7 with every bar empty, and clicking a drum track
crashed it. Bisected with the owner (one changed part per file): Guitar Pro 7 needs each
track's `<InstrumentSet>` with its articulation table, and on each note its
`<InstrumentArticulation>` and the `ConcertPitch` and `TransposedPitch` properties (the
`Midi` property is not needed). The save audit had called all of them "rebuilt by Guitar
Pro". Now a file's own values are kept, and a song from another format, a new track or an
edited note gets them worked out (`gpif_export/instrument.rs`; the drum table is Guitar
Pro's from `testdata/basic/multi_staff.gp`). On 65 Guitar Pro files (176,183 notes) the
worked-out values match Guitar Pro's except the spelling of 62 notes. The audit no longer
accepts losing them. Still open from the audit: one `Muted` note lost in one band file
(older than this fix).

## Save sharing (Guitar Pro check pending)

Save does not share repeated rhythms, notes and beats any more (716db01e): Guitar Pro 7
refused both shared files. The likely cause, ids with gaps, is fixed (c3a85cf6; Guitar
Pro's own files number 0, 1, 2, …). `~/Dropbox/guitarscore-gp-check` holds
`1-multi_staff-unshared.gp` (control) and `2-multi_staff-shared-dense-ids.gp`. File 2 opened (2026-12-04), so the dense ids are right;
turn sharing on again in `gpx/write.rs` (and restore the size test).
