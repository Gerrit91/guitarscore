# M34: The layout arranger

**Status:** designed with the maintainer on 2026-12-29. Steps 1 to 3 and 5 to 7 are
built (eye button or View menu › Views and layouts…), and Guitar Pro's lines can be taken over;
waiting for the maintainer's look.

The bars per line are set per section of the song, not by line breaks. The lines are worked out
from these rules after every edit.

## Why not line breaks, as Guitar Pro has them

Guitar Pro 7 offers forced line breaks, prevented line breaks and a number of bars per line for
the whole track or from the current system on. All of these fix a result, not a wish:

- **They go stale.** Add or delete a bar before a break and the break makes no sense any more. A
  different paper size leaves half-empty lines.
- **They ripple.** One more bar on a line takes it from the next line, which then has to be filled
  up as well, perhaps to the end of the score.
- **They cannot be seen.** Nothing on the page says why a line ends where it does.
- **They are several tools for one question**, and one overrides the other.
- **There are two sets of them**, one per track and one for the view with all tracks.

A text document has the same trouble with forced line breaks, and the same answer: what stays
through every edit is its structure, the sections and paragraphs. A song's structure is its
sections. A rule for a section still holds when bars come and go, and since a section starts on a
new line, an edit in the verse changes the lines of the verse only.

## The arranger

The window *Views and layouts* has it as its first tab, *Layout*. The table at its left lists the views:
all tracks, the song's score views and every single track; the title names the one chosen, and the
score behind shows it. **All tracks, and every single track, has a layout of its own**, automatic
at first: a track alone usually needs other lines than several together (maintainer).

Every track and score view has a choice **Based on**: *Automatic* (usual for a track), *All tracks*
(usual for a score view) or a score view, which may be based on another in turn, but never in a
circle. What a view is based on gives all values it does not set itself; these are gray, and
changing one overrides it in that view only. A duplicate of a score view is based on its original:
only the layout goes along with it, tracks and staves are copied once (decided with the
maintainer). Lines set by hand are never taken from another view, so a duplicate gets a copy of
them. When a view is deleted, those based on it get its rules and keep their lines.

Both tables work alike: the last row adds something, and a row's own buttons stand at its right.
Only the whole song and the sections that differ have a row; others are added with **+**. A trash
can takes a row's own values out again, and the arrow in the view's row all of them, with the
lines set by hand. A score view also shows the sections it inherits. The score changes at once, and a click on a section shows it there.

| All tracks | Bars per line | Even grid | Section start | Last line |
|---|---|---|---|---|
| **Whole song** | auto, or a number | off | on a new line | auto |
| Solo | 3 | as the song | as the song | as the song |

- **Bars per line.** *Auto* fits as many as read well. A *number* is taken literally.
- **Even grid** ("static width" in the discussion). Every bar has the same width: with 4 bars per
  line each is a quarter of the line, so the bar lines stand below each other. Off by default, as
  a dense bar gets no more room than an empty one.
- **Section start.** *Flows on*, *new line* or *new page*. The default is a new line without the even
  grid, and flowing on with it. A section with a number of its own always starts on a new line,
  since one line cannot follow two numbers.
- **The same for every section of that name**: a shortcut, as each row is set by itself.
- **A song without sections** has the first row only, and a hint that sections give more control.

### Leftover bars

Decided after the first version was tried: a short last line looks unusual, with and without the
even grid. **Last line** is *auto*, *stretch*, *join line before* or *leave short*. *Auto*:

- Up to half a line of leftover bars (one or two at 4 per line) join the line before, if no bar is
  crowded there. Otherwise they fill a line of their own.
- More than half fill a line of their own.
- In the even grid such a line has equal bars of its own, so its bar lines do not stand below
  those of the lines above.
- Without a number of bars, a few left over that do not fit on the line before share its bars, so
  that the last two lines are about equally full.

### Crowded lines

