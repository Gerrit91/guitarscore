# Workflow spec

The maintainer's spec of the actions used constantly in Guitar Pro (moved here from
`AGENTS.md` section 7 on 2026-12-18). Each is a named command in `gscore-edit`; the ids are
the ones the keymap binds keys to. **Do not guess keys.** Leave the key column empty until
the maintainer fills it in. The built-in keymap (`crates/gscore-edit/src/keymap.rs`) is
the source of the keys; `docs/manual/keyboard.md` lists them for users.

| Command id | What it does | Default key | Notes |
|---|---|---|---|
| `command_palette` | find and run actions | Ctrl+Shift+P, Ctrl+Space | Tools menu, [GP8 reference](https://www.guitar-pro.com/docs/gp8/tools/command-palette) |
| `cursor_left` / `cursor_right` | move cursor to previous/next beat | Arrow Left / Arrow Right | |
| `cursor_measure_start` / `cursor_measure_end` | first/last beat of the bar (its start when empty) | Home / End | |
| `cursor_home` / `cursor_end` | start/end of the tab (track) | Ctrl+Home / Ctrl+End | |
| `select_all` | select every bar of every track | Ctrl+A | copy, cut and delete then act on the whole song |
| `cursor_up_string` / `cursor_down_string` | move cursor between strings; on standard notation move the note by a line or space within the key | Arrow Up / Arrow Down | |
| `cursor_line_up` / `cursor_line_down` | on standard notation move the cursor and leave the note; on the tab between strings | Ctrl+Alt+Up / Ctrl+Alt+Down | |
| `enter_note` | write the note of the cursor's line (standard notation) | Enter | |
| `enter_fret` | type a fret number on the current string  | [0-9] | For multi-digit numbers there is a small time window ~0.5s in which a second digit can be provided |
| `set_duration` | set note/beat duration | + / - | Plus makes the note shorter, minus makes it longer |
| `insert_beat` / `delete_beat` | add/remove a beat | insert / delete | Using `cursor_right` also adds a bit if the last note in the bar is reached and the bar is still not complete |
| `insert_measure` / `delete_measure` | add/remove a bar | ctrl+insert / ctrl+delete | Also works over multiple bar selections |
| `copy` / `cut` / `paste` | on selection (beats or bars) | ctrl+c, ctrl+x, ctrl+v | As Guitar Pro: pasted beats replace the selected beats whatever their size (extra copied beats are added, extra selected ones removed); with only the cursor, copy takes its beat and paste overwrites from the cursor. A multi-bar beat range starting partway through a bar starts at the cursor. Whole bars replace whole bars, and a partial final bar replaces as many beats as were copied. Copy then paste with a selection of every track unchanged duplicates the bars after it (a one-track bar selection, as the score makes, is pasted over); `copy_all_tracks` (ctrl+shift+c) copies every track's bars (of a beat selection in the score: the whole bars it touches); `paste_around` (ctrl+shift+v or ctrl+shift+Insert) asks before or after the selection or at a bar typed in, whether to add or overwrite the bars there, how many copies, and which of their time signatures, tempo, sections and texts come along |
| `undo` / `redo` | there history should not be limited and ideally persisted | ctrl+z / ctrl+y | |
| `play_pause` / `stop` | Starts / stops the playback | space | |
| `clear_note` | remove the note on the cursor's string | | unbound |
| `previous_measure` / `next_measure` | cursor to the first beat of the previous/next bar | Ctrl+Left / Ctrl+Right | |
| `save` | save the file | ctrl+s | |
| `close_tab` | close the active tab (asking about unsaved changes) | ctrl+w | Leaves an empty workspace when the last tab closes |
| `edit_beat_text` | text written above the current beat | t | the dialog's text field takes the keyboard at once (Guitar Pro's shortcut) |
| `toggle_step_entry` | step entry on/off: every note, chord or rest entered moves the cursor on (M23) | Shift+N | as MuseScore's note input; also a button beside the voices in the edit palette's Note input, and the Tools menu. In the mode: a-g notes by name, A-G into the chord, alt+digit a fret into the chord, r a rest, Escape leaves |
