//! Guitar Pro song data: song.

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

use crate::model::*;

// Struct utility to read file: https://stackoverflow.com/questions/55555538/what-is-the-correct-way-to-read-a-binary-file-in-chunks-of-a-fixed-size-and-stor
/// A musical-position → audio-time anchor used to synchronize the score with an
/// embedded backing track (**GP8** feature). Derived from `<Automation
/// Type="SyncPoint">` in the GPIF; `frame_offset` is an absolute audio-frame
/// offset, so `frame_offset / sample_rate` yields a playback timestamp.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, Default, PartialEq)]
pub struct SyncPoint {
    /// The automation's own bar and position in it (the score's side of the anchor).
    pub bar: i32,
    pub position: f32,
    /// The audio side of the anchor, from the automation's `<Value>`.
    pub bar_index: i32,
    pub bar_occurrence: i32,
    pub modified_tempo: Option<f64>,
    pub original_tempo: Option<f64>,
    pub frame_offset: Option<i64>,
}

#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct Song {
    pub version: Version,
    pub clipboard: Option<Clipboard>,

    pub name: String,
    pub subtitle: String, //Guitar Pro
    pub artist: String,
    pub album: String,
    pub words: String,  //GP
    pub author: String, //music by
    pub date: String,
    pub copyright: String,
    /// Tab writer
    pub writer: String,
    pub transcriber: String,
    pub instructions: String,
    pub comments: String,
    pub notice: Vec<String>,
    /// GuitarScore addition: Guitar Pro's `<WordsAndMusic>` credit line, kept as written
    /// (the reader also uses it for an empty words or music field).
    pub words_and_music: String,
    /// GuitarScore addition: Guitar Pro's page header and footer templates (HTML in CDATA,
    /// with `%TITLE%`-style placeholders), kept verbatim so a save does not lose them.
    pub page_header: String,
    pub page_footer: String,
    pub first_page_header: String,
    pub first_page_footer: String,

    pub tracks: Vec<Track>,
    pub measure_headers: Vec<MeasureHeader>,
    pub channels: Vec<MidiChannel>,
    pub lyrics: Lyrics,
    pub tempo: i16,
    pub hide_tempo: bool,
    pub tempo_name: String,
    pub key: KeySignature,

    /// SyncPoint anchors (GP8), in file order.
    pub sync_points: Vec<SyncPoint>,
    /// GuitarScore addition: the score starts with a pickup bar (GPIF `<Anacrusis />`),
    /// kept so a save does not lose it.
    pub anacrusis: bool,
    /// GuitarScore addition: tempo automations pointing past the last bar (a damaged file
    /// can have them), kept as `(bar, position, tempo)` so a save writes them back.
    pub orphan_tempos: Vec<(i32, f32, i16)>,
    /// Embedded backing-track audio (e.g. `Content/Assets/*.mp3`), raw bytes
    /// (GP8 feature).
    /// Not in a share link: a link never carries audio.
    #[serde(skip)]
    pub backing_track_audio: Option<Vec<u8>>,
    /// GuitarScore addition: the zip entry the backing-track audio came from
    /// (`Content/Assets/<id>.ogg`), so a save writes it back to the same place.
    pub backing_track_audio_path: Option<String>,

    pub triplet_feel: TripletFeel,
    pub master_effect: RseMasterEffect,
    /// GuitarScore addition: GP7's master volume and pan (the `I01_VolumeAndPan` master
    /// effect), each 0.0 to 1.0 (pan 0.5 is the middle); `None` if the file had none.
    pub master_volume_pan: Option<(f32, f32)>,
    /// GuitarScore addition: Guitar Pro's master effect chain (every `<Effect>` of the
    /// master `<RSE>`), kept so a save writes its effects back; only the volume and pan one
    /// is used (see [`Song::master_volume_pan`]) and is written from the model.
    pub gpif_master_effects: Vec<MasterEffectInfo>,
    /// GuitarScore addition: Guitar Pro 8's `<AudioTracks>` element exactly as written
    /// (mostly empty), kept so a save does not lose it.
    pub gpif_audio_tracks: Option<String>,
    /// GuitarScore addition: Guitar Pro's `<ScoreViews>` element exactly as written (a list
    /// of view ids), kept verbatim. It may list ids that no longer match the tracks after
    /// heavy editing; mapping it to GuitarScore's own views is still open.
    pub gpif_score_views: Option<String>,
    /// GuitarScore addition: Guitar Pro 8's `<Assets>` element exactly as written (the
    /// backing track's original and embedded file paths), kept so a save keeps its audio.
    pub gpif_assets: Option<String>,
    /// GuitarScore addition: Guitar Pro 8's `<BackingTrack>` element exactly as written.
    pub gpif_backing_track: Option<String>,
    /// Whether the GP8 backing track is enabled (`None` when the file does not say).
    pub backing_track_enabled: Option<bool>,
    /// GP8's signed padding in 44,100 Hz frames, subtracted from every sync frame offset.
    pub backing_track_frame_padding: i64,
    /// GuitarScore addition: the bar-0 tempo automation's `<Text>` ("Moderate", "Allegro"),
    /// if the file names its tempo there; kept so a save does not lose it.
    pub gpif_tempo_text: Option<String>,

    pub page_setup: PageSetup,
    /// GuitarScore addition: Guitar Pro's systems layout for all tracks shown together
    /// (`ScoreSystemsLayout`, bars per line, `"4 4 2"`), and its default bars per line;
    /// GP7 only, kept as written.
    pub score_systems_layout: Option<String>,
    pub score_systems_default: Option<String>,
    /// GuitarScore addition: Guitar Pro's multivoice mode (`<MultiVoice>`): every voice is
    /// shown black and can be edited; off, the others are gray and locked. A way to look at
    /// the song, so not in a share link.
    #[serde(skip)]
    pub multi_voice: bool,
    /// GuitarScore addition: the rules the song's lines follow, or `None` while nobody
    /// has set any: all is automatic then (the app keeps them in the song's notes, a share link too).
    #[serde(skip)]
    pub line_rules: Option<LineRules>,
    /// GuitarScore addition: what single views have instead.
    #[serde(skip)]
    pub view_line_rules: Vec<(LineView, LineRules)>,
    /// GuitarScore addition: where single views take the rest from, if not from the usual.
    #[serde(skip)]
    pub view_line_sources: Vec<(LineView, LineSource)>,
    /// GuitarScore addition: the lines before the first section with a number of bars of their
    /// own.
    #[serde(skip)]
    pub hand_lines: Vec<HandLine>,
    /// GuitarScore addition: GP7's style sheet, kept so saving writes back what is not
    /// edited (the page setup is read from it and written into it).
    /// Not in a share link (its own entry of the `.gp` file, not the GPIF).
    #[serde(skip)]
    pub stylesheet: Option<Stylesheet>,
    /// GuitarScore addition: GP7's `LayoutConfiguration` beside the per-track visibility
    /// (which is [`Track::visible`]), kept as read; `None` for a song that had none.
    /// Not in a share link (its own entry of the `.gp` file, not the GPIF).
    #[serde(skip)]
    pub layout_configuration: Option<LayoutConfiguration>,

    /// GuitarScore addition: the page's lines that are not as Guitar Pro has them. Only in a
    /// share link; everywhere else they are in the style sheet.
    pub page_lines: Vec<SharedPageLine>,

    //Used to read the file
    #[serde(skip)]
    pub current_measure_number: Option<usize>,
    #[serde(skip)]
    pub current_track: Option<usize>,
    #[serde(skip)]
    pub current_voice_number: Option<usize>,
    #[serde(skip)]
    pub current_beat_number: Option<usize>,
}

