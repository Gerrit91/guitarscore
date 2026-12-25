//! Someone uses the app at random: keys, clicks on whatever is on the screen, drags in the
//! score, several songs, playback running. After every step the page shows the song and the
//! player plays it; at the end everything can be undone and redone, and a crash loses
//! nothing. A seed names a session; `SEEDS=50 STEPS=200` looks further, and a session that
//! fails is cut down to the steps that matter.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Once;
use std::time::Duration;

use egui::accesskit::Role;
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable, by};
use gscore_edit::ActionId;
use gscore_model::{Song, differences};

use super::{GuitarScoreApp, Keymap, Settings};
use crate::Instant;

const SIZE: egui::Vec2 = egui::vec2(1200.0, 800.0);

/// What is never clicked: it asks a sound device or the network, or leaves the app.
const LEFT_ALONE: &[&str] = &[
    "tuner",
    "monitor",
    "listen",
    "input",
    "update",
    "plugin",
    "button measure",
    "microphone",
];

#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// An action by its key.
    Press(ActionId),
    Key(Key, Modifiers),
    Text(String),
    /// The `n`-th widget with this role and name.
    Click(String, usize, PointerButton),
    Drag(Pos2, Pos2, Modifiers),
    Point(Pos2, PointerButton),
    /// Another song is opened.
    Open(usize),
    /// The player goes on by this many ticks.
    Play(u64),
    /// Time passes.
    Wait(usize),
}

/// The numbers of a session (Knuth's constants).
struct Rng(u64);

impl Rng {
    fn below(&mut self, end: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from((self.0 >> 33) % u64::try_from(end.max(1)).unwrap()).unwrap()
    }

    fn one<T: Clone>(&mut self, of: &[T]) -> Option<T> {
        of.get(self.below(of.len())).cloned()
    }

    fn point(&mut self) -> Pos2 {
        #[allow(clippy::cast_precision_loss)]
        let at = |cells: usize| cells as f32 * 4.0 + 2.0;
        pos2(at(self.below(300)), at(self.below(200)))
    }
}

thread_local! {
    /// The panics of this thread, contained ones too.
    static PANICS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

fn listen_for_panics() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let before = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let known = PANICS.try_with(|panics| panics.borrow_mut().push(info.to_string()));
            let named = std::thread::current().name() == Some("random use");
            if known.is_err() || !named {
                before(info);
            }
        }));
    });
}

fn testdata(name: &str) -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    root.join("../../testdata/basic").join(name)
}

const SONGS: [&str; 5] = [
    "multi_staff.gp",
    "advanced_ornaments.gp5",
    "staff.gp",
    "note_lengths.gp",
    "ornaments.gpx",
];

struct User {
    harness: Harness<'static, GuitarScoreApp>,
    dir: PathBuf,
    /// Each tab's song before its first edit.
    before: HashMap<super::tab::TabId, Song>,
}