A number is kept even when the notes get crowded; the user decides. All crowded bars are listed
in a table of their own below the rules, each with its section and a button *Make it fit*. A click
on one shows its line above the window, with all staves or at least those with the crowded notes. *Make it fit* gives the
section the most bars per line that leave none crowded: the score is laid out with one number
after the other as it is shown. If even one bar is too many, the section becomes automatic.
Notes are crowded where they touch their neighbors; that a line is squeezed is not enough.
While the window or the design mode is open just these notes are orange in the score. The score
keeps its shortcuts meanwhile, but for a name being typed.

### Multi-bar rests

They may break the rules above, because they make a part clear to read. Maintainer: 16 bars' rest
at 4 bars per line look right on a line of their own; squeezed into one bar's place they are too
dense.

- A rest of at least as many bars as fit on a line has a line of its own.
- With *auto* that is 4 bars on an upright A4 page, and more on a longer line (landscape, a
  smaller scale), in proportion to its length.
- A shorter one takes about half the places its bars would need, rounded up: 2 bars' rest take
  one, 3 take two. To be judged on the page once it is built (maintainer: hard to imagine).
- Open: whether a section that is only a multi-bar rest needs a new line of its own.
- Proposed: the lines stay as they are while the cursor opens a rest for writing.

Turning multi-bar rests on or off works the lines out again. With fixed breaks it spoils them.

### One bar more or fewer on a line

The one exception made by hand, in design mode: a line gets one bar more or fewer, and the rest of
its section is counted again. It is kept as "line 2 of the solo has 5 bars", so edits in other
sections do not touch it. It is orange in design mode, as everything changed by hand, and listed
below its section in the arranger, where it can be taken away. **The layout always applies, and a
line set by hand overrules it**; there is no switch between the two (maintainer). It applies to the view it was made
in, because a track with multi-bar rests has other lines than all tracks together.

Page breaks are set by hand too: a switch in the palette and the Bar menu, listed with those lines.
With several tracks shown, one of any of them counts, and taking it away takes it from all shown.

### Tracks and score views

The same song is shown in several ways: one track alone, all tracks together, or a score view
(the strings, the rhythm section). Today each track has its own line breaks, and everything with
more than one track shares a second set, so breaks made for all tracks also cut the lines of a
score view with two.

Decided:

- **A track alone stands by itself**, unless it is based on others. Changing all tracks does not
  touch it, nor the other way.
- **A score view** takes from its base what it leaves open. For a section the order is: the view's
  section, the section in each of its bases, the view's whole song, each base's whole song. A solo
  set once for all tracks thus holds in a score view with another number for the rest.
- A score view can have rules while all tracks have none; only that view is arranged then.
- The rules follow their track or score view when it is moved or renamed.
- *Auto* fits the bars to the view's densest track. A multi-bar rest is one only where every
  track shown rests, so its room is worked out per view.
- Proposed: one bar more or fewer on a line belongs to its view as well.
- Tablature, notation or both make no difference to the rules or the lines set by hand.
- **Screen views** have no paper: the vertical one fills the window and the horizontal one is a
  single line, so both leave the rules aside, as they leave line breaks aside today.
- Printing and PDF use the rules of the view that is printed.

### What goes

- *Prevent line break* and *bars per line from a bar on* were built on 2026-12-29 and taken out
  again before they reached `main`. Files from Guitar Pro 5 with a prevented break keep it as
  before.
- The bars per line window gives way to the arranger; its tile in the palette opens that.
- Line breaks by hand are gone from the menus, page breaks stay. The lines of existing files stay
  in the file and can be taken over once (see below).

## What people want to do

To be thought through with the maintainer: Guitar Pro's way is easy to understand but takes many
steps. Each wish should take few steps here without having to know the rules.

| Wish | Now | Missing |
|---|---|---|
| The same number of bars on every line | All tracks, one list | |
| Bar lines below each other | All tracks, one list | |
| The dense solo with fewer bars | the solo's row, one list | reaching it from the solo itself |
| Room to turn the page: the solo on a new page | the solo's row, one list | reaching it from the solo itself |
| One line looks bad, one bar more or fewer there | design mode, one click at the line's end | |
| A printed part for one player | the view's own rules | |
| The song on one page | trying numbers and score sizes | "fit on so many pages" |
| Keep the lines of a Guitar Pro file | one button above the table | |

