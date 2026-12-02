//! The messages between the app and a plugin host process (M24 step 3), as bytes on its
//! stdin and stdout: each a length (u32, little-endian) and that many bytes, the first of
//! them saying which message it is.
//!
//! What a host sends back is read as hostile: a plugin with a memory fault can write
//! anything. Every length is capped, every read checked; a message that does not decode
//! is an error, and the host is then stopped.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use crate::{
    AudioConfig, Description, Format, MAX_NOTES, Note, NoteKind, Param, PluginInfo, Transport,
};

/// The largest message read (a scan of a big library, a large settings blob): 64 MiB.
pub(crate) const MAX_MESSAGE: usize = 64 << 20;
/// The most samples a block carries per side.
const MAX_FRAMES: usize = 1 << 16;
/// The most items of a list (plugins, parameters, values).
const MAX_ITEMS: usize = 1 << 16;

/// From the app to the host.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum ToHost {
    /// Make plugin `id` of `library` an effect (or, `instrument`, a sound source played
    /// by notes) with the settings `state` and start it.
    Start {
        library: PathBuf,
        id: String,
        state: Vec<u8>,
        config: AudioConfig,
        instrument: bool,
    },
    /// One block of sound to run through it, with parameter changes before it, the notes
    /// played in it (an instrument), and whether it renders offline (an export).
    Process {
        params: Vec<(u32, f64)>,
        notes: Vec<Note>,
        transport: Transport,
        left: Vec<f32>,
        right: Vec<f32>,
        offline: bool,
    },
    /// Forget the sound so far.
    Reset,
    /// The plugin's parameters with `state` loaded (in a host of its own).
    Describe {
        library: PathBuf,
        id: String,
        state: Vec<u8>,
    },
    /// The plugins of one library (in a host of its own: a library that crashes while it
    /// is opened takes only that host).
    Scan { library: PathBuf },
    /// Stop the plugin and end.
    Quit,
    /// Open the plugin's editor in a floating window, titled, at a display scale, kept
    /// above the app's window when its native id is known (see `Effect::open_editor`).
    OpenEditor {
        title: String,
        scale: f64,
        parent: Option<u64>,
    },
    /// Close it.
    CloseEditor,
    /// Send the plugin's saved settings now (`FromHost::State`, even when unchanged): the
    /// app takes them before it saves. Nothing else asks for them while the editor is
    /// open (2026-12-02: asked every second, Padshop changed them each time by itself).
    GetState,
}

/// From the host to the app.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum FromHost {
    /// The plugin started (its latency), or why not.
    Started(Result<u32, String>),
    /// A block back (same length as sent), or why the plugin failed on it.
    Processed(Result<(Vec<f32>, Vec<f32>), String>),
    /// The answer to `Describe`: the plugin, its parameters, their values and the plugin's
    /// own text for each, and its latency.
    Described(Result<Description, String>),
    /// The answer to `Scan`.
    Scanned(Result<Vec<PluginInfo>, String>),
    /// The answer to `OpenEditor`.
    EditorOpened(Result<(), String>),
    /// The editor was closed (by the user, or by `CloseEditor`).
    EditorClosed,
    /// The plugin's saved settings: as its editor closed, or asked for with `GetState`.
    State(Vec<u8>),
    /// The plugin was restarted with another latency (frames, its own).
    Latency(u32),
}

/// Writes `message` as one frame.
pub(crate) fn write_frame(out: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let len = u32::try_from(body.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "message too long"))?;
    out.write_all(&len.to_le_bytes())?;
    out.write_all(body)?;
    out.flush()
}

/// Reads one frame (`None` at the end of the stream).
pub(crate) fn read_frame(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0_u8; 4];
    match input.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = usize::try_from(u32::from_le_bytes(len)).unwrap_or(usize::MAX);
    if len > MAX_MESSAGE {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "message too long",
        ));
    }
    let mut body = vec![0_u8; len];
    input.read_exact(&mut body)?;
    Ok(Some(body))
}