impl User {
    fn new(name: &str, first: usize) -> User {
        let dir = std::env::temp_dir().join(format!("gscore-use-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for song in SONGS {
            std::fs::copy(testdata(song), dir.join(song)).unwrap();
        }
        let mut user = User::empty(&dir);
        user.open(first);
        user
    }

    /// The app with nothing open.
    fn empty(dir: &Path) -> User {
        let recovery = dir.join("recovery");
        let harness = Harness::builder()
            .with_size(SIZE)
            .with_max_steps(200)
            .build_eframe(move |cc| {
                let mut app = GuitarScoreApp::with_settings(
                    &cc.egui_ctx,
                    None,
                    Keymap::default(),
                    Some(recovery),
                    Settings::default(),
                    None,
                );
                app.playback.use_soundfont("test.sf2".into());
                app.playback.use_test_player();
                app.tasks.cancel_dialogs = true;
                app
            });
        let mut user = User {
            harness,
            dir: dir.to_path_buf(),
            before: HashMap::new(),
        };
        user.frames(2);
        user
    }

    fn open(&mut self, song: usize) {
        self.open_file(self.dir.join(SONGS[song % SONGS.len()]));
    }

    fn open_file(&mut self, path: PathBuf) {
        let ctx = self.harness.ctx.clone();
        self.harness.state_mut().open(path, &ctx);
        self.frames(2);
    }

    /// Some frames, and more until no job runs.
    fn frames(&mut self, count: usize) {
        for _ in 0..count {
            self.harness.step();
        }
        let started = Instant::now();
        while self.harness.state().is_busy() {
            assert!(started.elapsed() < Duration::from_secs(30), "a job hangs");
            std::thread::sleep(Duration::from_millis(1));
            self.harness.step();
        }
        for tab in &self.harness.state().tabs {
            let editor = tab.document.editor();
            if editor.undo_depth() == 0 && editor.redo_depth() == 0 {
                self.before.insert(tab.id, tab.document.song().clone());
            }
        }
    }

    /// The widgets on the screen: their names and places.
    fn widgets(&self) -> Vec<(String, Pos2)> {
        let clickable = by().predicate(|node| {
            matches!(
                node.role(),
                Role::Button
                    | Role::CheckBox
                    | Role::RadioButton
                    | Role::ComboBox
                    | Role::Slider
                    | Role::SpinButton
                    | Role::MenuItem
                    | Role::TextInput
            )
        });
        let nodes = self.harness.query_all(clickable);
        let named = nodes.filter_map(|node| {
            let inner = node.accesskit_node();
            // A widget just gone has no place any more.
            inner.raw_bounds()?;
            let name = inner.label().unwrap_or_default();
            let name = format!("{:?} {name}", inner.role());
            Some((name, node.rect().center()))
        });
        named
            .filter(|(name, at)| {
                let name = name.to_lowercase();
                egui::Rect::from_min_size(Pos2::ZERO, SIZE).contains(*at)
                    && !LEFT_ALONE.iter().any(|word| name.contains(word))
            })
            .collect()
    }

    fn pointer(&self, at: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) {
        self.harness.event(Event::PointerMoved(at));
        self.harness.event(Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers,
        });
    }

