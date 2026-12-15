# M21: Pages, multi-track scores and print

**Status:** about 80 % (checked in the code 2026-12-15). Pages, page setup, breaks,
multi-track systems with editing across staves, score views and PDF export are done; six
items are open, all kept by the maintainer (2026-12-15).

## What is missing

Most important first.

- [ ] **Multi-track line breaks move with inserted and deleted bars** (a bug). The all-tracks
      view's breaks (`score_systems_layout`, read by `Song::score_line_breaks` in
      `gscore-model/src/edit/page.rs`) are not touched by `insert_measure`,
      `delete_measure` or `move_measures` (`edit/measures.rs`), so after an insert they land
      on the wrong bars. A track's own breaks live on its bars and move already.
- [ ] **Remember the shown tracks.** A tab starts with `ScoreTracks::default()` (the
      cursor's track, `app/tab.rs`); the choice of all tracks or a score view is lost when
      the song is closed or the app restarts. Remember it per file.
- [ ] **Bars per line with several tracks.** The limit is ignored when several tracks are
      shown (`gscore-layout/src/score/mod.rs`, `!multi`); it should apply there too.
- [ ] **Native printing** with `craft-print` (CUPS, the Windows spooler) from the PDF we
      already write, instead of printing from a PDF viewer.
- [ ] **A bracket joining all tracks of a system,** as band scores and Guitar Pro draw it
      (each track has its own brace or bracket already).
- [ ] **A single track taller than a page** is split over pages, as systems of several
      tracks are since 2026-11-15 (`score/split.rs`).

## Done since the original plan

- [x] Track names on later systems: every system shows the short names, upright
      (2026-11-16).
- [x] The page layout preview with several tracks: it lays out the chosen view's tracks and
      options as printed (`print_options`, 2026-11-26).

## Original text

As it stood in `AGENTS.md` section 9 until 2026-12-15:

- **M21** (2026-11-03 to 11-05): pages and page setup, breaks, multi-track systems with
  editing across staves, five score views, PDF export.
- **M21 backlog** (maintainer, 2026-11-05): native printing, a bracket or brace, rotated names
  on later pages, the bars-per-line limit and the Settings preview for several tracks,
  remembering the shown tracks, moving multitrack breaks when bars are inserted or
  deleted.

## Related

- `docs/devlog.md`: "2026-11-03 — Milestone M21 planned", "2026-11-05 — M21: multi-track scores and editing across staves"