impl ToHost {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        match self {
            ToHost::Start {
                library,
                id,
                state,
                config,
                instrument,
            } => {
                w.u8(0);
                w.path(library);
                w.text(id);
                w.bytes(state);
                w.u32(config.sample_rate);
                w.u32(config.max_frames);
                w.u8(u8::from(*instrument));
            }
            ToHost::Process {
                params,
                notes,
                transport,
                left,
                right,
                offline,
            } => {
                w.u8(1);
                w.u32(len32(params.len()));
                for &(id, value) in params {
                    w.u32(id);
                    w.f64(value);
                }
                w.u32(len32(notes.len()));
                for note in notes {
                    w.note(note);
                }
                w.transport(transport);
                w.u8(u8::from(*offline));
                w.samples(left);
                w.samples(right);
            }
            ToHost::Reset => w.u8(2),
            ToHost::Describe { library, id, state } => {
                w.u8(3);
                w.path(library);
                w.text(id);
                w.bytes(state);
            }
            ToHost::Scan { library } => {
                w.u8(4);
                w.path(library);
            }
            ToHost::Quit => w.u8(5),
            ToHost::OpenEditor {
                title,
                scale,
                parent,
            } => {
                w.u8(6);
                w.text(title);
                w.f64(*scale);
                // 0 is no window in X11 and Win32 alike: it stands for none.
                w.u64(parent.unwrap_or(0));
            }
            ToHost::CloseEditor => w.u8(7),
            ToHost::GetState => w.u8(8),
        }
        w.0
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        let message = match r.u8()? {
            0 => ToHost::Start {
                library: r.path()?,
                id: r.text()?,
                state: r.bytes()?,
                config: AudioConfig {
                    sample_rate: r.u32()?,
                    max_frames: r.u32()?,
                },
                instrument: r.u8()? != 0,
            },
            1 => {
                let count = r.count()?;
                let mut params = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    params.push((r.u32()?, r.f64()?));
                }
                let count = r.count()?;
                if count > MAX_NOTES {
                    return Err("a block has too many notes".into());
                }
                let mut notes = Vec::with_capacity(count);
                for _ in 0..count {
                    notes.push(r.note()?);
                }
                ToHost::Process {
                    params,
                    notes,
                    transport: r.transport()?,
                    offline: r.u8()? != 0,
                    left: r.samples()?,
                    right: r.samples()?,
                }
            }
            2 => ToHost::Reset,
            3 => ToHost::Describe {
                library: r.path()?,
                id: r.text()?,
                state: r.bytes()?,
            },
            4 => ToHost::Scan { library: r.path()? },
            5 => ToHost::Quit,
            6 => ToHost::OpenEditor {
                title: r.text()?,
                scale: r.f64()?,
                parent: Some(r.u64()?).filter(|id| *id != 0),
            },
            7 => ToHost::CloseEditor,
            8 => ToHost::GetState,
            other => return Err(format!("unknown message {other}")),
        };
        r.end()?;
        Ok(message)
    }
}

impl FromHost {
    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut w = Writer::default();
        match self {
            FromHost::Started(result) => {
                w.u8(0);
                w.result(result, |w, latency| w.u32(*latency));
            }
            FromHost::Processed(result) => {
                w.u8(1);
                w.result(result, |w, (left, right)| {
                    w.samples(left);
                    w.samples(right);
                });
            }
            FromHost::Described(result) => {
                w.u8(2);
                w.result(result, |w, (info, params, values, texts, latency)| {
                    w.info(info);
                    w.u32(len32(params.len()));
                    for param in params {
                        w.param(param);
                    }
                    w.u32(len32(values.len()));
                    for value in values {
                        w.f64(*value);
                    }
                    w.u32(len32(texts.len()));
                    for text in texts {
                        w.text(text);
                    }
                    w.u32(*latency);
                });
            }
            FromHost::Scanned(result) => {
                w.u8(3);
                w.result(result, |w, plugins| {
                    w.u32(len32(plugins.len()));
                    for info in plugins {
                        w.info(info);
                    }
                });
            }
            FromHost::EditorOpened(result) => {
                w.u8(4);
                w.result(result, |_, ()| {});
            }
            FromHost::EditorClosed => w.u8(5),
            FromHost::State(state) => {
                w.u8(6);
                w.bytes(state);
            }
            FromHost::Latency(latency) => {
                w.u8(7);
                w.u32(*latency);
            }
        }
        w.0
    }

    pub(crate) fn decode(bytes: &[u8]) -> Result<Self, String> {
        let mut r = Reader(bytes);
        let message = match r.u8()? {
            0 => FromHost::Started(r.result(Reader::u32)?),
            1 => FromHost::Processed(r.result(|r| Ok((r.samples()?, r.samples()?)))?),
            2 => FromHost::Described(r.result(|r| {
                let info = r.info()?;
                let count = r.count()?;
                let mut params = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    params.push(r.param()?);
                }
                let count = r.count()?;
                let mut values = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    values.push(r.f64()?);
                }
                let count = r.count()?;
                let mut texts = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    texts.push(r.text()?);
                }
                Ok((info, params, values, texts, r.u32()?))
            })?),
            3 => FromHost::Scanned(r.result(|r| {
                let count = r.count()?;
                let mut plugins = Vec::with_capacity(count.min(1024));
                for _ in 0..count {
                    plugins.push(r.info()?);
                }
                Ok(plugins)
            })?),
            4 => FromHost::EditorOpened(r.result(|_| Ok(()))?),
            5 => FromHost::EditorClosed,
            6 => FromHost::State(r.bytes()?),
            7 => FromHost::Latency(r.u32()?),
            other => return Err(format!("unknown answer {other}")),
        };
        r.end()?;
        Ok(message)
    }
}

