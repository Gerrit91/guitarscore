//! Headless command-line tools for working with Guitar Pro files without the GUI.
//!
//! Argument parsing and help come from clap: every subcommand is a variant of [`Command`],
//! and its doc comment is its help text. A new subcommand gets a variant, a module, and a
//! match arm in [`run_cli`].

mod audio_loop;
mod audit;
mod bench;
mod commands;
mod control;
mod convert;
mod diff;
mod diff_text;
mod dump;
mod edit;
mod format_arg;
mod gui;
mod info;
mod input;
mod keymap;
mod legend;
mod merge;
mod midi_import;
mod musicxml;
mod play;
mod plugins;
mod render;
mod report;
mod roundtrip;
mod sync;
mod update;

use std::ffi::OsString;
use std::fmt;
use std::path::PathBuf;

use clap::error::ErrorKind;
use clap::{Parser, Subcommand};

/// Headless tools for Guitar Pro files.
#[derive(Debug, Parser)]
#[command(
    name = "gscore-cli",
    version = gscore_version::VERSION,
    after_help = "Supported formats: .gp3, .gp4, .gp5, .gpx (Guitar Pro 6), .gp (Guitar Pro 7+), .tg (TuxGuitar), .mid, .musicxml and .mxl (read only)"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Show format, title, tempo, tracks and tunings of a Guitar Pro file
    ///
    /// Prints the file's format, metadata, measure count, and each track with its tuning
    /// (note names, lowest string first). Then lists issues that do not prevent opening the
    /// file, such as measures that are not filled or several notes on one string (the first
    /// 10, and how many more). The format is detected from the file's content, not its
    /// extension.
    Info {
        /// The Guitar Pro file to read
        file: PathBuf,
    },
    /// Print the tablature of a Guitar Pro file as ASCII tab
    ///
    /// One row per string, highest first, labelled with the open string's note name. Each
    /// beat is as wide as its length (a whole note is 24 columns), all voices share one time
    /// grid, and long tracks wrap at measure boundaries. Dead notes are shown as `x`, tied
    /// notes as `L`. Effects use the usual ASCII-tab symbols: `h`/`p`, `b`/`r` with the
    /// target fret, `/`/`\`, `~`, `tr`, `t`, `TP`, `*` and harmonic nodes in brackets,
    /// `>` and `.`. Palm mutes and let ring go on rows under the staff (`PM----|`,
    /// `LR----|`). `gscore-cli legend` lists every symbol. Tracks that are not string
    /// instruments (drums, voice, ...) are listed without tablature.
    Dump {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// Only this track (1-based, as `info` numbers them)
        #[arg(long)]
        track: Option<usize>,
        /// Maximum line length before wrapping to the next system
        #[arg(long, default_value_t = 80)]
        width: usize,
    },
    /// Write a song as a MIDI file (.mid)
    ///
    /// Plays the song through the sequencer and writes a Standard MIDI File: one track per
    /// song track with its instrument, volume and pan, tempo changes, and repeats played
    /// out. Ties are held, dead notes are short, harmonics sound at their harmonic pitch.
    /// Bends, slides and other effects are not played yet.
    Midi {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The MIDI file to write
        #[arg(short, long)]
        output: PathBuf,
        /// Only these tracks (1-based; repeat for several)
        #[arg(long = "track", value_name = "N")]
        tracks: Vec<usize>,
    },
    /// Write a song as a MusicXML file (.musicxml)
    ///
    /// MusicXML 4.0, which other notation programs read: every track is a part, a track with
    /// notation and tablature has a staff for each. Tones, volume and pan changes, page layout
    /// and media are not written.
    Musicxml {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The MusicXML file to write (.musicxml or .xml)
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Write a song as an audio file (WAV, FLAC, MP3, Ogg Vorbis or M4A)
    ///
    /// Renders the song offline with the built-in synthesizer at 44.1 kHz and writes it in
    /// the format the output's extension names: 16-bit WAV, 24-bit FLAC, or MP3, Ogg Vorbis
    /// or AAC (.m4a) at 256 kbit/s. Needs a SoundFont (.sf2), given by --soundfont, the GSCORE_SOUNDFONT
    /// variable, or found in the usual places. Every note, effect, repeat and fermata of
    /// the playback sequence is rendered; the metronome is not.
    Wav {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The audio file to write: .wav, .flac, .mp3, .ogg or .m4a (not with --stems)
        #[arg(short, long, required_unless_present = "stems")]
        output: Option<PathBuf>,
        /// Only these tracks (1-based; repeat for several)
        #[arg(long = "track", value_name = "N")]
        tracks: Vec<usize>,
        /// The SoundFont (.sf2) to render with
        #[arg(long, value_name = "FILE")]
        soundfont: Option<PathBuf>,
        /// Play guitar and bass tracks with the modelled strings (experimental, M22)
        #[arg(long)]
        modelled: bool,
        /// Write one WAV per track into this folder instead of one file (stems, for mixing
        /// elsewhere); `--output` is not used then
        #[arg(long, value_name = "DIR", conflicts_with = "output")]
        stems: Option<PathBuf>,
        /// How the stems are written
        #[command(flatten)]
        format: play::StemOptions,
    },
    /// Find where a song's bars lie in a recording of it (the app's automatic sync)
    ///
    /// Matches the song's notes with the recording (WAV, FLAC, MP3, Ogg, M4A, ...) and
    /// prints each placed bar's time in the recording and its tempo against the bar before.
    Sync {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The recording of it
        recording: PathBuf,
        /// A bar placed by hand, as BAR=SECONDS (its first pass): it stays, and the other
        /// bars are looked for near the path the placed ones give (repeatable)
        #[arg(long = "pin", value_name = "BAR=SECONDS")]
        pins: Vec<String>,
        /// The band kept to a click: the bars between pinned ones are spaced by the
        /// written tempo, instead of where the music puts them
        #[arg(long)]
        steady: bool,
    },
    /// List the MIDI output ports `play` can use
    Ports,
    /// List audio input names and device IDs without starting capture
    AudioInputs,
    /// Measure a cable (or an effect) between an output and an input of an audio interface
    ///
    /// Without options: lists the outputs and inputs with their channels. With all four it
    /// plays short quiet clicks on the chosen output, finds them on the input and prints
    /// the delay for each start of the streams, and whether it stays the same (M32).
    /// Nothing but the chosen output plays. Turn speakers on that output down first.
    AudioLoop {
        /// The output device's ID
        #[arg(long, requires_all = ["input", "send", "back"])]
        output: Option<String>,
        /// The input device's ID (of the same interface)
        #[arg(long, requires = "output")]
        input: Option<String>,
        /// The output channel the cable starts at, from 1
        #[arg(long, requires = "output", value_parser = clap::value_parser!(u16).range(1..=64))]
        send: Option<u16>,
        /// The input channel it ends at, from 1
        #[arg(long = "return", requires = "output", value_parser = clap::value_parser!(u16).range(1..=64))]
        back: Option<u16>,
        /// How often to open the streams and measure
        #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u32).range(1..=100))]
        starts: u32,
        /// The clicks' peak level in dBFS (-60 to -6)
        #[arg(long, default_value_t = -20.0, allow_negative_numbers = true)]
        level: f32,
    },
    /// Play a song with the built-in synthesizer or to a MIDI output port
    ///
    /// Plays the song and returns when it has finished. By default the built-in
    /// synthesizer plays it on the default audio device, with the SoundFont (.sf2) given by
    /// --soundfont, the GSCORE_SOUNDFONT variable, or the first one installed in the usual
    /// places (/usr/share/soundfonts, /usr/share/sounds/sf2, ~/.local/share/soundfonts).
    /// With --port, or when no SoundFont is found, the song goes to a MIDI port instead,
    /// such as FluidSynth or a hardware synth; `gscore-cli ports` lists them.
    Play {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// Play to this MIDI output port (part of its name, as `ports` lists it)
        #[arg(long, conflicts_with = "soundfont")]
        port: Option<String>,
        /// Play with the built-in synthesizer and this SoundFont (.sf2)
        #[arg(long, value_name = "FILE")]
        soundfont: Option<PathBuf>,
        /// Start at this measure (1-based; its first pass if it repeats)
        #[arg(long, value_name = "MEASURE", default_value_t = 1)]
        from: usize,
        /// Only these tracks (1-based; repeat for several)
        #[arg(long = "track", value_name = "N")]
        tracks: Vec<usize>,
        /// Speed factor: 0.5 is half speed, 2 double speed
        #[arg(long, default_value_t = 1.0)]
        speed: f32,
        /// Play guitar and bass tracks with the modelled strings (experimental, M22)
        #[arg(long)]
        modelled: bool,
    },
    /// Draw a score of one or more tracks as an SVG image, a PDF or a PNG image
    ///
    /// Lays out one track, or several together (title, tuning, tempo, then the measures
    /// broken into lines on an A4-wide page: standard notation and tab as each track shows
    /// them, a percussion staff for drums; several tracks are stacked in every system with
    /// their beats lined up) and writes it as SVG, or as PDF when <OUTPUT> ends in .pdf, or one page as an image when it ends in .png. The SVG uses
    /// the chosen music font and Noto Sans by name (bundled in assets/fonts/); install them
    /// to view it correctly. The PDF lays the track out on pages with the song's page setup
    /// (paper, margins, score size, header and footer) and embeds the fonts.
    Render {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The SVG, PDF or PNG file to write
        #[arg(short, long)]
        output: PathBuf,
        /// The page a PNG shows. Default: the first
        #[arg(long, value_name = "N")]
        page: Option<usize>,
        /// Dots per inch of a PNG image (36 to 1200). Default: 300
        #[arg(long, value_name = "N", value_parser = clap::value_parser!(u16).range(36..=1200))]
        dpi: Option<u16>,
        /// Leave out the paper behind a PNG image (transparent background)
        #[arg(long)]
        transparent: bool,
        /// A track to draw (1-based, as `info` numbers them); repeat it for several tracks,
        /// drawn in the order given. Default: track 1
        #[arg(long = "track", value_name = "N")]
        tracks: Vec<usize>,
        /// Draw every track of the song together
        #[arg(long, conflicts_with = "tracks")]
        all_tracks: bool,
        /// With several tracks, leave a track out of a line where it has no note (the
        /// first line shows every track)
        #[arg(long)]
        hide_empty_staves: bool,
        /// Write a run of bars where every track rests as one multi-bar rest (a thick bar
        /// with the number of bars above it), as parts are printed
        #[arg(long)]
        multi_bar_rests: bool,
        /// The music font the score is drawn with
        #[arg(long, value_enum, default_value = "bravura")]
        music_font: render::MusicFontArg,
        /// How much room the notes get (in a PDF or PNG only where the bars per line are
        /// automatic)
        #[arg(long, value_enum, default_value = "normal")]
        note_spacing: render::NoteSpacingArg,
        /// Color theme
        #[arg(long, value_enum, default_value = "light")]
        theme: render::ThemeArg,
    },
    /// Save a Guitar Pro file in another (or the same) format
    ///
    /// Reads <FILE> and writes it to <OUTPUT> in the format given by --to or by the output's
    /// extension. Guitar Pro 7+ (.gp) is saved; the older formats (.gpx, .gp5, .gp4, .gp3)
    /// are exported as File › Export does. The song is checked before anything is written:
    /// if the format would lose something, the differences are listed and nothing is
    /// written (unless --allow-losses). A save keeps an existing output file as
    /// `<OUTPUT>.bak` the first time it is overwritten; the new file replaces it atomically.
    ///
    /// A MIDI file's instruments and tunings are guessed, and so are those of MusicXML parts
    /// without tablature; --midi-track and --midi-grid choose
    /// others (`gscore-cli midi-tracks` lists the guess, and how well the notes fit).
    Convert {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The file to write
        #[arg(short, long)]
        output: PathBuf,
        /// Write in this format instead of the one the output's extension names
        #[arg(long, value_enum)]
        to: Option<format_arg::FormatArg>,
        /// Save even if the format cannot keep everything (the losses are listed)
        #[arg(long)]
        allow_losses: bool,
        #[command(flatten)]
        midi: midi_import::MidiArgs,
    },
    /// Convert every readable file in a folder, in one format, into another folder
    ///
    /// Takes every file that `convert` can read (Guitar Pro, TuxGuitar, MIDI and
    /// MusicXML), writes `name.<extension>` in <OUTPUT>, and calls the same conversion as
    /// `convert`, so losses are refused unless --allow-losses. Existing output files and a
    /// second input with the same output name are skipped and reported. One bad file does
    /// not stop the others; the exit code is an error if any failed.
    ConvertAll {
        /// The folder with the files to convert
        folder: PathBuf,
        /// The folder to write the converted files into
        #[arg(short, long)]
        output: PathBuf,
        /// Write in this format
        #[arg(long, value_enum)]
        to: format_arg::FormatArg,
        /// Search subfolders too, keeping the same subfolders in the output
        #[arg(long)]
        recursive: bool,
        /// Save even if the format cannot keep everything (the losses are listed)
        #[arg(long)]
        allow_losses: bool,
        #[command(flatten)]
        midi: midi_import::MidiArgs,
    },
    /// List the tracks of a MIDI or MusicXML file and how they are imported
    ///
    /// Each track with its notes, range, instrument, sound and tuning as the import guesses
    /// them, and whether its notes fit. With --midi-track and --midi-grid it shows how they
    /// fit other choices; `gscore-cli convert` takes the same options.
    ///
    /// Example:
    ///   gscore-cli midi-tracks song.mid --midi-track "track=2 instrument=bass tuning=B0,E1,A1,D2,G2"
    MidiTracks {
        /// The MIDI or MusicXML file to read
        file: PathBuf,
        #[command(flatten)]
        midi: midi_import::MidiArgs,
    },
    /// Apply editing commands to a Guitar Pro file
    ///
    /// Reads <FILE>, applies the commands, and saves the result with the safe-save procedure
    /// (only Guitar Pro 7+ files, .gp, can be written for now). Commands are given with -c
    /// (repeatable) and/or in a script file (--script). Positions are 1-based. Commands from
    /// -c run in the order given, then the script's lines. If a command fails, nothing is
    /// written.
    ///
    /// Examples:
    ///   gscore-cli edit song.gp -o out.gp -c "set_fret track=1 measure=3 beat=2 string=6 fret=5"
    ///   gscore-cli edit song.gp -o out.gp --script edits.txt
    ///
    /// `gscore-cli commands` lists every command and its parameters.
    Edit {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// The file to write
        #[arg(short, long)]
        output: PathBuf,
        /// A command to apply; repeat for several commands
        #[arg(short = 'c', long = "command", value_name = "COMMAND")]
        commands: Vec<String>,
        /// A script file with one command per line (blank lines and # comments are ignored)
        #[arg(long, value_name = "FILE")]
        script: Option<PathBuf>,
        /// Save even if the format cannot keep everything (the losses are listed)
        #[arg(long)]
        allow_losses: bool,
    },
    /// List the editing commands `gscore-cli edit` accepts
    ///
    /// Prints every command id (and alias), what it does, and its parameters: whether they
    /// are required and their defaults. Positions are 1-based.
    Commands,
    /// Compare two songs and show the changes in words and ASCII tab
    ///
    /// Compares two Guitar Pro files by their music and sound, aligning bars so inserted
    /// and removed bars are named rather than shifting every later bar: song information,
    /// bar headers, per-track field and sound changes, and changed bars drawn old and new
    /// in small ASCII tab (side by side, or one above the other when wider than --width,
    /// default 100). A file that is not a song falls back to a unified line diff.
    ///
    /// `--tab-only` prints only the header, summary line, bar labels and old/new ASCII
    /// tab for changed, inserted and removed bars, leaving out beats in words, sound and
    /// other sections.
    ///
    /// Forms accepted: `gscore-cli diff OLD NEW` (`-L LABEL` labels, `--width N`,
    /// `--color auto|always|never`, `--tab-only`); Subversion's diff-cmd invocation
    /// `-u -L OLD -L NEW
    /// OLD NEW` (other GNU diff flags accepted and ignored); and git's external diff:
    /// seven arguments `path old-file old-hex old-mode new-file new-hex new-mode` (with
    /// `/dev/null` or the empty blob for an added or removed file), or one unmerged path.
    /// Exit codes follow GNU diff (0 equal, 1 different, 2 error); git's form exits 0
    /// when files differ unless GIT_EXTERNAL_DIFF_TRUST_EXIT_CODE is set, as git expects.
    Diff {
        /// The files, labels, or flags (see the forms above)
        #[arg(
            trailing_var_arg = true,
            allow_hyphen_values = true,
            value_name = "ARG"
        )]
        args: Vec<OsString>,
    },
    /// Three-way merge two songs against their common base
    ///
    /// Merges music and sound beat by beat where two edits diverge from a common base,
    /// keeps non-conflicting changes from both sides and writes a valid Guitar Pro file.
    /// Where both sides changed the same thing differently (a beat, a bar whose rhythm and
    /// content both changed, a track added/removed against a change, a sound setting, the
    /// mixer buses or master chain), mine is kept and the conflict is listed. Exit codes:
    /// 0 merged cleanly, 1 merged with conflicts (mine kept in the output), 2 error. With
    /// no --output the result replaces MINE (safe-save, keeping a .bak unless --no-backup).
    /// --path names the file in conflict messages for git's merge driver.
    Merge {
        /// The common base song
        base: PathBuf,
        /// Our song (conflicts keep its side)
        mine: PathBuf,
        /// Their song
        theirs: PathBuf,
        /// Where to write the merged song (default: MINE)
        #[arg(short, long, value_name = "OUT")]
        output: Option<PathBuf>,
        /// Name shown in conflict messages (git's %P)
        #[arg(long, value_name = "PATH")]
        path: Option<String>,
        /// Write no .bak of the replaced file (git's merge driver: git keeps every version,
        /// and its temporary file's backup would stay behind in the working copy)
        #[arg(long)]
        no_backup: bool,
    },
    /// Print a song as stable text for git's textconv driver
    ///
    /// One block per bar and track: a header line, the bar's beats in words, then its
    /// small ASCII tab. Song information and track headers come first; GuitarScore's own
    /// sound block (decoded as sorted key = value lines per track) and summaries come
    /// last. The text is stable across reading and saving, and an edit to one bar changes
    /// only that bar's block.
    DiffText {
        /// The Guitar Pro file to read
        file: PathBuf,
    },
    /// Time the work behind a keystroke on real files
    ///
    /// Opens each file and reports medians of several runs: opening, laying out the
    /// busiest track, building the playback sequence, editing a note and inserting a
    /// measure (each with undo), and an edit plus the layout after it as the app does it.
    /// Build with --release for meaningful numbers (`cargo xtask bench` does).
    Bench {
        /// Guitar Pro files to time
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Fail if a budget is missed: edit and layout within 16 ms, opening within 2 s
        #[arg(long)]
        check: bool,
    },
    /// List the symbols `dump` writes in its ASCII tab
    ///
    /// Prints what every marker after a fret or beat means, and what the rows under the
    /// staff (`PM`, `LR`) mark.
    Legend,
    /// Show the app's key bindings
    ///
    /// Every action id with its keys on this platform, and the built-in keymap. Shortcuts
    /// are changed in the app and kept in its settings. Letters and punctuation follow the
    /// keyboard layout (`+` is `+` wherever the layout puts it); digits enter frets by the
    /// key's position too, so AZERTY's digit row works without Shift.
    Keymap,
    /// List the CLAP and VST3 plugins installed, or check them
    ///
    /// Without paths: the folders CLAP plugins are installed in (`CLAP_PATH`, then the
    /// user's and the system's). A path may be a `.clap` library or a folder. Opening a
    /// library runs its code: a broken plugin can crash this command (the app will scan in
    /// a separate process). With `--check`, every effect is started and a second of sound
    /// runs through it.
    Plugins {
        /// Libraries or folders to look in instead of the system's plugin folders
        paths: Vec<PathBuf>,
        /// Start every effect, run sound through it, save and load its settings
        #[arg(long)]
        check: bool,
    },
    /// Start the desktop application
    ///
    /// Runs the `guitarscore` application, opening <FILE> if one is given, and waits until
    /// it exits; this command fails if the application cannot be started or exits with an
    /// error. The application is looked for next to `gscore-cli` (a workspace build puts
    /// both in `target/<profile>/`), then on `PATH`; build it with
    /// `cargo build -p gscore-app` if it is missing.
    Gui {
        /// The Guitar Pro file to open
        file: Option<PathBuf>,
    },
    /// Call one method of a running app's automation channel (M26, development tool)
    ///
    /// The app must have been started with `--control`. By default the address and token
    /// are read from the app's connection file (next to its settings); `--addr` and
    /// `--token` override them. The result is printed as JSON. `gscore-cli control
    /// app.info` lists every method; docs/automation.md describes them.
    Control {
        /// The method to call, such as `app.state`, `song.open` or `play`
        method: String,
        /// The method's parameters, as one JSON object
        #[arg(long, value_name = "JSON", default_value = "{}")]
        params: String,
        /// The app's control address (default: from the connection file)
        #[arg(long, value_name = "ADDR")]
        addr: Option<String>,
        /// The app's control token (default: from the connection file)
        #[arg(long, value_name = "TOKEN")]
        token: Option<String>,
        /// The connection file to read (default: next to the app's settings)
        #[arg(long, value_name = "FILE")]
        connection: Option<PathBuf>,
    },
    /// Run an MCP server over stdio that drives the running app (M26, development tool)
    ///
    /// Speaks the Model Context Protocol on stdin and stdout, so an agent can open a song,
    /// move the cursor, play and stop, read the state and the meters, take a screenshot and
    /// render a bar range's audio. Each tool call is one request on the app's automation
    /// channel; the app must have been started with `--control`. Logs go to stderr, so
    /// stdout carries only the protocol.
    Mcp {
        /// The app's control address (default: from the connection file)
        #[arg(long, value_name = "ADDR")]
        addr: Option<String>,
        /// The app's control token (default: from the connection file)
        #[arg(long, value_name = "TOKEN")]
        token: Option<String>,
        /// The connection file to read (default: next to the app's settings)
        #[arg(long, value_name = "FILE")]
        connection: Option<PathBuf>,
    },
    /// Apply a staged GuitarScore update after the app exits (the updater's helper)
    ///
    /// The app downloads, verifies and stages an update beside the install, writes a
    /// journal, and (on Windows, where a running executable is locked) starts this command
    /// with a pipe on stdin. When the app exits the pipe closes, the staged files are
    /// moved into place, and the new version starts. `--rollback` restores the previous
    /// version instead. Not meant to be run by hand.
    Update {
        /// Put the staged update in place.
        #[arg(long, conflicts_with = "rollback")]
        apply: bool,
        /// Restore the previous version from the journal.
        #[arg(long)]
        rollback: bool,
        /// Wait until stdin closes: the app that started this helper has exited.
        #[arg(long)]
        wait_stdin: bool,
        /// The update journal written by the app.
        journal: PathBuf,
    },
    /// Save GP7 files again and list what the saved files leave out
    ///
    /// Each `.gp` file (folders are searched through) is read, written as GP7 again in
    /// memory, and the two files' Guitar Pro data are compared, element by element and
    /// property by property. What the saved file has fewer of is listed: new losses first,
    /// then known ones still to be fixed; what Guitar Pro rebuilds itself is only counted.
    /// Nothing is written to disk.
    Audit {
        /// Guitar Pro 7+ files, or folders holding them
        #[arg(required = true)]
        paths: Vec<PathBuf>,
        /// Fail (exit code 1) if there is a new loss or a file cannot be audited
        #[arg(long)]
        check: bool,
        /// List what Guitar Pro rebuilds too
        #[arg(long)]
        verbose: bool,
    },
    /// Write a file, read it back and report what changed (development tool)
    ///
    /// Writes the song in its own format (or `--to`), reads the result back and compares
    /// song information, tracks, tunings, time signatures, beats and notes. Exit code 0 if
    /// nothing changed, 1 with a list of differences otherwise. Hidden from `--help`: it
    /// checks GuitarScore itself and is not meant for normal use.
    #[command(hide = true)]
    RoundtripCheck {
        /// The Guitar Pro file to read
        file: PathBuf,
        /// Write in this format instead of the file's own
        #[arg(long, value_enum)]
        to: Option<format_arg::FormatArg>,
    },
}