impl Default for Song {
    fn default() -> Self {
        Song {
            version: Version {
                data: String::with_capacity(30),
                clipboard: false,
                number: (5, 1, 0),
            },
            clipboard: None,
            name: String::new(),
            subtitle: String::new(),
            artist: String::new(),
            album: String::new(),
            words: String::new(),
            author: String::new(),
            date: String::new(),
            copyright: String::new(),
            writer: String::new(),
            transcriber: String::new(),
            comments: String::new(),
            notice: Vec::new(),
            instructions: String::new(),
            words_and_music: String::new(),
            page_header: String::new(),
            page_footer: String::new(),
            first_page_header: String::new(),
            first_page_footer: String::new(),
            tracks: Vec::new(),
            measure_headers: Vec::new(),
            channels: Vec::with_capacity(64),
            lyrics: Lyrics::default(),
            tempo: 120,
            hide_tempo: false,
            tempo_name: String::from("Moderate"),
            key: KeySignature::default(),
            sync_points: Vec::new(),
            anacrusis: false,
            orphan_tempos: Vec::new(),
            backing_track_audio: None,
            backing_track_audio_path: None,
            score_systems_layout: None,
            score_systems_default: None,
            multi_voice: false,
            line_rules: None,
            view_line_rules: Vec::new(),
            view_line_sources: Vec::new(),
            hand_lines: Vec::new(),

            triplet_feel: TripletFeel::None,
            current_measure_number: None,
            current_track: None,
            current_voice_number: None,
            page_lines: Vec::new(),
            current_beat_number: None,

            page_setup: PageSetup::default(),
            stylesheet: None,
            layout_configuration: None,

            master_effect: RseMasterEffect::default(),
            master_volume_pan: None,
            gpif_master_effects: Vec::new(),
            gpif_audio_tracks: None,
            gpif_score_views: None,
            gpif_assets: None,
            gpif_backing_track: None,
            backing_track_enabled: None,
            backing_track_frame_padding: 0,
            gpif_tempo_text: None,
        }
    }
}

