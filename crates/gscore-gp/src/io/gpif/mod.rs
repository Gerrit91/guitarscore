//! The GPIF XML of GP6 and GP7+ files, as `serde` structures: score metadata, master
//! track and tracks here, measures down to notes in [`bars`].

// Derived from the `guitarpro` crate by slundi (https://github.com/slundi/guitarpro,
// MIT, see crates/gscore-gp/LICENSE-guitarpro). Changes: docs/guitarpro.md.

mod bars;
pub(crate) mod fingerprint;

use serde::{Deserialize, Deserializer};

pub(crate) use bars::*;

/// Deserializes an optional integer that GP8 may write as an empty element
/// (`<PrimaryChannel />`, meaning "no channel"). quick-xml otherwise hands the empty text
/// to the integer parser, which fails with `invalid type: string "", expected i32` and
/// makes the whole file unreadable.
pub(crate) fn optional_integer<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<String>::deserialize(deserializer)?
        .as_deref()
        .map(str::trim)
    {
        None | Some("") => Ok(None),
        Some(text) => text
            .parse::<i32>()
            .map(Some)
            .map_err(serde::de::Error::custom),
    }
}

/// Like [`optional_integer`], but also accepts a fractional value by truncating it.
/// Guitar Pro writes a note's `<String>` and `<Fret>` as integers, but a file can hold
/// `-2.5` (alphaTab's damaged test files do). Losing the fraction is better than refusing
/// to open the whole song.
pub(crate) fn lenient_integer<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: Deserializer<'de>,
{
    match Option::<String>::deserialize(deserializer)?
        .as_deref()
        .map(str::trim)
    {
        None | Some("") => Ok(None),
        Some(text) => lenient_integer_value(text)
            .map(Some)
            .ok_or_else(|| serde::de::Error::custom(format!("{text:?} is not a whole number"))),
    }
}

/// An optional whole number that is simply absent when it is not one or does not fit an
/// `i32`: Guitar Pro 7.6 writes 2147483648 (2^31) as a note's `Midi` number when it has
/// none, and one such value must not stop the file from opening.
pub(crate) fn optional_i32<'de, D>(deserializer: D) -> Result<Option<i32>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?
        .as_deref()
        .map(str::trim)
        .and_then(|text| text.parse::<i32>().ok()))
}

fn lenient_integer_value(text: &str) -> Option<i32> {
    if let Ok(value) = text.parse::<i32>() {
        return Some(value);
    }
    let value = text.parse::<f64>().ok()?;
    if !value.is_finite() {
        return None;
    }
    // Clamped well inside `i32` before the cast, so it cannot saturate at a surprising
    // value (the string and fret are clamped again by the model).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "clamped to +/- one million, far inside i32"
    )]
    Some(value.clamp(-1_000_000.0, 1_000_000.0) as i32)
}

#[derive(Debug, Deserialize)]
pub(crate) struct Gpif {
    /// GP7 uses "GPVersion", GP6 uses "GPRevision"
    #[serde(rename = "GPVersion", default)]
    pub version: Option<String>,
    #[expect(dead_code, reason = "part of the GPIF format; parsed, not used yet")]
    #[serde(rename = "GPRevision", default)]
    pub revision: Option<String>,
    #[serde(rename = "Score")]
    pub score: Score,
    #[serde(rename = "MasterTrack")]
    pub master_track: MasterTrack,
    /// GP8's backing-track settings (the whole element is also kept verbatim below).
    #[serde(rename = "BackingTrack", default)]
    pub backing_track: Option<BackingTrack>,
    #[serde(rename = "Tracks")]
    pub tracks: TracksWrapper,
    #[serde(rename = "MasterBars")]
    pub master_bars: MasterBarsWrapper,
    #[serde(rename = "Bars")]
    pub bars: BarsWrapper,
    #[serde(rename = "Voices")]
    pub voices: VoicesWrapper,
    #[serde(rename = "Beats")]
    pub beats: BeatsWrapper,
    #[serde(rename = "Notes")]
    pub notes: NotesWrapper,
    #[serde(rename = "Rhythms")]
    pub rhythms: RhythmsWrapper,
    /// GuitarScore addition: the parts of each track that are kept verbatim, by track
    /// index. They are not part of the serde model because they must survive unchanged
    /// (Guitar Pro's `<Sounds>` and `<AudioEngineState>`); see [`capture_track_raw`].
    #[serde(skip)]
    pub track_raw: Vec<TrackRaw>,
    /// GuitarScore addition: GP8's `<AudioTracks>` element kept verbatim, if the file has
    /// one.
    #[serde(skip)]
    pub audio_tracks_raw: Option<String>,
    /// GuitarScore addition: Guitar Pro's `<ScoreViews>` element kept verbatim, if the file
    /// has one.
    #[serde(skip)]
    pub score_views_raw: Option<String>,
    /// GuitarScore addition: GP8's `<Assets>` element kept verbatim.
    #[serde(skip)]
    pub assets_raw: Option<String>,
    /// GuitarScore addition: GP8's `<BackingTrack>` element kept verbatim.
    #[serde(skip)]
    pub backing_track_raw: Option<String>,
    /// GuitarScore addition: each staff's chord and diagram library elements (whole
    /// `<Property>` elements) exactly as written, by track and then by staff. Kept apart
    /// from the serde model, which understands only the diagrams themselves.
    #[serde(skip)]
    pub staff_libraries: Vec<Vec<Vec<String>>>,
}