/// Why the CLI did not succeed. Decides the exit code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CliError {
    /// The command line was wrong (unknown command, missing argument). Exit code 2.
    /// The message is complete, including usage, and printed as is.
    Usage(String),
    /// The command ran but failed (unreadable or invalid file). Exit code 1.
    Failed(String),
    /// `diff` failed (unreadable file, or a song that is damaged). Exit code 2, as GNU
    /// diff.
    Diff(String),
}

impl CliError {
    /// The process exit code for this error.
    pub fn exit_code(&self) -> u8 {
        match self {
            CliError::Usage(_) | CliError::Diff(_) => 2,
            CliError::Failed(_) => 1,
        }
    }
}

impl fmt::Display for CliError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CliError::Usage(msg) | CliError::Diff(msg) => f.write_str(msg),
            CliError::Failed(msg) => write!(f, "Error: {msg}"),
        }
    }
}

/// What a successful CLI run prints and the exit code it ends with. Most commands print
/// text and exit 0; `diff` exits 1 when the files differ (GNU diff's convention).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CliOutput {
    /// Text for stdout.
    pub text: String,
    /// Process exit code (0, 1 or 2).
    pub exit_code: u8,
}

/// Installs the panic hook that writes crash reports to the per-user crash directory.
/// Call once at the start of `main`.
pub fn install_crash_reporting() {
    if let Some(dir) = gscore_session::default_crash_dir() {
        gscore_session::install_panic_hook(dir);
    }
}