/// GuitarScore addition: one master effect of Guitar Pro's chain (its `<Effect>` element:
/// the id names the effect, `<ByPass/>` switches it off, `<Parameters>` holds its values,
/// and it may carry bypassed automations and automation points). Kept so a save writes back
/// what GuitarScore does not edit.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct MasterEffectInfo {
    pub id: String,
    pub by_pass: bool,
    /// The effect's parameter list exactly as written, if it has one.
    pub parameters: Option<String>,
    /// The automation types Guitar Pro has switched off (`<ByPassedAutomations>`).
    pub bypassed_automations: Option<String>,
    /// The effect's automation points (the master volume's mid-song changes among them).
    pub automations: Vec<MasterAutomation>,
}

impl Song {
    /// GuitarScore addition: Guitar Pro's master effect for the volume and pan.
    fn master_effect(&self) -> Option<&MasterEffectInfo> {
        let mut effects = self.gpif_master_effects.iter();
        effects.find(|effect| effect.id == crate::io::gpif_import::MASTER_VOLUME_PAN)
    }

    /// The same to be changed, added when the song has none.
    fn master_effect_mut(&mut self) -> Option<&mut MasterEffectInfo> {
        const ID: &str = crate::io::gpif_import::MASTER_VOLUME_PAN;
        if self.master_effect().is_none() {
            self.gpif_master_effects.push(MasterEffectInfo {
                id: ID.to_owned(),
                by_pass: false,
                parameters: None,
                bypassed_automations: None,
                automations: Vec::new(),
            });
        }
        let mut effects = self.gpif_master_effects.iter_mut();
        effects.find(|effect| effect.id == ID)
    }

    /// GuitarScore addition: where the master volume or pan changes within the song, with
    /// the bars: the points that are heard, none when they are switched off.
    pub fn master_points(&self, target: MixTarget) -> Vec<(usize, MixPoint)> {
        if self.plays_master_points(target) {
            self.written_master_points(target)
        } else {
            Vec::new()
        }
    }