/// A count as written (lists never come near 4 billion items; a longer one is cut).
fn len32(len: usize) -> u32 {
    u32::try_from(len).unwrap_or(u32::MAX)
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    fn u32(&mut self, value: u32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn f64(&mut self, value: f64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn u64(&mut self, value: u64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn bytes(&mut self, bytes: &[u8]) {
        self.u32(len32(bytes.len()));
        self.0.extend_from_slice(bytes);
    }

    fn text(&mut self, text: &str) {
        self.bytes(text.as_bytes());
    }

    fn path(&mut self, path: &std::path::Path) {
        self.bytes(path.as_os_str().as_encoded_bytes());
    }

    fn samples(&mut self, samples: &[f32]) {
        self.u32(len32(samples.len()));
        for sample in samples {
            self.0.extend_from_slice(&sample.to_le_bytes());
        }
    }

    fn result<T>(&mut self, result: &Result<T, String>, ok: impl FnOnce(&mut Self, &T)) {
        match result {
            Ok(value) => {
                self.u8(1);
                ok(self, value);
            }
            Err(error) => {
                self.u8(0);
                self.text(error);
            }
        }
    }

    fn info(&mut self, info: &PluginInfo) {
        self.u8(match info.format {
            Format::Clap => 0,
            Format::Vst3 => 1,
        });
        self.text(&info.id);
        self.text(&info.name);
        self.text(&info.vendor);
        self.text(&info.version);
        self.u32(len32(info.features.len()));
        for feature in &info.features {
            self.text(feature);
        }
    }

    fn transport(&mut self, transport: &Transport) {
        self.f64(transport.tempo);
        self.u8(u8::from(transport.playing));
        self.f64(transport.beats);
        self.f64(transport.bar_start);
        self.0.extend_from_slice(&transport.bar.to_le_bytes());
        self.0.extend_from_slice(&transport.numerator.to_le_bytes());
        self.0
            .extend_from_slice(&transport.denominator.to_le_bytes());
    }

    fn note(&mut self, note: &Note) {
        self.u32(note.at);
        self.u32(note.id);
        self.u8(note.key);
        let (kind, value) = match note.kind {
            NoteKind::On { velocity } => (0, velocity),
            NoteKind::Off => (1, 0.0),
            NoteKind::Tuning { semitones } => (2, semitones),
        };
        self.u8(kind);
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    fn param(&mut self, param: &Param) {
        self.u32(param.id);
        self.text(&param.name);
        self.text(&param.module);
        self.f64(param.min);
        self.f64(param.max);
        self.f64(param.default);
        self.u8(u8::from(param.stepped)
            | u8::from(param.hidden) << 1
            | u8::from(param.read_only) << 2);
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, len: usize) -> Result<&[u8], String> {
        if self.0.len() < len {
            return Err("the message ends early".into());
        }
        let (head, rest) = self.0.split_at(len);
        self.0 = rest;
        Ok(head)
    }

    fn u8(&mut self) -> Result<u8, String> {
        self.take(1)?
            .first()
            .copied()
            .ok_or_else(|| "the message ends early".to_owned())
    }

    fn u32(&mut self) -> Result<u32, String> {
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| "bad number")?;
        Ok(u32::from_le_bytes(bytes))
    }

    fn f64(&mut self) -> Result<f64, String> {
        let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| "bad number")?;
        Ok(f64::from_le_bytes(bytes))
    }

    fn u64(&mut self) -> Result<u64, String> {
        let bytes: [u8; 8] = self.take(8)?.try_into().map_err(|_| "bad number")?;
        Ok(u64::from_le_bytes(bytes))
    }

    /// A list's length, refused past [`MAX_ITEMS`].
    fn count(&mut self) -> Result<usize, String> {
        let count = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
        if count > MAX_ITEMS {
            return Err("a list is too long".into());
        }
        Ok(count)
    }

    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let len = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
        Ok(self.take(len)?.to_vec())
    }

    fn text(&mut self) -> Result<String, String> {
        String::from_utf8(self.bytes()?).map_err(|_| "a text is not UTF-8".to_owned())
    }

    fn path(&mut self) -> Result<PathBuf, String> {
        // Paths travel as the platform's bytes; on Unix any bytes are a path, elsewhere
        // they must be UTF-8 (as std accepts them).
        let bytes = self.bytes()?;
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            Ok(PathBuf::from(std::ffi::OsString::from_vec(bytes)))
        }
        #[cfg(not(unix))]
        {
            String::from_utf8(bytes)
                .map(PathBuf::from)
                .map_err(|_| "a path is not UTF-8".to_owned())
        }
    }

    fn samples(&mut self) -> Result<Vec<f32>, String> {
        let len = usize::try_from(self.u32()?).unwrap_or(usize::MAX);
        if len > MAX_FRAMES {
            return Err("a block is too long".into());
        }
        let bytes = self.take(len.saturating_mul(4))?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|chunk| {
                let sample = f32::from_le_bytes(*chunk);
                if sample.is_finite() { sample } else { 0.0 }
            })
            .collect())
    }

    fn result<T>(
        &mut self,
        ok: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<Result<T, String>, String> {
        match self.u8()? {
            1 => Ok(Ok(ok(self)?)),
            0 => Ok(Err(self.text()?)),
            other => Err(format!("bad result tag {other}")),
        }
    }

    fn info(&mut self) -> Result<PluginInfo, String> {
        let format = match self.u8()? {
            0 => Format::Clap,
            1 => Format::Vst3,
            other => return Err(format!("unknown plugin format {other}")),
        };
        let id = self.text()?;
        let name = self.text()?;
        let vendor = self.text()?;
        let version = self.text()?;
        let count = self.count()?;
        let mut features = Vec::with_capacity(count.min(64));
        for _ in 0..count {
            features.push(self.text()?);
        }
        Ok(PluginInfo {
            format,
            id,
            name,
            vendor,
            version,
            features,
        })
    }

    fn transport(&mut self) -> Result<Transport, String> {
        let tempo = self.f64()?;
        let playing = self.u8()? != 0;
        let beats = self.f64()?;
        let bar_start = self.f64()?;
        let bar = i32::from_le_bytes(self.take(4)?.try_into().map_err(|_| "bad number")?);
        let numerator = u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| "bad number")?);
        let denominator = u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| "bad number")?);
        Ok(Transport {
            tempo,
            playing,
            beats,
            bar_start,
            bar,
            numerator,
            denominator,
        }
        .sanitized())
    }

    fn note(&mut self) -> Result<Note, String> {
        let at = self.u32()?;
        let id = self.u32()?;
        let key = self.u8()?.min(127);
        let kind = self.u8()?;
        let bytes: [u8; 4] = self.take(4)?.try_into().map_err(|_| "bad number")?;
        let value = f32::from_le_bytes(bytes);
        let value = if value.is_finite() { value } else { 0.0 };
        let kind = match kind {
            0 => NoteKind::On {
                velocity: value.clamp(0.0, 1.0),
            },
            1 => NoteKind::Off,
            2 => NoteKind::Tuning {
                semitones: value.clamp(-120.0, 120.0),
            },
            other => return Err(format!("unknown note event {other}")),
        };
        Ok(Note { at, id, key, kind })
    }

    fn param(&mut self) -> Result<Param, String> {
        let id = self.u32()?;
        let name = self.text()?;
        let module = self.text()?;
        let (min, max, default) = (self.f64()?, self.f64()?, self.f64()?);
        let flags = self.u8()?;
        Ok(Param {
            id,
            name,
            module,
            min,
            max,
            default,
            stepped: flags & 1 != 0,
            hidden: flags & 2 != 0,
            read_only: flags & 4 != 0,
        })
    }

    fn end(&self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err("the message has bytes left over".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_message_reads_back_as_written() {
        let info = PluginInfo {
            format: Format::Clap,
            id: "a.b".into(),
            name: "Näme".into(),
            vendor: "V".into(),
            version: "1".into(),
            features: vec!["audio-effect".into(), "stereo".into()],
        };
        let param = Param {
            id: 7,
            name: "Gain".into(),
            module: "Out".into(),
            min: -1.0,
            max: 2.0,
            default: 0.5,
            stepped: true,
            hidden: false,
            read_only: true,
        };
        let to_host = [
            ToHost::Start {
                library: "/x/y.clap".into(),
                id: "a.b".into(),
                state: vec![1, 2, 3],
                config: AudioConfig {
                    sample_rate: 48_000,
                    max_frames: 64,
                },
                instrument: true,
            },
            ToHost::Process {
                params: vec![(1, 0.25)],
                notes: vec![
                    Note {
                        at: 3,
                        id: 9,
                        key: 64,
                        kind: NoteKind::On { velocity: 0.5 },
                    },
                    Note {
                        at: 5,
                        id: 9,
                        key: 64,
                        kind: NoteKind::Tuning { semitones: 1.5 },
                    },
                    Note {
                        at: 63,
                        id: 9,
                        key: 64,
                        kind: NoteKind::Off,
                    },
                ],
                transport: Transport {
                    tempo: 96.5,
                    playing: true,
                    beats: 17.25,
                    bar_start: 16.0,
                    bar: 4,
                    numerator: 7,
                    denominator: 8,
                },
                left: vec![0.5, -0.5],
                right: vec![0.0, 1.0],
                offline: true,
            },
            ToHost::Reset,
            ToHost::Describe {
                library: "/z.clap".into(),
                id: "c".into(),
                state: Vec::new(),
            },
            ToHost::Scan {
                library: "/z.clap".into(),
            },
            ToHost::Quit,
            ToHost::OpenEditor {
                title: "Room".into(),
                scale: 1.5,
                parent: None,
            },
            ToHost::OpenEditor {
                title: "Hall".into(),
                scale: 1.0,
                parent: Some(0x0360_0007),
            },
            ToHost::CloseEditor,
            ToHost::GetState,
        ];
        for message in to_host {
            assert_eq!(ToHost::decode(&message.encode()).unwrap(), message);
        }
        let from_host = [
            FromHost::Started(Ok(64)),
            FromHost::Started(Err("no".into())),
            FromHost::Processed(Ok((vec![0.1], vec![0.2]))),
            FromHost::Described(Ok((
                info.clone(),
                vec![param],
                vec![0.5],
                vec!["half".into()],
                3,
            ))),
            FromHost::Scanned(Ok(vec![info])),
            FromHost::Scanned(Err("crash".into())),
            FromHost::EditorOpened(Ok(())),
            FromHost::EditorOpened(Err("no".into())),
            FromHost::EditorClosed,
            FromHost::State(vec![9, 8]),
            FromHost::Latency(256),
        ];
        for message in from_host {
            assert_eq!(FromHost::decode(&message.encode()).unwrap(), message);
        }
    }

    #[test]
    fn hostile_bytes_are_errors_never_panics() {
        // Every prefix of a real message, and junk, and lengths that lie.
        let message = FromHost::Described(Ok((
            PluginInfo {
                format: Format::Vst3,
                id: "a".into(),
                name: "b".into(),
                vendor: String::new(),
                version: String::new(),
                features: vec!["x".into()],
            },
            Vec::new(),
            vec![1.0],
            vec![String::new()],
            0,
        )))
        .encode();
        for len in 0..message.len() {
            assert!(FromHost::decode(&message[..len]).is_err());
        }
        let mut seed = 0x2545_f491_u32;
        for _ in 0..2000 {
            let bytes: Vec<u8> = (0..64)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed as u8
                })
                .collect();
            let _ = FromHost::decode(&bytes);
            let _ = ToHost::decode(&bytes);
        }
        assert!(FromHost::decode(&[1, 1, 255, 255, 255, 255]).is_err());
        // Samples that are not numbers arrive as silence.
        let nan = FromHost::Processed(Ok((vec![f32::NAN], vec![f32::INFINITY]))).encode();
        assert_eq!(
            FromHost::decode(&nan).unwrap(),
            FromHost::Processed(Ok((vec![0.0], vec![0.0])))
        );
    }

    #[test]
    fn frames_are_read_back_and_a_lying_length_is_refused() {
        let mut stream = Vec::new();
        write_frame(&mut stream, b"abc").unwrap();
        write_frame(&mut stream, b"").unwrap();
        let mut input = stream.as_slice();
        assert_eq!(read_frame(&mut input).unwrap(), Some(b"abc".to_vec()));
        assert_eq!(read_frame(&mut input).unwrap(), Some(Vec::new()));
        assert_eq!(read_frame(&mut input).unwrap(), None);
        let huge = u32::MAX.to_le_bytes();
        assert!(read_frame(&mut huge.as_slice()).is_err());
    }
}
