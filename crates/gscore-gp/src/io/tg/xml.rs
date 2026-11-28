//! The TuxGuitar 2.x XML as `serde` structures.

use serde::Deserialize;

// The XML document
// ---------------------------------------------------------------------------

#[derive(Debug, Deserialize)]
pub(super) struct TgFile {
    #[serde(rename = "TGSong", default)]
    pub(super) song: Option<TgSong>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgSong {
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(default)]
    pub(super) artist: Option<String>,
    #[serde(default)]
    pub(super) album: Option<String>,
    #[serde(default)]
    pub(super) author: Option<String>,
    #[serde(default)]
    pub(super) date: Option<String>,
    #[serde(default)]
    pub(super) copyright: Option<String>,
    #[serde(default)]
    pub(super) writer: Option<String>,
    #[serde(default)]
    pub(super) transcriber: Option<String>,
    #[serde(default)]
    pub(super) comments: Option<String>,
    #[serde(rename = "TGChannel", default)]
    pub(super) channels: Vec<TgChannel>,
    #[serde(rename = "TGMeasureHeader", default)]
    pub(super) headers: Vec<TgHeader>,
    #[serde(rename = "TGTrack", default)]
    pub(super) tracks: Vec<TgTrack>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgChannel {
    #[serde(default)]
    pub(super) id: Option<i32>,
    #[serde(default)]
    pub(super) bank: Option<i32>,
    #[serde(default)]
    pub(super) program: Option<i32>,
    #[serde(default)]
    pub(super) volume: Option<i32>,
    #[serde(default)]
    pub(super) balance: Option<i32>,
    #[serde(default)]
    pub(super) chorus: Option<i32>,
    #[serde(default)]
    pub(super) reverb: Option<i32>,
    #[serde(default)]
    pub(super) phaser: Option<i32>,
    #[serde(default)]
    pub(super) tremolo: Option<i32>,
    #[expect(
        dead_code,
        reason = "part of the TG format; the model keeps no channel name"
    )]
    #[serde(default)]
    pub(super) name: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgHeader {
    #[serde(rename = "timeSignature", default)]
    pub(super) time_signature: Option<TgTimeSignature>,
    #[serde(default)]
    pub(super) tempo: Option<TgTempo>,
    #[serde(rename = "repeatOpen", default)]
    pub(super) repeat_open: Option<TgUnit>,
    #[serde(rename = "repeatClose", default)]
    pub(super) repeat_close: Option<i32>,
    #[serde(rename = "repeatAlternative", default)]
    pub(super) repeat_alternative: Option<TgRepeatAlternative>,
    #[serde(default)]
    pub(super) marker: Option<TgMarker>,
    #[serde(rename = "tripletFeel", default)]
    pub(super) triplet_feel: Option<String>,
    #[serde(rename = "lineBreak", default)]
    pub(super) line_break: Option<TgUnit>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgTimeSignature {
    #[serde(rename = "@numerator", default)]
    pub(super) numerator: Option<i32>,
    #[serde(rename = "@denominator", default)]
    pub(super) denominator: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgTempo {
    #[serde(rename = "$text", default)]
    pub(super) value: Option<i32>,
    #[serde(rename = "@base", default)]
    pub(super) base: Option<i32>,
    #[serde(rename = "@dotted", default)]
    pub(super) dotted: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgRepeatAlternative {
    #[serde(rename = "alternative", default)]
    pub(super) alternatives: Vec<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgMarker {
    #[serde(rename = "@R", default)]
    pub(super) r: Option<i32>,
    #[serde(rename = "@G", default)]
    pub(super) g: Option<i32>,
    #[serde(rename = "@B", default)]
    pub(super) b: Option<i32>,
    #[serde(rename = "$text", default)]
    pub(super) title: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgTrack {
    #[serde(rename = "@maxFret", default)]
    pub(super) max_fret: Option<i32>,
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(rename = "soloMute", default)]
    pub(super) solo_mute: Option<String>,
    #[serde(rename = "channelId", default)]
    pub(super) channel_id: Option<i32>,
    #[serde(default)]
    pub(super) offset: Option<i32>,
    #[serde(default)]
    pub(super) color: Option<TgColor>,
    #[serde(rename = "TGString", default)]
    pub(super) strings: Vec<i32>,
    #[serde(rename = "TGLyric", default)]
    pub(super) lyric: Option<TgLyric>,
    #[serde(rename = "TGMeasure", default)]
    pub(super) measures: Vec<TgMeasure>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgColor {
    #[serde(rename = "@R", default)]
    pub(super) r: Option<i32>,
    #[serde(rename = "@G", default)]
    pub(super) g: Option<i32>,
    #[serde(rename = "@B", default)]
    pub(super) b: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgLyric {
    #[serde(rename = "@from", default)]
    pub(super) from: Option<i32>,
    #[serde(rename = "$text", default)]
    pub(super) text: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgMeasure {
    #[serde(default)]
    pub(super) clef: Option<String>,
    #[serde(rename = "keySignature", default)]
    pub(super) key_signature: Option<i32>,
    #[serde(rename = "TGBeat", default)]
    pub(super) beats: Vec<TgBeat>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgBeat {
    #[expect(dead_code, reason = "part of the TG format; exact start is not used")]
    #[serde(rename = "preciseStart", default)]
    pub(super) precise_start: Option<i64>,
    #[serde(default)]
    pub(super) stroke: Option<TgStroke>,
    #[serde(rename = "pickStroke", default)]
    pub(super) pick_stroke: Option<String>,
    #[serde(default)]
    pub(super) chord: Option<TgChord>,
    #[serde(default)]
    pub(super) text: Option<String>,
    #[serde(rename = "voice", default)]
    pub(super) voices: Vec<TgVoice>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgStroke {
    #[serde(rename = "@direction", default)]
    pub(super) direction: Option<String>,
    #[serde(rename = "@value", default)]
    pub(super) value: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgChord {
    #[serde(default)]
    pub(super) name: Option<String>,
    #[serde(rename = "firstFret", default)]
    pub(super) first_fret: Option<i32>,
    #[serde(rename = "string", default)]
    pub(super) strings: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgVoice {
    #[serde(rename = "@empty", default)]
    pub(super) empty: Option<String>,
    #[expect(
        dead_code,
        reason = "part of the TG format; the voice direction is not used"
    )]
    #[serde(rename = "@direction", default)]
    pub(super) direction: Option<String>,
    #[serde(default)]
    pub(super) duration: Option<TgDuration>,
    #[serde(default)]
    pub(super) note: Vec<TgNote>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgDuration {
    #[serde(rename = "@value", default)]
    pub(super) value: Option<i32>,
    #[serde(rename = "@dotted", default)]
    pub(super) dotted: Option<String>,
    #[serde(rename = "divisionType", default)]
    pub(super) division_type: Option<TgDivisionType>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgDivisionType {
    #[serde(rename = "@enters", default)]
    pub(super) enters: Option<i32>,
    #[serde(rename = "@times", default)]
    pub(super) times: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgNote {
    #[serde(rename = "@string", default)]
    pub(super) string: Option<i32>,
    #[serde(rename = "@value", default)]
    pub(super) value: Option<i32>,
    #[serde(rename = "@velocity", default)]
    pub(super) velocity: Option<i32>,
    #[serde(rename = "@tiedNote", default)]
    pub(super) tied_note: Option<String>,
    #[serde(default)]
    pub(super) vibrato: Option<TgUnit>,
    #[serde(rename = "deadNote", default)]
    pub(super) dead_note: Option<TgUnit>,
    #[serde(default)]
    pub(super) slide: Option<TgUnit>,
    #[serde(default)]
    pub(super) hammer: Option<TgUnit>,
    #[serde(rename = "ghostNote", default)]
    pub(super) ghost_note: Option<TgUnit>,
    #[serde(rename = "accentuatedNote", default)]
    pub(super) accentuated_note: Option<TgUnit>,
    #[serde(rename = "heavyAccentuatedNote", default)]
    pub(super) heavy_accentuated_note: Option<TgUnit>,
    #[serde(rename = "palmMute", default)]
    pub(super) palm_mute: Option<TgUnit>,
    #[serde(default)]
    pub(super) staccato: Option<TgUnit>,
    #[serde(default)]
    pub(super) tapping: Option<TgUnit>,
    #[serde(default)]
    pub(super) slapping: Option<TgUnit>,
    #[serde(default)]
    pub(super) popping: Option<TgUnit>,
    #[serde(rename = "fadeIn", default)]
    pub(super) fade_in: Option<TgUnit>,
    #[serde(rename = "letRing", default)]
    pub(super) let_ring: Option<TgUnit>,
    #[serde(default)]
    pub(super) bend: Option<TgPointList>,
    #[serde(rename = "tremoloBar", default)]
    pub(super) tremolo_bar: Option<TgPointList>,
    #[serde(default)]
    pub(super) harmonic: Option<TgHarmonic>,
    #[serde(default)]
    pub(super) grace: Option<TgGrace>,
    #[serde(default)]
    pub(super) trill: Option<TgTrill>,
    #[serde(rename = "tremoloPicking", default)]
    pub(super) tremolo_picking: Option<TgTremoloPicking>,
    #[expect(dead_code, reason = "part of the TG format; a display-only spelling")]
    #[serde(rename = "alternativeEnharmonic", default)]
    pub(super) alternative_enharmonic: Option<TgUnit>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgPointList {
    #[serde(rename = "point", default)]
    pub(super) points: Vec<TgPoint>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgPoint {
    #[serde(rename = "@position", default)]
    pub(super) position: Option<i32>,
    #[serde(rename = "@value", default)]
    pub(super) value: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgHarmonic {
    #[serde(rename = "@type", default)]
    pub(super) kind: Option<String>,
    #[serde(rename = "@data", default)]
    pub(super) data: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgGrace {
    #[serde(rename = "@fret", default)]
    pub(super) fret: Option<i32>,
    #[serde(rename = "@duration", default)]
    pub(super) duration: Option<i32>,
    #[serde(rename = "@dynamic", default)]
    pub(super) dynamic: Option<i32>,
    #[serde(rename = "@transition", default)]
    pub(super) transition: Option<String>,
    #[serde(rename = "@onBeat", default)]
    pub(super) on_beat: Option<String>,
    #[serde(rename = "@dead", default)]
    pub(super) dead: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgTrill {
    #[serde(rename = "@fret", default)]
    pub(super) fret: Option<i32>,
    #[serde(rename = "@duration", default)]
    pub(super) duration: Option<i32>,
}

#[derive(Debug, Default, Deserialize)]
pub(super) struct TgTremoloPicking {
    #[serde(rename = "@duration", default)]
    pub(super) duration: Option<i32>,
}

/// An empty XML element used as a presence flag (`<repeatOpen/>`, `<vibrato/>`).
#[derive(Debug, Deserialize)]
pub(super) struct TgUnit;

// ---------------------------------------------------------------------------