The two that start from a place in the score suggest a way in from there, such as the right-click
menu of a section or a line.

## Working together with Guitar Pro

Guitar Pro 7 keeps the lines in a file as the number of bars on each: `ScoreSystemsLayout`
(`"4 4 2"`) for all tracks, `SystemsLayout` for each track, and a default number beside each. It
has no page breaks and no rules per section.

- **Opening.** The arranger lays the song out, on *auto* at first. If the file has lines that
  somebody chose and they are not those shown, a button above the table takes them over in one
  undo step: each section gets the number of bars most of its lines have, and the others become
  lines changed by hand. The score then has exactly the lines of the file. The other tracks laid
  out there get theirs too, unless they have a layout here already.
- **Told quietly.** The bell has an entry for such a file, without opening, if another program
  saved it last and nobody has set a layout here.
- **Untouched lines are not offered.** Guitar Pro gives every new song 3 bars per line for a
  track and 4 for all tracks. Of 578 stored layouts looked at, 460 were just that, 38 were empty
  and 80 were not. Whether those were made by hand or by a program fitting the bars cannot be told
  from the file.
- **Saving.** We write both: the rules, for GuitarScore, and the lines they lead to in Guitar
  Pro's own fields. Guitar Pro should then show the same lines, for the full score and for every
  track. `ScoreSystemsLayout` gets the lines of the tracks Guitar Pro shows together (the eye in
  its track list). Score views have no field there; their rules are ours alone.
- **Where the rules are kept**: to be decided, in attributes as our page breaks are now or in our
  part of the notes as moved marks are. They have to survive a save in Guitar Pro if at all
  possible.
- **Edited in Guitar Pro in between.** When the lines in the file are not the ones our rules
  lead to, someone changed them there. Proposed: the lines in the file win, and the arranger
  offers to apply the rules again.
- **Not carried over**: the even grid, if Guitar Pro has no such setting, and new pages. The save
  notes say so, as for everything else a format lacks.
- Guitar Pro 3 to 5 files have line breaks per bar; they get the resulting ones.
- Share links and MusicXML: the link carries the rules, MusicXML the resulting line and page
  breaks.

To check in Guitar Pro 7: that it shows the saved lines as they are, also when they are crowded;
how it counts a multi-bar rest in `SystemsLayout`; and what it leaves of our rules after a save.

## Steps

1. [x] The rules in the model, with commands, undo, saving, diff and merge.
2. [x] The lines worked out from them: auto, a number, starts, leftovers, the even grid,
   multi-bar rests.
3. [x] The window with the live score, and a warning on crowded rows. First version to try.
4. [ ] Guitar Pro's own fields written from the rules, and changes made there noticed. (Taking
   its lines over is done.)
5. [x] One bar more or fewer on a line, in design mode.
6. [x] Overrides per view: a track alone, a score view.
7. [x] The bars per line window and the break commands taken out of the menus.

Chosen while building, to be judged on the page:

- With the even grid, *auto* takes as many bars as fill a line on average, but no bar gets less
  room than its notes need: one dense bar means fewer bars per line in its whole section.
- The grid starts after the clef, at the same place on every line, so bar lines stand below each
  other in the whole song. An indent is taken off the first bar.
- A short rest takes fewer places than its share when the line has at least half of them left.
- The bars before a long rest are a last line too, by the same rule.
- Notes keep at least a quarter of the room they need. Where that is not enough the lines hold
  fewer bars than their number, and the row says so.
- The rules are kept in our part of the song's notes, a section's by its name. Merging takes each
  section by itself.
- Line breaks and the track's bars per line are off (kept, not deleted); page breaks by hand
  still count.

Squeezing a line below its natural width was built for *Prevent line break* and can be used again
for step 2: commit `dbc275d5`, `crates/gscore-layout/src/system.rs`.

## Done when

- A song's layout is set in one window, and adding or deleting bars never leaves a line that makes
  no sense.
- A song laid out in Guitar Pro has the same lines here after one click, and a song arranged here
  has the same lines in Guitar Pro 7.
