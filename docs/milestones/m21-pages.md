# M21: Pages, multi-track scores and print

**Status:** ~98 % (2026-12-23). Pages, page setup, breaks, multi-track systems with editing
across staves, score views, PDF export and printing are done. One item is left, printing
directly on Windows, and it waits for `winprint`; the checks on real devices are open.

## What is missing

Most important first.

- [ ] **Printing directly on Windows.** The PDF opens in the default viewer there
      (maintainer, 2026-12-23): `craft-print`'s Windows part needs about 70 crates to build,
      among them `aws-lc-sys` (C), for a PDFium download that is switched off. To do once
      `winprint` makes them optional.
- [ ] **Checks on real devices**, which the tests cannot do: a page on paper (an A4 score on a
      printer set to Letter), whether an iPhone's share sheet offers Print, and printing on
      Windows and macOS.

## Done since the original plan

- [x] A first line of music that does not fit under the title starts on page 2, and a track
      taller than a page is split between its staves (a piano's hands); one staff's notation
      and tab stay together (maintainer, 2026-12-23).
- [x] Multi-track line breaks stay on their bars when bars are inserted, deleted or moved,
      and are merged bar by bar (2026-12-23).
- [x] Bars per line with several tracks: the smallest limit any shown track has
      (maintainer, 2026-12-23).
- [x] Native printing: File › Print… (Ctrl+P) through CUPS on Linux and macOS with a print
      window (preview, 1, 2 or 4 pages per sheet), the browser's print dialog, and a phone's
      share sheet (`craft-print`, 2026-12-23).
- [x] One bracket joins all tracks of a system, a two-staff track's brace left of it
      (maintainer, 2026-12-23).
- [x] The shown tracks (one, all or a score view) are remembered for each file, with the
      cursor and the selection (2026-12-23).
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