impl Gpif {
    /// Reads a `score.gpif` text, with the parts the serde model does not hold kept
    /// verbatim. Every reader (`.gp`, `.gpx`, share links) goes through here, so none
    /// opens a song with less than another.
    pub(crate) fn parse(xml: &str) -> crate::io::error::GpResult<Self> {
        let mut gpif: Self = quick_xml::de::from_str(xml)
            .map_err(|error| format!("XML parse error in score.gpif: {error}"))?;
        gpif.track_raw = capture_track_raw(xml);
        let sections = capture_gpif_sections(xml);
        gpif.audio_tracks_raw = sections.audio_tracks;
        gpif.score_views_raw = sections.score_views;
        gpif.assets_raw = sections.assets;
        gpif.backing_track_raw = sections.backing_track;
        gpif.staff_libraries = capture_staff_libraries(xml);
        Ok(gpif)
    }
}

/// GP8's `<BackingTrack>` settings that affect media synchronization. Unknown children stay
/// in `backing_track_raw`; this typed view is only for reading the values we use.
#[derive(Debug, Deserialize, Default, Clone)]
pub(crate) struct BackingTrack {
    /// Whether the backing track is enabled.
    #[serde(rename = "Enabled", default)]
    pub enabled: Option<String>,
    /// Signed padding in 44,100 Hz frames, subtracted from sync-point frame offsets.
    #[serde(rename = "FramePadding", default)]
    pub frame_padding: Option<i64>,
}

/// The parts of one GPIF track that are kept exactly as the file has them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TrackRaw {
    /// The whole `<Sounds>` element: the RSE sound chosen for the track (its path,
    /// bank patch, pickups and effect chain), which GuitarScore does not edit yet.
    pub sounds: Option<String>,
    /// GuitarScore addition: the whole `<ChannelStrip>` element (the 16 RSE mixer
    /// parameters and their automations), so a save keeps all but the volume and pan.
    pub channel_strip: Option<String>,
    /// The whole `<AudioEngineState>` element (`RSE` or `MIDI`).
    pub audio_engine: Option<String>,
    /// GuitarScore addition: Guitar Pro's per-track playback settings, each element
    /// exactly as written (`<PalmMute>`, `<AutoAccentuation>`, `<AutoBrush>`,
    /// `<PlayingStyle>`, `<UseOneChannelPerString>`, `<IconId>`, `<ForcedSound>`). They
    /// are not modelled because GuitarScore does not use them; kept so a save does not
    /// lose them.
    pub playback: Vec<String>,
    /// GuitarScore addition: the whole `<InstrumentSet>` element (the instrument and its
    /// articulation table), which Guitar Pro 7 needs to show the track's notes.
    pub instrument_set: Option<String>,
}

/// One element captured verbatim from a track.
#[derive(Debug, Clone, Copy)]
enum RawElement {
    Sounds,
    AudioEngine,
    /// One of the track's playback settings (see [`TrackRaw::playback`]).
    Playback,
    InstrumentSet,
    ChannelStrip,
}

/// GuitarScore addition: whether `name` is one of the per-track playback settings kept
/// verbatim.
fn is_playback_element(name: &str) -> bool {
    matches!(
        name,
        "PalmMute"
            | "AutoAccentuation"
            | "AutoBrush"
            | "PlayingStyle"
            | "UseOneChannelPerString"
            | "IconId"
            | "ForcedSound"
            | "MIDISettings"
    )
}