/// Runs the CLI with the arguments after the program name. Returns the text to print on
/// stdout on success (including `--help` and `--version` output); use
/// [`run_cli_status`] to also see `diff`'s non-zero "files differ" exit code.
pub fn run_cli<I, T>(args: I) -> Result<String, CliError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    run_cli_status(args).map(|output| output.text)
}

/// Runs the CLI with the arguments after the program name, returning stdout text and the
/// process exit code (0 normally, 1 for `diff` differences, 2 for usage or `diff` errors).
pub fn run_cli_status<I, T>(args: I) -> Result<CliOutput, CliError>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString> + Clone,
{
    let raw: Vec<OsString> = args.into_iter().map(Into::into).collect();
    // Subversion runs `diff-cmd` without a subcommand (`gscore-cli -u -L ... old new`).
    if diff::args::looks_like_gnu_diff(&raw) {
        return diff::run(&raw, true);
    }
    let argv = std::iter::once(OsString::from("gscore-cli")).chain(raw);
    let cli = match Cli::try_parse_from(argv) {
        Ok(cli) => cli,
        Err(err) => {
            let text = err.render().to_string();
            return match err.kind() {
                ErrorKind::DisplayHelp | ErrorKind::DisplayVersion => {
                    Ok(CliOutput { text, exit_code: 0 })
                }
                _ => Err(CliError::Usage(text)),
            };
        }
    };
    let output = match cli.command {
        Command::Diff { args } => return diff::run(&args, false),
        Command::Merge {
            base,
            mine,
            theirs,
            output,
            path,
            no_backup,
        } => {
            let backup = if no_backup {
                gscore_session::Backup::Never
            } else {
                gscore_session::Backup::FirstOverwrite
            };
            return merge::run(
                &base,
                &mine,
                &theirs,
                output.as_deref(),
                path.as_deref(),
                backup,
            );
        }
        Command::DiffText { file } => {
            let imported = input::read_song(&file)?;
            let song = gscore_sound_state::state::with_state_applied(imported.song);
            Ok(diff_text::render_song_text(&song))
        }
        Command::Info { file } => info::run(&file),
        Command::Dump { file, track, width } => dump::run(&file, track, width),
        Command::Render {
            file,
            output,
            page,
            dpi,
            transparent,
            tracks,
            all_tracks,
            hide_empty_staves,
            multi_bar_rests,
            music_font,
            note_spacing,
            theme,
        } => render::run(
            &file,
            render::Output {
                path: &output,
                page,
                dpi,
                transparent,
            },
            &tracks,
            all_tracks,
            render::Staves {
                hide_empty: hide_empty_staves,
                multi_bar_rests,
                note_spacing,
            },
            theme,
            music_font,
        ),
        Command::Convert {
            file,
            output,
            to,
            allow_losses,
            midi,
        } => convert::run(&file, &output, to, allow_losses, &midi),
        Command::ConvertAll {
            folder,
            output,
            to,
            recursive,
            allow_losses,
            midi,
        } => convert::run_all(&folder, &output, to, recursive, allow_losses, &midi),
        Command::MidiTracks { file, midi } => midi_import::list(&file, &midi),
        Command::Edit {
            file,
            output,
            commands,
            script,
            allow_losses,
        } => edit::run(&file, &output, &commands, script.as_deref(), allow_losses),
        Command::Commands => Ok(commands::run()),
        Command::Musicxml { file, output } => musicxml::export(&file, &output),
        Command::Midi {
            file,
            output,
            tracks,
        } => play::export(&file, &output, &tracks),
        Command::Wav {
            file,
            output,
            tracks,
            soundfont,
            modelled,
            stems,
            format,
        } => match (stems, output) {
            (Some(folder), _) => {
                play::export_stems(&file, &folder, &tracks, soundfont, modelled, &format)
            }
            (None, Some(output)) => play::export_wav(&file, &output, &tracks, soundfont, modelled),
            (None, None) => Err(CliError::Usage(
                "give --output <file.wav|.flac|.mp3|.ogg|.m4a> or --stems <DIR>\n".to_owned(),
            )),
        },
        Command::Sync {
            file,
            recording,
            pins,
            steady,
        } => sync::run(&file, &recording, &pins, steady),
        Command::Ports => play::ports(),
        Command::AudioInputs => play::audio_inputs(),
        Command::AudioLoop {
            output,
            input,
            send,
            back,
            starts,
            level,
        } => {
            let request =
                output
                    .zip(input)
                    .zip(send.zip(back))
                    .map(|((output, input), (send, back))| {
                        gscore_audio::loop_probe::ProbeRequest {
                            output,
                            input,
                            send,
                            back,
                            level_db: level,
                        }
                    });
            audio_loop::run(request.as_ref(), starts)
        }
        Command::Play {
            file,
            port,
            soundfont,
            from,
            tracks,
            speed,
            modelled,
        } => play::play(
            &file,
            &play::Options {
                port: port.as_deref(),
                soundfont,
                from,
                tracks: &tracks,
                speed,
                modelled,
            },
        ),
        Command::Bench { files, check } => bench::run(&files, check),
        Command::Legend => Ok(legend::run()),
        Command::Keymap => keymap::run(),
        Command::Plugins { paths, check } => plugins::run(&paths, check),
        Command::Gui { file } => gui::run(file.as_deref()),
        Command::Control {
            method,
            params,
            addr,
            token,
            connection,
        } => control::run(
            &method,
            &params,
            &control::Target {
                addr: addr.as_deref(),
                token: token.as_deref(),
                connection: connection.as_deref(),
            },
        ),
        Command::Mcp {
            addr,
            token,
            connection,
        } => control::mcp(&control::Target {
            addr: addr.as_deref(),
            token: token.as_deref(),
            connection: connection.as_deref(),
        }),
        Command::Update {
            apply,
            rollback,
            wait_stdin,
            journal,
        } => update::run(apply, rollback, wait_stdin, &journal),
        Command::Audit {
            paths,
            check,
            verbose,
        } => audit::run(&paths, check, verbose),
        Command::RoundtripCheck { file, to } => roundtrip::run(&file, to),
    }?;
    Ok(CliOutput {
        text: output,
        exit_code: 0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn command_definitions_are_consistent() {
        // Catches mistakes in the clap definitions (duplicate flags, bad defaults, ...).
        Cli::command().debug_assert();
    }

    #[test]
    fn help_lists_every_command() {
        for args in [&["--help"][..], &["-h"], &["help"]] {
            let out = run_cli(args).unwrap();
            assert!(out.contains("info"), "{args:?}: {out}");
            assert!(out.contains("Show format, title, tempo"), "{args:?}: {out}");
            assert!(
                out.contains("Start the desktop application"),
                "{args:?}: {out}"
            );
            assert!(out.contains("Supported formats"), "{args:?}: {out}");
        }
    }

    #[test]
    fn command_help_shows_usage_and_details() {
        for args in [&["help", "info"][..], &["info", "--help"]] {
            let out = run_cli(args).unwrap();
            assert!(out.contains("Usage: gscore-cli info <FILE>"), "{out}");
            assert!(out.contains("detected from the file's content"), "{out}");
        }
    }

    #[test]
    fn gui_help_names_the_application_and_the_optional_file() {
        let out = run_cli(["help", "gui"]).unwrap();
        assert!(out.contains("Usage: gscore-cli gui [FILE]"), "{out}");
        assert!(out.contains("guitarscore"), "{out}");
        assert!(out.contains("cargo build -p gscore-app"), "{out}");
    }

    #[test]
    fn roundtrip_check_is_hidden_but_works() {
        let help = run_cli(["--help"]).unwrap();
        assert!(!help.contains("roundtrip"), "{help}");
        let own_help = run_cli(["roundtrip-check", "--help"]).unwrap();
        assert!(
            own_help.contains("Usage: gscore-cli roundtrip-check"),
            "{own_help}"
        );
    }

    #[test]
    fn version_is_printed() {
        assert!(run_cli(["--version"]).unwrap().starts_with("gscore-cli "));
    }

    #[test]
    fn bad_arguments_are_usage_errors_with_exit_code_2() {
        for args in [
            &[][..],
            &["info"],
            &["info", "a", "b"],
            &["dump"],
            &["dump", "a", "--width", "wide"],
            &["bogus"],
            &["--bogus"],
        ] {
            let err = run_cli(args).unwrap_err();
            assert!(matches!(err, CliError::Usage(_)), "{args:?}: {err:?}");
            assert_eq!(err.exit_code(), 2);
        }
    }

    #[test]
    fn typos_get_a_suggestion() {
        let err = run_cli(["inof", "x.gp"]).unwrap_err().to_string();
        assert!(err.contains("info"), "{err}");
    }

    #[test]
    fn unreadable_file_is_a_failure_with_exit_code_1() {
        let err = run_cli(["info", "/nonexistent/file.gp"]).unwrap_err();
        assert!(matches!(err, CliError::Failed(_)), "{err:?}");
        assert_eq!(err.exit_code(), 1);
    }

    #[test]
    fn gui_refuses_a_missing_file_before_starting_anything() {
        // Only the failure path is tested: a successful call would open a window.
        let err = run_cli(["gui", "/nonexistent/file.gp"]).unwrap_err();
        assert!(
            matches!(err, CliError::Failed(ref m) if m.contains("does not exist")),
            "{err:?}"
        );
    }
}