    fn key(&self, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            self.harness.event(Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers,
            });
        }
    }

    fn take(&mut self, step: &Step) {
        match step {
            // The system sends these three as events of their own.
            Step::Press(ActionId::Copy) => self.harness.event(Event::Copy),
            Step::Press(ActionId::Cut) => self.harness.event(Event::Cut),
            Step::Press(ActionId::Paste) => self.harness.event(Event::Paste("notes".to_owned())),
            Step::Press(action) => {
                let keymap = self.harness.state().keymap().clone();
                let Some(chord) = keymap.keys_for(*action).into_iter().next() else {
                    return;
                };
                let label = keymap.label(&chord);
                if let Some((key, modifiers)) = event_of(&label) {
                    self.key(key, modifiers);
                }
            }
            Step::Key(key, modifiers) => self.key(*key, *modifiers),
            Step::Text(text) => {
                for letter in text.chars() {
                    let letter = letter.to_string();
                    if let Some(key) = Key::from_name(&letter.to_uppercase()) {
                        self.key(key, Modifiers::NONE);
                    }
                    self.harness.event(Event::Text(letter));
                }
            }
            Step::Click(name, nth, button) => {
                let widgets = self.widgets();
                let mut alike = widgets.iter().filter(|(other, _)| other == name);
                let Some(&(_, at)) = alike.nth(*nth) else {
                    return;
                };
                self.pointer(at, *button, true, Modifiers::NONE);
                self.pointer(at, *button, false, Modifiers::NONE);
            }
            Step::Drag(from, to, modifiers) => {
                self.pointer(*from, PointerButton::Primary, true, *modifiers);
                self.harness.step();
                for part in [0.3, 0.7, 1.0] {
                    let at = from.lerp(*to, part);
                    self.harness.event(Event::PointerMoved(at));
                    self.harness.step();
                }
                self.pointer(*to, PointerButton::Primary, false, *modifiers);
            }
            Step::Point(at, button) => {
                self.pointer(*at, *button, true, Modifiers::NONE);
                self.pointer(*at, *button, false, Modifiers::NONE);
            }
            Step::Open(song) => self.open(*song),
            Step::Play(ticks) => self.harness.state_mut().playback.test_advance(*ticks),
            Step::Wait(frames) => self.frames(*frames),
        }
        self.frames(2);
    }

    /// The next step of a session.
    fn next(&self, rng: &mut Rng) -> Step {
        let modifiers = [
            Modifiers::NONE,
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers::ALT,
            Modifiers::COMMAND,
        ];
        match rng.below(100) {
            0..=5 => Step::Press(ActionId::PlayPause),
            6..=8 => Step::Press(
                rng.one(&[ActionId::Copy, ActionId::Cut, ActionId::Paste])
                    .unwrap(),
            ),
            9..=34 => {
                let bindings = self.harness.state().keymap().bindings();
                match rng.one(&bindings).unwrap() {
                    (_, ActionId::Quit) => Step::Wait(1),
                    (_, action) => Step::Press(action),
                }
            }
            35..=36 => Step::Press(ActionId::Save),
            37..=44 => Step::Text(rng.below(25).to_string()),
            45..=49 => Step::Key(
                rng.one(&[
                    Key::ArrowLeft,
                    Key::ArrowRight,
                    Key::ArrowUp,
                    Key::ArrowDown,
                    Key::Tab,
                    Key::Enter,
                    Key::Delete,
                ])
                .unwrap(),
                rng.one(&modifiers).unwrap(),
            ),
            50..=56 => Step::Key(Key::Escape, Modifiers::NONE),
            57..=79 => {
                let widgets = self.widgets();
                let Some(at) = (!widgets.is_empty()).then(|| rng.below(widgets.len())) else {
                    return Step::Wait(1);
                };
                let name = widgets[at].0.clone();
                let nth = widgets[..at].iter().filter(|(other, _)| *other == name);
                let button = match rng.below(8) {
                    0 => PointerButton::Secondary,
                    _ => PointerButton::Primary,
                };
                Step::Click(name.clone(), nth.count(), button)
            }
            80..=85 => Step::Point(
                rng.point(),
                rng.one(&[
                    PointerButton::Primary,
                    PointerButton::Primary,
                    PointerButton::Secondary,
                ])
                .unwrap(),
            ),
            86..=90 => Step::Drag(rng.point(), rng.point(), rng.one(&modifiers).unwrap()),
            91..=92 => Step::Open(rng.below(SONGS.len())),
            93..=97 => Step::Play(u64::try_from(rng.below(8_000)).unwrap()),
            _ => Step::Wait(rng.below(30)),
        }
    }

    /// What is wrong now.
    fn wrong(&mut self) -> Option<String> {
        let panics = PANICS.with(RefCell::take);
        if let Some(panic) = panics.first() {
            return Some(format!("panic: {panic}"));
        }
        let app = self.harness.state_mut();
        // A job's panic is contained on its own thread; only its message tells of it.
        let mut messages = app.inbox.messages().map(|message| &message.text);
        if let Some(failed) = messages.find(|text| text.contains("unexpected")) {
            return Some(format!("job: {failed}"));
        }
        if app.active > app.tabs.len() {
            return Some(format!("tabs: {} of {}", app.active, app.tabs.len()));
        }
        let tab = app.tabs.get(app.active)?;
        if tab.is_diff() || tab.is_merge() {
            return None;
        }
        if let Ok(fonts) = &app.fonts
            && tab.document.shows_song(fonts) == Some(false)
        {
            return Some("page: it is not the song".to_owned());
        }
        if let Some(Err(why)) = app.playback.plays_song(tab.document.song()) {
            return Some(format!(
                "player: it does not play the song after {:?}: {why}",
                tab.document.editor().last_command()
            ));
        }
        None
    }

    /// Undoes and redoes everything, and restores the songs after a crash.
    fn finish(mut self) -> Option<String> {
        let app = self.harness.state_mut();
        let mut unsaved: Vec<Song> = Vec::new();
        let mut saved: Vec<(PathBuf, Song)> = Vec::new();
        for tab in &mut app.tabs {
            if tab.is_diff() || tab.is_merge() {
                continue;
            }
            if let Some(error) = tab.document.record_changes() {
                return Some(format!("journal: {error}"));
            }
            let song = tab.document.song().clone();
            if tab.document.is_dirty() && tab.document.is_journaled() {
                unsaved.push(song.clone());
            }
            let edited = tab.document.editor().undo_depth() > 0;
            if !tab.document.is_dirty() && tab.document.saves_in_place() && edited {
                saved.push((tab.document.path().to_path_buf(), song.clone()));
            }
            // The journal does not hear of these.
            let editor = tab.document.editor_mut();
            let steps = editor.undo_depth();
            for _ in 0..steps {
                if let Err(error) = editor.undo() {
                    return Some(format!("undo: {error}"));
                }
            }
            let before = self.before.get(&tab.id);
            if let Some(first) = before.and_then(|song| first_difference(song, editor.song())) {
                return Some(format!("undo: {steps} steps back: {first}"));
            }
            for _ in 0..steps {
                if let Err(error) = editor.redo() {
                    return Some(format!("redo: {error}"));
                }
            }
            if let Some(first) = first_difference(&song, editor.song()) {
                return Some(format!("redo: {steps} steps: {first}"));
            }
        }
        // The app is gone without a word.
        drop(self.harness);
        let sessions = gscore_session::find_sessions(&self.dir.join("recovery"));
        let mut restored = Vec::new();
        for session in &sessions {
            match gscore_session::recover_with(session, crate::app::with_song_state) {
                Ok(found) if found.lost == 0 => restored.push(found.editor.song().clone()),
                Ok(found) => return Some(format!("crash: {} edits lost", found.lost)),
                Err(error) => return Some(format!("crash: {error}")),
            }
        }
        for song in &unsaved {
            let differs: Vec<_> = (restored.iter())
                .map(|found| first_difference(song, found))
                .collect();
            if !differs.iter().any(Option::is_none) {
                let nearest = differs.into_iter().flatten().next();
                return Some(format!("crash: a song is not restored: {nearest:?}"));
            }
        }
        for (path, song) in &saved {
            let mut again = User::empty(&self.dir);
            again.open_file(path.clone());
            let app = again.harness.state();
            let Some(opened) = app.document() else {
                return Some(format!("saved: it does not open: {:?}", app.notice));
            };
            if let Some(first) = first_difference(song, opened.song()) {
                return Some(format!("saved: {first}"));
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
        None
    }
}

fn first_difference(a: &Song, b: &Song) -> Option<String> {
    differences(a, b).first().map(|found| format!("{found:?}"))
}

/// The key press a label of the keymap names.
fn event_of(label: &str) -> Option<(Key, Modifiers)> {
    let mut modifiers = Modifiers::NONE;
    let mut rest = label;
    while let Some((name, after)) = rest.split_once('+').filter(|(_, after)| !after.is_empty()) {
        match name {
            "Ctrl" => modifiers |= Modifiers::COMMAND | Modifiers::CTRL,
            "Shift" => modifiers |= Modifiers::SHIFT,
            "Alt" => modifiers |= Modifiers::ALT,
            _ => return None,
        }
        rest = after;
    }
    let key = Key::ALL.iter().copied().find(|key| {
        key.name().eq_ignore_ascii_case(rest)
            || key.symbol_or_name() == rest
            || format!("{key:?}").eq_ignore_ascii_case(rest)
    })?;
    Some((key, modifiers))
}

/// Uses the app on the song `first` for the steps `next` gives; the steps taken and what
/// went wrong.
fn run(
    name: &str,
    first: usize,
    next: impl FnMut(&User) -> Option<Step>,
) -> (Vec<Step>, Option<String>) {
    let mut taken = Vec::new();
    let wrong = catch_unwind(AssertUnwindSafe(|| session(name, first, next, &mut taken)));
    let wrong = wrong.unwrap_or_else(|_| {
        let panics = PANICS.with(RefCell::take);
        Some(format!("panic: {}", panics.join("; ")))
    });
    (taken, wrong)
}

fn session(
    name: &str,
    first: usize,
    mut next: impl FnMut(&User) -> Option<Step>,
    taken: &mut Vec<Step>,
) -> Option<String> {
    PANICS.with(RefCell::take);
    let mut user = User::new(name, first);
    while let Some(step) = next(&user) {
        taken.push(step.clone());
        user.take(&step);
        if let Some(wrong) = user.wrong() {
            return Some(wrong);
        }
    }
    user.finish()
}

/// The kind of a problem: its first word, and a panic's place.
fn kind(problem: &str) -> String {
    let word = problem.split(':').next().unwrap_or_default();
    match problem.split_once("panicked at ") {
        Some((_, place)) => place.lines().next().unwrap_or_default().to_owned(),
        None => word.to_owned(),
    }
}

/// `steps` without those the problem does not need.
fn shortened(name: &str, first: usize, mut steps: Vec<Step>, problem: &str) -> (Vec<Step>, String) {
    let mut problem = problem.to_owned();
    let started = Instant::now();
    let mut size = steps.len().div_ceil(2);
    while size > 0 && started.elapsed() < Duration::from_secs(15) {
        let mut at = 0;
        while at < steps.len() {
            let mut fewer = steps.clone();
            fewer.drain(at..(at + size).min(steps.len()));
            let mut again = fewer.into_iter();
            match run(name, first, |_| again.next()) {
                (taken, Some(found)) if kind(&found) == kind(&problem) => {
                    steps = taken;
                    problem = found;
                }
                _ => at += size,
            }
        }
        size = if size == 1 { 0 } else { size.div_ceil(2) };
    }
    (steps, problem)
}

fn number(name: &str, usual: u64) -> u64 {
    std::env::var(name).map_or(usual, |value| value.parse().unwrap())
}

#[test]
fn whatever_the_user_does_the_page_and_the_player_follow_the_song() {
    listen_for_panics();
    let seeds = number("SEEDS", 6);
    let count = usize::try_from(number("STEPS", 60)).unwrap();
    let from = number("FROM", 0);
    let next = std::sync::atomic::AtomicU64::new(from);
    let worker = || {
        let mut found = Vec::new();
        loop {
            let seed = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            if seed >= from + seeds {
                return found;
            }
            let first = usize::try_from(seed).unwrap();
            let name = seed.to_string();
            let (mut rng, mut left) = (Rng(seed), count);
            let (steps, wrong) = run(&name, first, |user| {
                left = left.checked_sub(1)?;
                Some(user.next(&mut rng))
            });
            if let Some(problem) = wrong {
                let (steps, problem) = shortened(&name, first, steps, &problem);
                let song = SONGS[first % SONGS.len()];
                let steps: Vec<String> = steps.iter().map(|step| format!("  {step:?}")).collect();
                let text = format!("{song}, seed {seed}: {problem}\n{}", steps.join("\n"));
                found.push((kind(&problem), text));
            }
        }
    };
    let failures: Vec<(String, String)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..number("WORKERS", 4))
            .map(|_| {
                std::thread::Builder::new()
                    .name("random use".to_owned())
                    .spawn_scoped(scope, worker)
                    .unwrap()
            })
            .collect();
        let found = workers
            .into_iter()
            .flat_map(|worker| worker.join().unwrap());
        found.collect()
    });
    let mut kinds: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (kind, text) in failures {
        kinds.entry(kind).or_default().push(text);
    }
    let shown: Vec<String> = (kinds.iter())
        .map(|(kind, texts)| {
            let shortest = texts.iter().min_by_key(|text| text.len()).unwrap();
            format!("== {kind}: {}\n{shortest}", texts.len())
        })
        .collect();
    assert!(shown.is_empty(), "{}", shown.join("\n"));
}