/// Captures the raw XML of the elements of each `score.gpif` track that are kept
/// verbatim: its `<Sounds>` and `<AudioEngineState>`. The result has one entry per
/// `<Track>` element, in file order, so it lines up with the track index.
///
/// This walks the XML a second time instead of extending the serde model: `<Sounds>`
/// holds CDATA (`<Name>`, `<Label>`), an open-ended effect chain and fields of newer
/// Guitar Pro versions, all of which must survive a load-save cycle unchanged. A file
/// whose XML the reader cannot walk simply keeps nothing extra (deserialization has
/// already reported a real parse error before this runs).
pub(crate) fn capture_track_raw(xml: &str) -> Vec<TrackRaw> {
    use quick_xml::events::Event;

    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut tracks: Vec<TrackRaw> = Vec::new();
    let mut depth: usize = 0;
    // The element being captured: what it is, where its first byte is, and its depth.
    let mut capturing: Option<(RawElement, usize, usize)> = None;
    let position = |reader: &quick_xml::Reader<&[u8]>| {
        usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
    };

    loop {
        let start = position(&reader);
        let event = match reader.read_event() {
            Ok(event) => event,
            // The song itself was parsed before; keep the elements captured so far.
            Err(_) => break,
        };
        match &event {
            Event::Start(element) => {
                depth = depth.saturating_add(1);
                let name = element.name();
                let name = name.as_ref();
                if name == "Track" && depth == 3 {
                    // `<GPIF><Tracks><Track>`: one entry per track, in order.
                    tracks.push(TrackRaw::default());
                } else if capturing.is_none() && !tracks.is_empty() {
                    let captured = match name {
                        "Sounds" => Some(RawElement::Sounds),
                        "AudioEngineState" => Some(RawElement::AudioEngine),
                        "ChannelStrip" => Some(RawElement::ChannelStrip),
                        "InstrumentSet" if depth == 4 => Some(RawElement::InstrumentSet),
                        _ if depth == 4 && is_playback_element(name) => Some(RawElement::Playback),
                        _ => None,
                    };
                    if let Some(captured) = captured {
                        capturing = Some((captured, start, depth));
                    }
                }
            }
            Event::Empty(element) => {
                // A self-closing element is complete at once.
                if capturing.is_none() && !tracks.is_empty() {
                    let name = element.name();
                    let raw = xml.get(start..position(&reader));
                    match (name.as_ref(), raw) {
                        ("Sounds", Some(raw)) => {
                            if let Some(track) = tracks.last_mut() {
                                track.sounds = Some(raw.to_owned());
                            }
                        }
                        ("AudioEngineState", Some(raw)) => {
                            if let Some(track) = tracks.last_mut() {
                                track.audio_engine = Some(raw.to_owned());
                            }
                        }
                        (name, Some(raw)) if depth == 3 && is_playback_element(name) => {
                            if let Some(track) = tracks.last_mut() {
                                track.playback.push(raw.to_owned());
                            }
                        }
                        _ => {}
                    }
                }
            }
            Event::End(_) => {
                if let Some((captured, begin, element_depth)) = capturing
                    && element_depth == depth
                {
                    let raw = xml.get(begin..position(&reader));
                    if let (Some(raw), Some(track)) = (raw, tracks.last_mut()) {
                        match captured {
                            RawElement::Sounds => track.sounds = Some(raw.to_owned()),
                            RawElement::AudioEngine => track.audio_engine = Some(raw.to_owned()),
                            RawElement::Playback => track.playback.push(raw.to_owned()),
                            RawElement::InstrumentSet => {
                                track.instrument_set = Some(raw.to_owned());
                            }
                            RawElement::ChannelStrip => {
                                track.channel_strip = Some(raw.to_owned());
                            }
                        }
                    }
                    capturing = None;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    tracks
}

/// GuitarScore addition: captures the `<AudioTracks>` and `<ScoreViews>` elements of a
/// GPIF score exactly as written (both direct children of `<GPIF>`): Guitar Pro 8's audio
/// track list, Guitar Pro's score views, and GP8's backing-track `<Assets>` and
/// `<BackingTrack>`, which the serde model does not hold.
#[derive(Debug, Default)]
pub(crate) struct GpifSections {
    pub audio_tracks: Option<String>,
    pub score_views: Option<String>,
    pub assets: Option<String>,
    pub backing_track: Option<String>,
}

pub(crate) fn capture_gpif_sections(xml: &str) -> GpifSections {
    use quick_xml::events::Event;

    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut depth: usize = 0;
    // The element being captured: its name, where it starts, and its depth.
    let mut capturing: Option<(&'static str, usize, usize)> = None;
    let mut sections = GpifSections::default();
    let position = |reader: &quick_xml::Reader<&[u8]>| {
        usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
    };
    let store = |which: &str, raw: Option<String>, sections: &mut GpifSections| match which {
        "AudioTracks" => sections.audio_tracks = raw,
        "ScoreViews" => sections.score_views = raw,
        "Assets" => sections.assets = raw,
        "BackingTrack" => sections.backing_track = raw,
        _ => {}
    };

    loop {
        let start = position(&reader);
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => break,
        };
        match &event {
            Event::Start(element) => {
                depth = depth.saturating_add(1);
                if capturing.is_none() && depth == 2 {
                    let name = element.name();
                    let captured = match name.as_ref() {
                        "AudioTracks" => Some("AudioTracks"),
                        "ScoreViews" => Some("ScoreViews"),
                        "Assets" => Some("Assets"),
                        "BackingTrack" => Some("BackingTrack"),
                        _ => None,
                    };
                    if let Some(captured) = captured {
                        capturing = Some((captured, start, depth));
                    }
                }
            }
            Event::Empty(element) => {
                // A self-closing element is complete at once; its parent is at `depth`.
                if capturing.is_none() && depth == 1 {
                    let name = element.name();
                    let raw = xml.get(start..position(&reader)).map(str::to_owned);
                    store(name.as_ref(), raw, &mut sections);
                }
            }
            Event::End(_) => {
                if let Some((which, begin, element_depth)) = capturing
                    && element_depth == depth
                {
                    let raw = xml.get(begin..position(&reader)).map(str::to_owned);
                    store(which, raw, &mut sections);
                    capturing = None;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    sections
}

/// GuitarScore addition: the chord and diagram library properties of every staff, exactly
/// as written, by track and then by staff (`<GPIF><Tracks><Track><Staves><Staff>
/// <Properties><Property name="DiagramCollection">`). The serde model understands only the
/// diagrams, so the whole elements are captured to keep what it does not (a chord's
/// degrees, a fingering, display flags).
pub(crate) fn capture_staff_libraries(xml: &str) -> Vec<Vec<Vec<String>>> {
    use quick_xml::events::Event;

    const LIBRARIES: [&str; 4] = [
        "ChordCollection",
        "ChordWorkingSet",
        "DiagramCollection",
        "DiagramWorkingSet",
    ];
    let mut reader = quick_xml::Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut depth: usize = 0;
    let mut tracks: Vec<Vec<Vec<String>>> = Vec::new();
    // Where the captured element started, and its depth.
    let mut capturing: Option<(usize, usize)> = None;
    let position = |reader: &quick_xml::Reader<&[u8]>| {
        usize::try_from(reader.buffer_position()).unwrap_or(usize::MAX)
    };

    loop {
        let start = position(&reader);
        let event = match reader.read_event() {
            Ok(event) => event,
            Err(_) => break,
        };
        match &event {
            Event::Start(element) => {
                depth = depth.saturating_add(1);
                let name = element.name();
                if name.as_ref() == "Track" && depth == 3 {
                    tracks.push(Vec::new());
                } else if name.as_ref() == "Staff" && depth == 5 {
                    if let Some(staves) = tracks.last_mut() {
                        staves.push(Vec::new());
                    }
                } else if capturing.is_none() && depth == 7 && name.as_ref() == "Property" {
                    let library = element
                        .attributes()
                        .flatten()
                        .find(|attribute| attribute.key.as_ref() == "name")
                        .map(|attribute| attribute.value.to_string());
                    if library
                        .as_deref()
                        .is_some_and(|library| LIBRARIES.contains(&library))
                    {
                        capturing = Some((start, depth));
                    }
                }
            }
            Event::Empty(element) => {
                // A self-closing element is complete at once; its parent is at `depth`.
                if capturing.is_none() && depth == 6 && element.name().as_ref() == "Property" {
                    let library = element
                        .attributes()
                        .flatten()
                        .find(|attribute| attribute.key.as_ref() == "name")
                        .map(|attribute| attribute.value.to_string());
                    if library
                        .as_deref()
                        .is_some_and(|library| LIBRARIES.contains(&library))
                        && let Some(raw) = xml.get(start..position(&reader))
                        && let Some(staff) = tracks.last_mut().and_then(|staves| staves.last_mut())
                    {
                        staff.push(raw.to_owned());
                    }
                }
            }
            Event::End(_) => {
                if let Some((begin, element_depth)) = capturing
                    && element_depth == depth
                {
                    if let Some(raw) = xml.get(begin..position(&reader))
                        && let Some(staff) = tracks.last_mut().and_then(|staves| staves.last_mut())
                    {
                        staff.push(raw.to_owned());
                    }
                    capturing = None;
                }
                depth = depth.saturating_sub(1);
            }
            Event::Eof => break,
            _ => {}
        }
    }
    tracks
}

/// Regression tests for the verbatim track elements.
#[cfg(test)]
mod raw_tests {
    use super::*;

    #[test]
    fn sounds_and_audio_engine_are_captured_verbatim_per_track() {
        let xml = "<GPIF><Tracks count=\"2\">\
            <Track id=\"0\"><Name>A</Name>\
            <PalmMute>0.3</PalmMute><AutoBrush /><IconId>24</IconId>\
            <Sounds><Sound><Name><![CDATA[Blues]]></Name><Path>Stringed/EG</Path>\
            <RSE><EffectChain><Effect id=\"E1\"><Parameters>0.1 0.2</Parameters></Effect>\
            </EffectChain></RSE></Sound></Sounds>\
            <AudioEngineState>RSE</AudioEngineState></Track>\
            <Track id=\"1\"><Name>B</Name><Sounds/></Track>\
            </Tracks></GPIF>";
        let raw = capture_track_raw(xml);
        assert_eq!(raw.len(), 2);
        let first = raw.first().expect("one per track");
        assert_eq!(
            first.playback,
            [
                "<PalmMute>0.3</PalmMute>",
                "<AutoBrush />",
                "<IconId>24</IconId>"
            ]
        );
        assert_eq!(
            first.sounds.as_deref(),
            Some(
                "<Sounds><Sound><Name><![CDATA[Blues]]></Name><Path>Stringed/EG</Path>\
                 <RSE><EffectChain><Effect id=\"E1\"><Parameters>0.1 0.2</Parameters></Effect>\
                 </EffectChain></RSE></Sound></Sounds>"
            )
        );
        assert_eq!(
            first.audio_engine.as_deref(),
            Some("<AudioEngineState>RSE</AudioEngineState>")
        );
        let second = raw.get(1).expect("second track");
        assert_eq!(second.sounds.as_deref(), Some("<Sounds/>"));
        assert!(second.audio_engine.is_none());
    }

    #[test]
    fn a_missing_sounds_leaves_none_and_foreign_tracks_do_not_shift_the_indices() {
        // `<MasterTrack><Tracks>` holds ids, not `<Track>` elements: it must not count.
        let xml = "<GPIF><MasterTrack><Tracks>0 1</Tracks></MasterTrack>\
            <Tracks><Track id=\"0\"><Name>A</Name></Track>\
            <Track id=\"1\"><Name>B</Name><Sounds><Sound/></Sounds></Track></Tracks></GPIF>";
        let raw = capture_track_raw(xml);
        assert_eq!(raw.len(), 2);
        assert!(raw.first().expect("first").sounds.is_none());
        assert_eq!(
            raw.get(1).and_then(|track| track.sounds.as_deref()),
            Some("<Sounds><Sound/></Sounds>")
        );
    }

    #[test]
    fn audio_tracks_and_score_views_are_captured_verbatim() {
        let xml = "<GPIF><Score><Title>A</Title></Score>\
            <MasterTrack><Tracks>0</Tracks></MasterTrack>\
            <AudioTracks>\n</AudioTracks>\
            <Tracks><Track id=\"0\"><Name>A</Name></Track></Tracks>\
            <ScoreViews><ScoreView id=\"1\"/><ScoreView id=\"2\"/></ScoreViews></GPIF>";
        let sections = capture_gpif_sections(xml);
        assert_eq!(
            sections.audio_tracks.as_deref(),
            Some("<AudioTracks>\n</AudioTracks>")
        );
        assert_eq!(
            sections.score_views.as_deref(),
            Some("<ScoreViews><ScoreView id=\"1\"/><ScoreView id=\"2\"/></ScoreViews>")
        );
        let sections = capture_gpif_sections("<GPIF><AudioTracks/></GPIF>");
        assert_eq!(sections.audio_tracks.as_deref(), Some("<AudioTracks/>"));
        assert!(sections.score_views.is_none());
    }
}

// ---------------------------------------------------------------------------
// Score metadata
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub(crate) struct Score {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub sub_title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(rename = "Words", default)]
    pub words: String,
    #[serde(rename = "Music", default)]
    pub music: String,
    /// GuitarScore addition: used instead of Words and Music when both are the same person.
    #[serde(default)]
    pub words_and_music: String,
    #[serde(default)]
    pub copyright: String,
    #[serde(default)]
    pub tabber: String,
    #[serde(default)]
    pub instructions: String,
    #[serde(default)]
    pub notices: String,
    /// The first page's header and footer templates (HTML in CDATA), and the later pages'.
    #[serde(rename = "FirstPageHeader", default)]
    pub first_page_header: String,
    #[serde(rename = "FirstPageFooter", default)]
    pub first_page_footer: String,
    #[serde(rename = "PageHeader", default)]
    pub page_header: String,
    #[serde(rename = "PageFooter", default)]
    pub page_footer: String,
    /// Bars per line when every track is shown (Guitar Pro's multitrack view), `"4 4 2"`;
    /// the per-track `SystemsLayout` is for one track on its own.
    #[serde(rename = "ScoreSystemsLayout", default)]
    pub score_systems_layout: Option<String>,
    /// The default bars per line of the multitrack view.
    #[serde(rename = "ScoreSystemsDefaultLayout", default)]
    pub score_systems_default: Option<String>,
    /// Guitar Pro's multivoice mode. The text looks odd but is what it writes: `1>` when
    /// it is on, `0>` when it is off.
    #[serde(rename = "MultiVoice", default)]
    pub multi_voice: String,
}

// ---------------------------------------------------------------------------
// MasterTrack (tempo automations)
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct MasterTrack {
    #[expect(dead_code, reason = "part of the GPIF format; parsed, not used yet")]
    #[serde(rename = "Tracks", default)]
    pub tracks_count: String,
    /// `<Anacrusis />`: the score starts with a pickup bar.
    #[serde(rename = "Anacrusis", default)]
    pub anacrusis: Option<EnableTag>,
    #[serde(rename = "Automations", default)]
    pub automations: Option<AutomationsWrapper>,
    /// GuitarScore addition: the master effects, which hold the master volume and pan.
    #[serde(rename = "RSE", default)]
    pub rse: Option<MasterRse>,
}

/// The master track's `<RSE>` block.
#[derive(Debug, Deserialize)]
pub(crate) struct MasterRse {
    #[serde(rename = "Master", default)]
    pub master: Option<MasterEffects>,
}

/// `<Master>`: the master effect chain.
#[derive(Debug, Deserialize)]
pub(crate) struct MasterEffects {
    #[serde(rename = "Effect", default)]
    pub effects: Vec<MasterEffect>,
}

/// One master effect: its id and its parameter list.
#[derive(Debug, Deserialize)]
pub(crate) struct MasterEffect {
    #[serde(rename = "@id", default)]
    pub id: String,
    #[serde(rename = "Parameters", default)]
    pub parameters: Option<String>,
    /// `<ByPass />` switches the effect off.
    #[serde(rename = "ByPass", default)]
    pub by_pass: Option<EnableTag>,
    /// GuitarScore addition: the automation types Guitar Pro has switched off.
    #[serde(rename = "ByPassedAutomations", default)]
    pub bypassed_automations: Option<String>,
    /// GuitarScore addition: the effect's automation points.
    #[serde(rename = "Automations", default)]
    pub automations: Option<AutomationsWrapper>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct AutomationsWrapper {
    #[serde(rename = "Automation", default)]
    pub automations: Vec<Automation>,
}

#[derive(Debug, Deserialize, Clone)]
pub(crate) struct Automation {
    #[serde(rename = "Type", default)]
    pub automation_type: String,
    #[serde(rename = "Value", default)]
    pub value: Option<AutomationValue>,
    #[serde(rename = "Bar", default)]
    pub bar: i32,
    // GP7 stores this as a fractional position within the bar in `[0.0, 1.0)`
    // (e.g. `0.75`), not an integer tick offset. GuitarScore: a `Sound` automation counts
    // quarter notes instead (`3.5`), see `io/sound_places.rs`.
    #[serde(rename = "Position", default)]
    pub position: f32,
    /// GuitarScore addition: `true` when the automation is interpolated between points.
    #[serde(rename = "Linear", default)]
    pub linear: Option<String>,
    /// GuitarScore addition: whether Guitar Pro shows the automation.
    #[serde(rename = "Visible", default)]
    pub visible: Option<String>,
    /// GuitarScore addition: an automation's own text label.
    #[serde(rename = "Text", default)]
    pub text: Option<String>,
}

/// `<Value>` content of an automation. Most automation types (Tempo, …) use
/// plain text (`<Value>125 2</Value>`); **GP8** `SyncPoint` automations use a
/// structured element instead:
///   `<Value><BarIndex>0</BarIndex><BarOccurrence>0</BarOccurrence>…</Value>`
///
/// quick-xml maps named child elements onto matching fields (consuming the
/// element), while any *unmatched* element or bare text lands in `items`
/// (the `$value` catch-all). Verified experimentally with quick-xml 0.41:
/// both channels fill independently, so future GP versions that add more
/// children stay parseable and their data is preserved in `items`.
#[derive(Debug, Deserialize, Default, Clone)]
pub(crate) struct AutomationValue {
    /// Unmatched child elements / bare text, in document order.
    #[serde(rename = "$value", default)]
    pub items: Vec<String>,
    /// SyncPoint: the master bar this anchor belongs to.
    #[serde(rename = "BarIndex", default)]
    pub bar_index: Option<i32>,
    /// SyncPoint: which repeat occurrence of the bar (0 = first pass).
    #[serde(rename = "BarOccurrence", default)]
    pub bar_occurrence: Option<i32>,
    /// SyncPoint: tempo the *score* uses at this anchor (after this point).
    #[serde(rename = "ModifiedTempo", default)]
    pub modified_tempo: Option<f64>,
    /// SyncPoint: original song tempo.
    #[serde(rename = "OriginalTempo", default)]
    pub original_tempo: Option<f64>,
    /// SyncPoint: absolute audio-frame offset into the backing track.
    #[serde(rename = "FrameOffset", default)]
    pub frame_offset: Option<i64>,
}

// ---------------------------------------------------------------------------
// Tracks
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(crate) struct TracksWrapper {
    #[serde(rename = "Track", default)]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Track {
    #[expect(dead_code, reason = "part of the GPIF format; parsed, not used yet")]
    #[serde(rename = "@id", default)]
    pub id: i32,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "ShortName", default)]
    pub short_name: String,
    #[serde(rename = "Color", default)]
    pub color: Option<String>,
    /// GuitarScore addition: how many bars each system (line) of the page holds, e.g.
    /// `"4 4 3"` (GP7; the last count goes on for the rest).
    #[serde(rename = "SystemsLayout", default)]
    pub systems_layout: Option<String>,
    /// GuitarScore addition: Guitar Pro's default bars per line of this track
    /// (`SystemsDefautLayout`, with Guitar Pro's spelling).
    #[serde(rename = "SystemsDefautLayout", default)]
    pub systems_default: Option<String>,
    /// GuitarScore addition: the bars at which a new page starts (0-based), a GuitarScore
    /// attribute (Guitar Pro has no page breaks).
    #[serde(rename = "@gsPageBreaks", default)]
    pub page_breaks: Option<String>,
    /// GuitarScore addition: the bars kept on the line of the bar before, counted from 0.
    #[serde(rename = "@gsKeptBars", default)]
    pub kept_bars: Option<String>,
    /// GuitarScore addition: the song is shown in concert tone, a GuitarScore attribute of
    /// its first track.
    #[serde(rename = "@gsConcertTone", default)]
    pub concert_tone: Option<bool>,
    /// GuitarScore addition: the space between two lines, on the first track for the song.
    #[serde(rename = "@gsLineSpace", default)]
    pub line_space: Option<i32>,
    /// GuitarScore addition: at most this many bars per line, a GuitarScore attribute.
    #[serde(rename = "@gsBarsPerSystem", default)]
    pub bars_per_system: Option<u8>,
    /// GP6: track-level properties (Tuning, DiagramCollection, etc.)
    #[serde(rename = "Properties", default)]
    pub properties: Option<TrackPropertiesWrapper>,
    /// GP7: staves with per-staff properties
    #[serde(rename = "Staves", default)]
    pub staves: Option<StavesWrapper>,
    #[serde(rename = "GeneralMidi", default)]
    pub general_midi: Option<GeneralMidi>,
    /// GP7: the MIDI port and channels of the track (GP6 uses `GeneralMidi`).
    #[serde(rename = "MidiConnection", default)]
    pub midi_connection: Option<MidiConnection>,
    /// GP7's older `<MIDISettings>` (same fields as `<MidiConnection>`).
    #[serde(rename = "MIDISettings", default)]
    pub midi_settings: Option<MidiConnection>,
    /// GP7: whether the track is playing normally, soloed or muted.
    #[serde(rename = "PlaybackState", default)]
    pub playback_state: Option<String>,
    /// GP7: the track's RSE channel strip, which stores the mixer volume and pan.
    #[serde(rename = "RSE", default)]
    pub rse: Option<TrackRse>,
    #[serde(rename = "Transpose", default)]
    pub transpose: Option<Transpose>,
    /// GuitarScore addition: GP6's form of `<Transpose>`.
    #[serde(rename = "PartSounding", default)]
    pub part_sounding: Option<PartSounding>,
    /// GuitarScore addition: the instrument (GP7), e.g. type `electricGuitar`, `drumKit`.
    #[serde(rename = "InstrumentSet", default)]
    pub instrument_set: Option<InstrumentSet>,
    /// GuitarScore addition: the track's sounds (GP7). GP7 names the MIDI program here
    /// instead of in `<GeneralMidi>`.
    #[serde(rename = "Sounds", default)]
    pub sounds: Option<SoundsWrapper>,
    /// GuitarScore addition: the track's lyric lines as typed (GP6/GP7 `<Lyrics>`; the
    /// syllables are also on the beats).
    #[serde(rename = "Lyrics", default)]
    pub lyrics: Option<TrackLyrics>,
    /// GuitarScore addition: the track's automations. Guitar Pro writes several
    /// `<Automations>` blocks (its starting volume and pan, and the sound changes); a
    /// `Sound` one must be written back or a track whose sound changes during the song
    /// loses that change.
    #[serde(rename = "Automations", default)]
    pub automations: Vec<AutomationsWrapper>,
}

/// GuitarScore addition: `<Lyrics>` of a track, one `<Line>` per lyric line.
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TrackLyrics {
    #[serde(rename = "Line", default)]
    pub lines: Vec<TrackLyricLine>,
}

/// One lyric line of a track: its text and the bar it starts at (0-based).
#[derive(Debug, Default, Deserialize)]
pub(crate) struct TrackLyricLine {
    #[serde(rename = "Text", default)]
    pub text: String,
    #[serde(rename = "Offset", default)]
    pub offset: i32,
}

/// GuitarScore addition: `<Sounds>` of a GP7 track.
#[derive(Debug, Deserialize)]
pub(crate) struct SoundsWrapper {
    #[serde(rename = "Sound", default)]
    pub sounds: Vec<Sound>,
}

/// GuitarScore addition: one `<Sound>` of a GP7 track.
#[derive(Debug, Deserialize)]
pub(crate) struct Sound {
    /// The sound's name (Guitar Pro's `<Name>`, often CDATA).
    #[serde(rename = "Name", default)]
    pub name: Option<String>,
    /// Its RSE path, which a `Sound` automation quotes.
    #[serde(rename = "Path", default)]
    pub path: Option<String>,
    /// Its role (`Factory`, `User`, ...).
    #[serde(rename = "Role", default)]
    pub role: Option<String>,
    #[serde(rename = "MIDI", default)]
    pub midi: Option<SoundMidi>,
}

/// GuitarScore addition: the `<MIDI>` part of a GP7 `<Sound>`.
#[derive(Debug, Deserialize)]
pub(crate) struct SoundMidi {
    #[serde(rename = "Program", default)]
    pub program: Option<i32>,
}

/// GuitarScore addition: `<InstrumentSet>` of a GP7 track (only the fields used).
#[derive(Debug, Deserialize)]
pub(crate) struct InstrumentSet {
    /// Display name, e.g. "Electric Guitar".
    #[serde(rename = "Name", default)]
    pub name: Option<String>,
    /// Type id, e.g. `electricGuitar`, `electricBass`, `drumKit`, `voice`.
    #[serde(rename = "Type", default)]
    pub kind: Option<String>,
}

/// GuitarScore addition: one child of a `<Properties>` block, in document order. Guitar
/// Pro 8 may write a `<Name>` between `<Property>` elements; a derived `Vec<Property>`
/// field would then treat a later `<Property>` as a duplicate field and fail to read the
/// whole file. Collecting the children as a sequence accepts any order, and any other
/// child is passed over (as the derived reader did), not a reason to refuse the file.
#[derive(Debug, Deserialize)]
pub(crate) enum PropertiesChild {
    // Boxed: a `Property` is much larger than the other variants.
    #[serde(rename = "Property")]
    Property(Box<Property>),
    #[serde(rename = "Name")]
    Name(String),
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
struct PropertiesChildren {
    #[serde(rename = "$value", default)]
    children: Vec<PropertiesChild>,
}

/// A track's or a staff's `<Properties>`: its properties, and the `<Name>` among them (a
/// track's: GP6's tuning name; a staff's: the tuning's name, "Standard").
#[derive(Debug, Default)]
pub(crate) struct PropertiesWrapper {
    pub properties: Vec<Property>,
    pub name: Option<String>,
}

impl<'de> Deserialize<'de> for PropertiesWrapper {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = PropertiesChildren::deserialize(deserializer)?;
        let mut wrapper = Self::default();
        for child in raw.children {
            match child {
                PropertiesChild::Property(property) => wrapper.properties.push(*property),
                PropertiesChild::Name(name) => wrapper.name = Some(name),
                PropertiesChild::Other => {}
            }
        }
        Ok(wrapper)
    }
}

/// A track's `<Properties>`.
pub(crate) type TrackPropertiesWrapper = PropertiesWrapper;
/// A staff's `<Properties>`.
pub(crate) type StaffPropertiesWrapper = PropertiesWrapper;

#[derive(Debug, Deserialize)]
pub(crate) struct StavesWrapper {
    #[serde(rename = "Staff", default)]
    pub staves: Vec<Staff>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Staff {
    #[serde(rename = "Properties", default)]
    pub properties: Option<StaffPropertiesWrapper>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct GeneralMidi {
    #[serde(rename = "Program", default, deserialize_with = "optional_integer")]
    pub program: Option<i32>,
    #[serde(rename = "Port", default, deserialize_with = "optional_integer")]
    pub port: Option<i32>,
    #[serde(
        rename = "PrimaryChannel",
        default,
        deserialize_with = "optional_integer"
    )]
    pub primary_channel: Option<i32>,
    #[serde(
        rename = "SecondaryChannel",
        default,
        deserialize_with = "optional_integer"
    )]
    pub secondary_channel: Option<i32>,
}

/// GP7's `<MidiConnection>`: where a track sends its MIDI.
#[derive(Debug, Deserialize)]
pub(crate) struct MidiConnection {
    #[serde(rename = "Port", default, deserialize_with = "optional_integer")]
    pub port: Option<i32>,
    #[serde(
        rename = "PrimaryChannel",
        default,
        deserialize_with = "optional_integer"
    )]
    pub primary_channel: Option<i32>,
    #[serde(
        rename = "SecondaryChannel",
        default,
        deserialize_with = "optional_integer"
    )]
    pub secondary_channel: Option<i32>,
}

/// GP7's `<RSE>` block of a track.
#[derive(Debug, Deserialize)]
pub(crate) struct TrackRse {
    #[serde(rename = "ChannelStrip", default)]
    pub channel_strip: Option<ChannelStrip>,
}

/// The RSE channel strip; its `<Parameters>` hold the track's mixer state.
#[derive(Debug, Deserialize)]
pub(crate) struct ChannelStrip {
    #[serde(rename = "Parameters", default)]
    pub parameters: Option<String>,
    /// GuitarScore addition: the automation types Guitar Pro has switched off.
    #[serde(rename = "ByPassedAutomations", default)]
    pub bypassed_automations: Option<String>,
}

/// GP6: how the instrument sounds against what is written for it.
#[derive(Debug, Deserialize)]
pub(crate) struct PartSounding {
    /// In semitones, octaves included (-12 for a guitar).
    #[serde(rename = "TranspositionPitch", default)]
    pub transposition: Option<i32>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct Transpose {
    #[serde(rename = "Chromatic", default)]
    pub chromatic: Option<i32>,
    #[serde(rename = "Octave", default)]
    pub octave: Option<i32>,
}