    /// GuitarScore addition: [`Self::master_points`], also those switched off.
    pub fn written_master_points(&self, target: MixTarget) -> Vec<(usize, MixPoint)> {
        self.master_effect()
            .map(|effect| crate::io::strip_points::master_points(effect, target))
            .unwrap_or_default()
    }

    /// GuitarScore addition: whether the master's points of `target` are heard.
    pub fn plays_master_points(&self, target: MixTarget) -> bool {
        self.master_effect()
            .is_none_or(|effect| effect.plays(target))
    }

    /// GuitarScore addition: switches the master's points of `target` on or off.
    pub fn switch_master_points(&mut self, target: MixTarget, on: bool) {
        if let Some(effect) = self.master_effect_mut() {
            effect.switch(target, on);
        }
    }

    /// GuitarScore addition: sets a point of the master's volume or pan in `bar`.
    pub fn set_master_point(&mut self, bar: usize, point: &MixPoint) {
        let (volume, pan) = self.master_volume_pan.unwrap_or((point.value, point.value));
        let start = match point.target {
            MixTarget::Volume => volume,
            MixTarget::Pan => pan,
        };
        let bar = i32::try_from(bar).unwrap_or(i32::MAX);
        if let Some(effect) = self.master_effect_mut() {
            effect.set(bar, point, start);
        }
    }

    /// GuitarScore addition: Guitar Pro's master effects without the points of the volume and
    /// pan and their switches; what is left of theirs goes when it says nothing.
    pub fn master_effects_without_points(&self) -> Vec<MasterEffectInfo> {
        let mut song = self.clone_master_effects();
        if song.master_effect().is_none() {
            return song.gpif_master_effects;
        }
        for target in [MixTarget::Volume, MixTarget::Pan] {
            song.switch_master_points(target, true);
            if let Some(effect) = song.master_effect_mut() {
                effect.clear(target);
            }
        }
        song.gpif_master_effects.retain(|effect| {
            effect.id != crate::io::gpif_import::MASTER_VOLUME_PAN
                || effect.parameters.is_some()
                || effect.bypassed_automations.is_some()
                || !effect.automations.is_empty()
        });
        song.gpif_master_effects
    }

    /// An empty song with this one's master effects.
    fn clone_master_effects(&self) -> Song {
        Song {
            gpif_master_effects: self.gpif_master_effects.clone(),
            ..Song::default()
        }
    }

    /// GuitarScore addition: removes the master's point of `target` at `position` of `bar`.
    pub fn remove_master_point(&mut self, bar: usize, target: MixTarget, position: f32) {
        let bar = i32::try_from(bar).unwrap_or(i32::MAX);
        if let Some(effect) = self.master_effect_mut() {
            effect.remove(bar, target, position);
        }
    }
}

/// GuitarScore addition: one automation point of a master effect (Guitar Pro's
/// `<Automation>`), kept so a mid-song master volume change is not lost.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq)]
pub struct MasterAutomation {
    pub automation_type: String,
    pub linear: bool,
    /// The 0-based bar it sits in.
    pub bar: i32,
    /// The fraction of the bar where it happens.
    pub position: f32,
    pub visible: bool,
    /// Its own text label (`<Text>`, e.g. a tempo's name), if it has one.
    pub text: Option<String>,
    /// Its value exactly as written (`0.66`, `125 2`, ...).
    pub value: String,
}

/// GuitarScore addition: the parts of GP7's `Content/LayoutConfiguration` beside each
/// track's visibility, whose meaning is not known; kept so saving writes them back.
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct LayoutConfiguration {
    /// The leading big-endian number (4 to 7 in the files seen).
    pub kind: u32,
    /// The two bytes after it (`01 00` or `03 00`).
    pub flags: [u8; 2],
    /// The trailing number, which looks like the selected track.
    pub selected: u32,
}

impl Default for LayoutConfiguration {
    /// What Guitar Pro 7 writes for a song nobody changed the view of.
    fn default() -> Self {
        LayoutConfiguration {
            kind: 4,
            flags: [1, 0],
            selected: 0,
        }
    }
}
