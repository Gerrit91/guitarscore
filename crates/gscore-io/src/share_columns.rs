//! The columnar encoding of share format 2: any value serde can write, as one byte stream
//! per field of each type.
//!
//! Every value lands in the stream of the place it fills: a struct field in
//! `Type.field` (wherever the struct sits, so all notes' frets share one stream), a
//! sequence's length in `<place>#` and its items in `<place>[]`, an option's presence in
//! `<place>?`, a tuple's items in `<place>.0`, `<place>.1`, …, an enum's variant number
//! in the place itself and a variant's payload in `Enum::Variant`. Columns of like values
//! compress far better than interleaved records, and a field a song never uses writes only
//! zeros, so a stream of nothing but zero bytes is left out.
//!
//! That also keeps old links readable: a stream that is not in the payload reads as zeros
//! (0, false, "", an empty sequence, `None`, the first variant), so a field added to the
//! model later reads as its zero in a link made before it. The rules that follow: a field
//! is never renamed (a new name is a new stream), a field's zero is a sensible default, and
//! enum variants are only appended (a variant is stored as its number).
//!
//! Integers are LEB128 varints (signed ones zigzag-coded), floats their bits in little
//! endian, strings a length and UTF-8. A stream of integers that compresses smaller as
//! the differences between them (bar numbers: a run of ones) is written so.
//!
//! The body: which of the [`KNOWN_KEYS`] have a stream (the table's length then a bit
//! each), the names of streams outside the table (a count, then each name's length and
//! text), each stream's length times two plus 1 when it holds differences (known ones in
//! table order, then the others), then the streams' bytes in that order.

use std::collections::BTreeMap;
use std::fmt;

use serde::de::{self, DeserializeSeed, IntoDeserializer, Visitor};
use serde::ser::{self, Serialize};

use crate::share_keys::KNOWN_KEYS;

/// The most values one payload may decode to (each read, a missing stream's zeros
/// included): a link is input from a stranger, and a sequence whose items read only
/// missing streams would otherwise loop for as long as its length says. A long band
/// score of 25 000 notes reads 2.3 million; the cap also bounds the GPIF a decoded song
/// writes (about 7 bytes a value).
const MAX_VALUES: usize = 8 * 1024 * 1024;
/// The most streams one payload may name.
const MAX_STREAMS: usize = 64 * 1024;

/// Why a value could not be encoded or decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ColumnError(pub(crate) String);

impl fmt::Display for ColumnError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ColumnError {}

impl ser::Error for ColumnError {
    fn custom<T: fmt::Display>(message: T) -> Self {
        ColumnError(message.to_string())
    }
}

impl de::Error for ColumnError {
    fn custom<T: fmt::Display>(message: T) -> Self {
        ColumnError(message.to_string())
    }
}

type Result<T> = std::result::Result<T, ColumnError>;

/// `value` in the columnar encoding.
pub(crate) fn encode<T: Serialize + ?Sized>(value: &T) -> Result<Vec<u8>> {
    let mut writer = Writer {
        streams: BTreeMap::new(),
        key: String::new(),
    };
    value.serialize(&mut writer)?;
    let mut known = Vec::new();
    let mut others = Vec::new();
    for (key, stream) in writer.streams {
        if stream.bytes.iter().all(|byte| *byte == 0) {
            continue;
        }
        let (bytes, delta) = stream.smallest();
        match KNOWN_KEYS.iter().position(|known| *known == key) {
            Some(at) => known.push((at, bytes, delta)),
            None => others.push((key, bytes, delta)),
        }
    }
    known.sort_by_key(|(at, _, _)| *at);
    let mut out = Vec::new();
    push_varint(&mut out, KNOWN_KEYS.len() as u64);
    let mut bits = vec![0_u8; KNOWN_KEYS.len().div_ceil(8)];
    for (at, _, _) in &known {
        if let Some(byte) = bits.get_mut(at / 8) {
            *byte |= 1 << (at % 8);
        }
    }
    out.extend_from_slice(&bits);
    push_varint(&mut out, others.len() as u64);
    for (key, _, _) in &others {
        push_varint(&mut out, key.len() as u64);
        out.extend_from_slice(key.as_bytes());
    }
    let streams: Vec<(&[u8], bool)> = known
        .iter()
        .map(|(_, bytes, delta)| (bytes.as_slice(), *delta))
        .chain(
            others
                .iter()
                .map(|(_, bytes, delta)| (bytes.as_slice(), *delta)),
        )
        .collect();
    for (bytes, delta) in &streams {
        push_varint(&mut out, ((bytes.len() as u64) << 1) | u64::from(*delta));
    }
    for (bytes, _) in &streams {
        out.extend_from_slice(bytes);
    }
    Ok(out)
}

/// Every place `value` writes to, its zero streams included (for [`KNOWN_KEYS`]).
#[cfg(test)]
pub(crate) fn keys_of<T: Serialize + ?Sized>(value: &T) -> Result<Vec<String>> {
    let mut writer = Writer {
        streams: BTreeMap::new(),
        key: String::new(),
    };
    value.serialize(&mut writer)?;
    Ok(writer.streams.into_keys().collect())
}

/// The value `bytes` encode.
pub(crate) fn decode<T: de::DeserializeOwned>(bytes: &[u8]) -> Result<T> {
    let mut head = Cursor { bytes, at: 0 };
    let table = usize::try_from(head.varint()?).unwrap_or(usize::MAX);
    if table > MAX_STREAMS {
        return Err(ColumnError(format!(
            "{table} known streams; at most {MAX_STREAMS}"
        )));
    }
    let bits = head.take(table.div_ceil(8))?;
    let mut names = Vec::new();
    for at in 0..table {
        if bits
            .get(at / 8)
            .is_some_and(|byte| byte & (1 << (at % 8)) != 0)
        {
            let key = KNOWN_KEYS.get(at).ok_or_else(|| {
                ColumnError(format!(
                    "stream number {at} is not known here; the link is from a newer build"
                ))
            })?;
            names.push((*key).to_owned());
        }
    }
    let count = usize::try_from(head.varint()?).unwrap_or(usize::MAX);
    if count > MAX_STREAMS.saturating_sub(names.len()) {
        return Err(ColumnError(format!(
            "{count} more streams; at most {MAX_STREAMS}"
        )));
    }
    for _ in 0..count {
        let length = usize::try_from(head.varint()?).unwrap_or(usize::MAX);
        let key = head.take(length)?;
        names.push(
            std::str::from_utf8(key)
                .map_err(|_| ColumnError("a stream's name is not UTF-8".to_owned()))?
                .to_owned(),
        );
    }
    let mut keys = Vec::with_capacity(names.len());
    for key in names {
        let size = head.varint()?;
        let delta = size & 1 == 1;
        let size = usize::try_from(size >> 1).unwrap_or(usize::MAX);
        keys.push((key, size, delta));
    }
    let mut streams = BTreeMap::new();
    for (key, size, delta) in keys {
        let data = head.take(size)?;
        let source = Source {
            cursor: Cursor { bytes: data, at: 0 },
            delta,
            previous: 0,
        };
        if streams.insert(key, source).is_some() {
            return Err(ColumnError("a stream is named twice".to_owned()));
        }
    }
    if head.at != bytes.len() {
        return Err(ColumnError("bytes after the last stream".to_owned()));
    }
    let mut reader = Reader {
        streams,
        key: String::new(),
        values: 0,
    };
    let value = T::deserialize(&mut reader)?;
    // Every stream read to its end: a stream with bytes left is a payload this build
    // reads otherwise than its writer did.
    if let Some((key, _)) = reader
        .streams
        .iter()
        .find(|(_, source)| source.cursor.at != source.cursor.bytes.len())
    {
        return Err(ColumnError(format!("stream {key} has bytes left over")));
    }
    Ok(value)
}

fn push_varint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let low = (value & 0x7f) as u8;
        value >>= 7;
        if value == 0 {
            out.push(low);
            return;
        }
        out.push(low | 0x80);
    }
}

fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

fn unzigzag(value: u64) -> i64 {
    ((value >> 1) as i64) ^ ((value & 1) as i64).wrapping_neg()
}

/// A position in one stream's bytes.
struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Cursor<'a> {
    fn byte(&mut self) -> Result<u8> {
        let byte = self
            .bytes
            .get(self.at)
            .copied()
            .ok_or_else(|| ColumnError("a stream ends early".to_owned()))?;
        self.at = self.at.saturating_add(1);
        Ok(byte)
    }

    fn varint(&mut self) -> Result<u64> {
        let mut value = 0_u64;
        for shift in (0..64).step_by(7) {
            let byte = self.byte()?;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(ColumnError("a number is too long".to_owned()))
    }

    fn take(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .at
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or_else(|| ColumnError("a stream ends early".to_owned()))?;
        let taken = self.bytes.get(self.at..end).unwrap_or_default();
        self.at = end;
        Ok(taken)
    }
}

// ---------------------------------------------------------------------------------------
// Writing

struct Writer {
    streams: BTreeMap<String, Stream>,
    /// The place being written.
    key: String,
}

/// One place's bytes as written, and its integers when it holds nothing else.
#[derive(Default)]
struct Stream {
    bytes: Vec<u8>,
    integers: Integers,
}

/// The integers of a stream, as bit patterns, for writing it as differences instead.
#[derive(Default)]
enum Integers {
    #[default]
    None,
    Some(Vec<u64>),
    /// The stream also holds other values (text, flags, floats): no differences.
    Mixed,
}

impl Stream {
    /// The stream's bytes as written, or as the differences between its integers when
    /// those compress smaller (counting fields: bar numbers become runs of ones); `true`
    /// for differences.
    fn smallest(self) -> (Vec<u8>, bool) {
        let Integers::Some(values) = &self.integers else {
            return (self.bytes, false);
        };
        let mut delta = Vec::with_capacity(self.bytes.len());
        let mut previous = 0_u64;
        for value in values {
            push_varint(&mut delta, zigzag(value.wrapping_sub(previous) as i64));
            previous = *value;
        }
        if compressed_size(&delta) < compressed_size(&self.bytes) {
            (delta, true)
        } else {
            (self.bytes, false)
        }
    }
}

/// How small `bytes` compress, to choose a stream's form.
fn compressed_size(bytes: &[u8]) -> usize {
    use std::io::Write;
    let mut out = Vec::new();
    {
        let mut compressor = brotli::CompressorWriter::new(&mut out, 4096, 9, 22);
        if compressor.write_all(bytes).is_err() {
            return usize::MAX;
        }
    }
    out.len()
}

impl Writer {
    fn stream(&mut self) -> &mut Stream {
        if !self.streams.contains_key(&self.key) {
            self.streams.insert(self.key.clone(), Stream::default());
        }
        self.streams.entry(self.key.clone()).or_default()
    }

    /// Bytes that are not an integer (text, a flag, a float).
    fn raw(&mut self, bytes: &[u8]) {
        let stream = self.stream();
        stream.bytes.extend_from_slice(bytes);
        stream.integers = Integers::Mixed;
    }

    /// An integer: its varint (zigzag-coded when `signed`), and its bit pattern.
    fn integer(&mut self, bits: u64, signed: bool) {
        let stream = self.stream();
        let coded = if signed { zigzag(bits as i64) } else { bits };
        push_varint(&mut stream.bytes, coded);
        match &mut stream.integers {
            Integers::None => stream.integers = Integers::Some(vec![bits]),
            Integers::Some(values) => values.push(bits),
            Integers::Mixed => {}
        }
    }

    fn unsigned(&mut self, value: u64) {
        self.integer(value, false);
    }

    /// Runs `write` with the place extended by `suffix`, then puts the place back.
    fn under<T>(&mut self, suffix: &str, write: impl FnOnce(&mut Self) -> T) -> T {
        let length = self.key.len();
        self.key.push_str(suffix);
        let result = write(self);
        self.key.truncate(length);
        result
    }

    /// Runs `write` at the place `key`, then puts the place back.
    fn at<T>(&mut self, key: String, write: impl FnOnce(&mut Self) -> T) -> T {
        let saved = std::mem::replace(&mut self.key, key);
        let result = write(self);
        self.key = saved;
        result
    }
}

impl<'a> ser::Serializer for &'a mut Writer {
    type Ok = ();
    type Error = ColumnError;
    type SerializeSeq = SeqWriter<'a>;
    type SerializeTuple = TupleWriter<'a>;
    type SerializeTupleStruct = TupleWriter<'a>;
    type SerializeTupleVariant = TupleWriter<'a>;
    type SerializeMap = MapWriter<'a>;
    type SerializeStruct = StructWriter<'a>;
    type SerializeStructVariant = StructWriter<'a>;

    fn serialize_bool(self, value: bool) -> Result<()> {
        self.raw(&[u8::from(value)]);
        Ok(())
    }
    fn serialize_i8(self, value: i8) -> Result<()> {
        self.serialize_i64(i64::from(value))
    }
    fn serialize_i16(self, value: i16) -> Result<()> {
        self.serialize_i64(i64::from(value))
    }
    fn serialize_i32(self, value: i32) -> Result<()> {
        self.serialize_i64(i64::from(value))
    }
    fn serialize_i64(self, value: i64) -> Result<()> {
        self.integer(value as u64, true);
        Ok(())
    }
    fn serialize_u8(self, value: u8) -> Result<()> {
        self.unsigned(u64::from(value));
        Ok(())
    }
    fn serialize_u16(self, value: u16) -> Result<()> {
        self.unsigned(u64::from(value));
        Ok(())
    }
    fn serialize_u32(self, value: u32) -> Result<()> {
        self.unsigned(u64::from(value));
        Ok(())
    }
    fn serialize_u64(self, value: u64) -> Result<()> {
        self.unsigned(value);
        Ok(())
    }
    fn serialize_f32(self, value: f32) -> Result<()> {
        self.raw(&value.to_bits().to_le_bytes());
        Ok(())
    }
    fn serialize_f64(self, value: f64) -> Result<()> {
        self.raw(&value.to_bits().to_le_bytes());
        Ok(())
    }
    fn serialize_char(self, value: char) -> Result<()> {
        self.unsigned(u64::from(u32::from(value)));
        Ok(())
    }
    fn serialize_str(self, value: &str) -> Result<()> {
        self.serialize_bytes(value.as_bytes())
    }
    fn serialize_bytes(self, value: &[u8]) -> Result<()> {
        let mut bytes = Vec::with_capacity(value.len().saturating_add(2));
        push_varint(&mut bytes, value.len() as u64);
        bytes.extend_from_slice(value);
        self.raw(&bytes);
        Ok(())
    }
    fn serialize_none(self) -> Result<()> {
        self.under("?", |writer| writer.raw(&[0]));
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<()> {
        self.under("?", |writer| writer.raw(&[1]));
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<()> {
        Ok(())
    }
    fn serialize_unit_struct(self, _name: &'static str) -> Result<()> {
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _name: &'static str,
        index: u32,
        _variant: &'static str,
    ) -> Result<()> {
        self.unsigned(u64::from(index));
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &T,
    ) -> Result<()> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
        value: &T,
    ) -> Result<()> {
        self.unsigned(u64::from(index));
        self.at(format!("{name}::{variant}"), |writer| {
            value.serialize(writer)
        })
    }
    fn serialize_seq(self, length: Option<usize>) -> Result<SeqWriter<'a>> {
        let length =
            length.ok_or_else(|| ColumnError("a sequence of unknown length".to_owned()))?;
        self.under("#", |writer| writer.unsigned(length as u64));
        Ok(SeqWriter { writer: self })
    }
    fn serialize_tuple(self, _length: usize) -> Result<TupleWriter<'a>> {
        Ok(TupleWriter {
            base: self.key.clone(),
            writer: self,
            index: 0,
        })
    }
    fn serialize_tuple_struct(self, _name: &'static str, length: usize) -> Result<TupleWriter<'a>> {
        self.serialize_tuple(length)
    }
    fn serialize_tuple_variant(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
        _length: usize,
    ) -> Result<TupleWriter<'a>> {
        self.unsigned(u64::from(index));
        Ok(TupleWriter {
            base: format!("{name}::{variant}"),
            writer: self,
            index: 0,
        })
    }
    fn serialize_map(self, length: Option<usize>) -> Result<MapWriter<'a>> {
        let length = length.ok_or_else(|| ColumnError("a map of unknown length".to_owned()))?;
        self.under("#", |writer| writer.unsigned(length as u64));
        Ok(MapWriter { writer: self })
    }
    fn serialize_struct(self, name: &'static str, _length: usize) -> Result<StructWriter<'a>> {
        Ok(StructWriter {
            base: name.to_owned(),
            writer: self,
        })
    }
    fn serialize_struct_variant(
        self,
        name: &'static str,
        index: u32,
        variant: &'static str,
        _length: usize,
    ) -> Result<StructWriter<'a>> {
        self.unsigned(u64::from(index));
        Ok(StructWriter {
            base: format!("{name}::{variant}"),
            writer: self,
        })
    }
}

struct SeqWriter<'a> {
    writer: &'a mut Writer,
}

impl ser::SerializeSeq for SeqWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.writer.under("[]", |writer| value.serialize(writer))
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

struct TupleWriter<'a> {
    writer: &'a mut Writer,
    base: String,
    index: usize,
}

impl TupleWriter<'_> {
    fn element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        let key = format!("{}.{}", self.base, self.index);
        self.index = self.index.saturating_add(1);
        self.writer.at(key, |writer| value.serialize(writer))
    }
}

impl ser::SerializeTuple for TupleWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

impl ser::SerializeTupleStruct for TupleWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

impl ser::SerializeTupleVariant for TupleWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.element(value)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

struct MapWriter<'a> {
    writer: &'a mut Writer,
}

impl ser::SerializeMap for MapWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<()> {
        self.writer.under("{k}", |writer| key.serialize(writer))
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<()> {
        self.writer.under("{v}", |writer| value.serialize(writer))
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

struct StructWriter<'a> {
    writer: &'a mut Writer,
    base: String,
}

impl StructWriter<'_> {
    fn field<T: Serialize + ?Sized>(&mut self, name: &'static str, value: &T) -> Result<()> {
        let key = format!("{}.{name}", self.base);
        self.writer.at(key, |writer| value.serialize(writer))
    }
}

impl ser::SerializeStruct for StructWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<()> {
        self.field(name, value)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

impl ser::SerializeStructVariant for StructWriter<'_> {
    type Ok = ();
    type Error = ColumnError;
    fn serialize_field<T: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &T,
    ) -> Result<()> {
        self.field(name, value)
    }
    fn end(self) -> Result<()> {
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------
// Reading

/// One stream being read: its bytes, whether it holds differences, and the last integer.
struct Source<'a> {
    cursor: Cursor<'a>,
    delta: bool,
    previous: u64,
}

struct Reader<'a> {
    streams: BTreeMap<String, Source<'a>>,
    /// The place being read.
    key: String,
    /// Values read so far, against [`MAX_VALUES`].
    values: usize,
}

impl<'a> Reader<'a> {
    fn count(&mut self) -> Result<()> {
        self.values = self.values.saturating_add(1);
        if self.values > MAX_VALUES {
            return Err(ColumnError("the link holds too many values".to_owned()));
        }
        Ok(())
    }

    /// The next byte of the place's stream; 0 when the payload has no such stream.
    fn byte(&mut self) -> Result<u8> {
        self.count()?;
        match self.streams.get_mut(&self.key) {
            Some(source) => source.cursor.byte(),
            None => Ok(0),
        }
    }

    /// The next integer's bit pattern (`signed`: zigzag-coded), from a difference when the
    /// stream holds differences; 0 when the payload has no such stream.
    fn integer(&mut self, signed: bool) -> Result<u64> {
        self.count()?;
        let Some(source) = self.streams.get_mut(&self.key) else {
            return Ok(0);
        };
        let coded = source.cursor.varint()?;
        if source.delta {
            source.previous = source.previous.wrapping_add(unzigzag(coded) as u64);
            Ok(source.previous)
        } else if signed {
            Ok(unzigzag(coded) as u64)
        } else {
            Ok(coded)
        }
    }

    fn unsigned(&mut self) -> Result<u64> {
        self.integer(false)
    }

    fn signed(&mut self) -> Result<i64> {
        self.integer(true).map(|bits| bits as i64)
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N]> {
        self.count()?;
        let mut out = [0_u8; N];
        if let Some(source) = self.streams.get_mut(&self.key) {
            out.copy_from_slice(source.cursor.take(N)?);
        }
        Ok(out)
    }

    fn bytes(&mut self) -> Result<Vec<u8>> {
        self.count()?;
        match self.streams.get_mut(&self.key) {
            Some(source) => {
                let length = usize::try_from(source.cursor.varint()?).unwrap_or(usize::MAX);
                Ok(source.cursor.take(length)?.to_vec())
            }
            None => Ok(Vec::new()),
        }
    }

    /// A sequence's length, which the items still to read must be able to hold.
    fn length(&mut self) -> Result<usize> {
        let length = usize::try_from(self.unsigned()?).unwrap_or(usize::MAX);
        if length > MAX_VALUES.saturating_sub(self.values) {
            return Err(ColumnError(format!("a sequence of {length} items")));
        }
        Ok(length)
    }

    fn under<T>(&mut self, suffix: &str, read: impl FnOnce(&mut Self) -> T) -> T {
        let length = self.key.len();
        self.key.push_str(suffix);
        let result = read(self);
        self.key.truncate(length);
        result
    }

    fn at<T>(&mut self, key: String, read: impl FnOnce(&mut Self) -> T) -> T {
        let saved = std::mem::replace(&mut self.key, key);
        let result = read(self);
        self.key = saved;
        result
    }

    fn narrow<T: TryFrom<i64>>(value: i64) -> Result<T> {
        T::try_from(value).map_err(|_| ColumnError(format!("{value} is out of range")))
    }

    fn narrow_unsigned<T: TryFrom<u64>>(value: u64) -> Result<T> {
        T::try_from(value).map_err(|_| ColumnError(format!("{value} is out of range")))
    }
}

impl<'de> de::Deserializer<'de> for &mut Reader<'_> {
    type Error = ColumnError;

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value> {
        Err(ColumnError(
            "the share format needs the value's type".to_owned(),
        ))
    }
    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        match self.byte()? {
            0 => visitor.visit_bool(false),
            1 => visitor.visit_bool(true),
            other => Err(ColumnError(format!("{other} is not a yes or no"))),
        }
    }
    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = self.signed()?;
        visitor.visit_i8(Reader::narrow(value)?)
    }
    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = self.signed()?;
        visitor.visit_i16(Reader::narrow(value)?)
    }
    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = self.signed()?;
        visitor.visit_i32(Reader::narrow(value)?)
    }
    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_i64(self.signed()?)
    }
    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = self.unsigned()?;
        visitor.visit_u8(Reader::narrow_unsigned(value)?)
    }
    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = self.unsigned()?;
        visitor.visit_u16(Reader::narrow_unsigned(value)?)
    }
    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = self.unsigned()?;
        visitor.visit_u32(Reader::narrow_unsigned(value)?)
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_u64(self.unsigned()?)
    }
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_f32(f32::from_bits(u32::from_le_bytes(self.fixed::<4>()?)))
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_f64(f64::from_bits(u64::from_le_bytes(self.fixed::<8>()?)))
    }
    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let value = Reader::narrow_unsigned::<u32>(self.unsigned()?)?;
        let character =
            char::from_u32(value).ok_or_else(|| ColumnError(format!("{value} is no character")))?;
        visitor.visit_char(character)
    }
    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        self.deserialize_string(visitor)
    }
    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let bytes = self.bytes()?;
        let text =
            String::from_utf8(bytes).map_err(|_| ColumnError("text is not UTF-8".to_owned()))?;
        visitor.visit_string(text)
    }
    fn deserialize_bytes<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        self.deserialize_byte_buf(visitor)
    }
    fn deserialize_byte_buf<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_byte_buf(self.bytes()?)
    }
    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        match self.under("?", Reader::byte)? {
            0 => visitor.visit_none(),
            1 => visitor.visit_some(self),
            other => Err(ColumnError(format!("{other} is not a presence flag"))),
        }
    }
    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        visitor.visit_unit()
    }
    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value> {
        visitor.visit_unit()
    }
    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        visitor: V,
    ) -> Result<V::Value> {
        visitor.visit_newtype_struct(self)
    }
    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let length = self.under("#", Reader::length)?;
        visitor.visit_seq(SeqReader {
            reader: self,
            left: length,
        })
    }
    fn deserialize_tuple<V: Visitor<'de>>(self, length: usize, visitor: V) -> Result<V::Value> {
        let base = self.key.clone();
        visitor.visit_seq(TupleReader {
            reader: self,
            base,
            index: 0,
            length,
        })
    }
    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        length: usize,
        visitor: V,
    ) -> Result<V::Value> {
        self.deserialize_tuple(length, visitor)
    }
    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value> {
        let length = self.under("#", Reader::length)?;
        visitor.visit_map(MapReader {
            reader: self,
            left: length,
        })
    }
    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value> {
        visitor.visit_seq(StructReader {
            reader: self,
            base: name.to_owned(),
            fields,
            index: 0,
        })
    }
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value> {
        let index = Reader::narrow_unsigned::<u32>(self.unsigned()?)?;
        let variant = usize::try_from(index)
            .ok()
            .and_then(|at| variants.get(at))
            .copied()
            .ok_or_else(|| ColumnError(format!("{name} has no variant {index}")))?;
        visitor.visit_enum(EnumReader {
            reader: self,
            base: format!("{name}::{variant}"),
            index,
        })
    }
    fn deserialize_identifier<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value> {
        Err(ColumnError(
            "the share format has no field names".to_owned(),
        ))
    }
    fn deserialize_ignored_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value> {
        Err(ColumnError(
            "the share format cannot skip a value".to_owned(),
        ))
    }
}

struct SeqReader<'r, 'a> {
    reader: &'r mut Reader<'a>,
    left: usize,
}

impl<'de> de::SeqAccess<'de> for SeqReader<'_, '_> {
    type Error = ColumnError;
    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left = self.left.saturating_sub(1);
        self.reader
            .under("[]", |reader| seed.deserialize(&mut *reader))
            .map(Some)
    }
    fn size_hint(&self) -> Option<usize> {
        // Never more than a small preallocation: the length came from the link.
        Some(self.left.min(4096))
    }
}

struct TupleReader<'r, 'a> {
    reader: &'r mut Reader<'a>,
    base: String,
    index: usize,
    length: usize,
}

impl<'de> de::SeqAccess<'de> for TupleReader<'_, '_> {
    type Error = ColumnError;
    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>> {
        if self.index >= self.length {
            return Ok(None);
        }
        let key = format!("{}.{}", self.base, self.index);
        self.index = self.index.saturating_add(1);
        self.reader
            .at(key, |reader| seed.deserialize(&mut *reader))
            .map(Some)
    }
}

struct MapReader<'r, 'a> {
    reader: &'r mut Reader<'a>,
    left: usize,
}

impl<'de> de::MapAccess<'de> for MapReader<'_, '_> {
    type Error = ColumnError;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>> {
        if self.left == 0 {
            return Ok(None);
        }
        self.left = self.left.saturating_sub(1);
        self.reader
            .under("{k}", |reader| seed.deserialize(&mut *reader))
            .map(Some)
    }
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value> {
        self.reader
            .under("{v}", |reader| seed.deserialize(&mut *reader))
    }
}

struct StructReader<'r, 'a> {
    reader: &'r mut Reader<'a>,
    base: String,
    fields: &'static [&'static str],
    index: usize,
}

impl<'de> de::SeqAccess<'de> for StructReader<'_, '_> {
    type Error = ColumnError;
    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>> {
        let Some(field) = self.fields.get(self.index) else {
            return Ok(None);
        };
        let key = format!("{}.{field}", self.base);
        self.index = self.index.saturating_add(1);
        self.reader
            .at(key, |reader| seed.deserialize(&mut *reader))
            .map(Some)
    }
}

struct EnumReader<'r, 'a> {
    reader: &'r mut Reader<'a>,
    base: String,
    index: u32,
}

impl<'de> de::EnumAccess<'de> for EnumReader<'_, '_> {
    type Error = ColumnError;
    type Variant = Self;
    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, Self)> {
        let index: de::value::U32Deserializer<ColumnError> = self.index.into_deserializer();
        let value = seed.deserialize(index)?;
        Ok((value, self))
    }
}

impl<'de> de::VariantAccess<'de> for EnumReader<'_, '_> {
    type Error = ColumnError;
    fn unit_variant(self) -> Result<()> {
        Ok(())
    }
    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value> {
        let base = self.base;
        self.reader
            .at(base, |reader| seed.deserialize(&mut *reader))
    }
    fn tuple_variant<V: Visitor<'de>>(self, length: usize, visitor: V) -> Result<V::Value> {
        visitor.visit_seq(TupleReader {
            reader: self.reader,
            base: self.base,
            index: 0,
            length,
        })
    }
    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value> {
        visitor.visit_seq(StructReader {
            reader: self.reader,
            base: self.base,
            fields,
            index: 0,
        })
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    enum Kind {
        Plain,
        Bent(i16),
        Slid { from: u8, to: u8 },
        Pair(u8, bool),
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Item {
        fret: i8,
        name: String,
        kind: Kind,
        weight: f32,
        bits: (u16, i64),
        mark: Option<char>,
        all: Vec<Option<u32>>,
    }

    #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
    struct Whole {
        items: Vec<Item>,
        nested: Vec<Vec<u8>>,
        array: [u8; 3],
        flag: bool,
    }

    fn sample() -> Whole {
        Whole {
            items: vec![
                Item {
                    fret: -3,
                    name: "Ä string".to_owned(),
                    kind: Kind::Plain,
                    weight: 0.5,
                    bits: (7, -9_000_000_000),
                    mark: Some('♪'),
                    all: vec![None, Some(0), Some(300)],
                },
                Item {
                    fret: 12,
                    name: String::new(),
                    kind: Kind::Slid { from: 3, to: 5 },
                    weight: -0.0,
                    bits: (0, 0),
                    mark: None,
                    all: Vec::new(),
                },
                Item {
                    fret: 0,
                    name: "x".to_owned(),
                    kind: Kind::Bent(-100),
                    weight: 1.0,
                    bits: (u16::MAX, i64::MIN),
                    mark: None,
                    all: vec![Some(u32::MAX)],
                },
                Item {
                    fret: 1,
                    name: "y".to_owned(),
                    kind: Kind::Pair(9, true),
                    weight: f32::MAX,
                    bits: (1, i64::MAX),
                    mark: Some('a'),
                    all: vec![None],
                },
            ],
            nested: vec![vec![1, 2], Vec::new(), vec![0]],
            array: [0, 255, 7],
            flag: true,
        }
    }

    #[test]
    fn every_kind_of_value_round_trips() {
        let whole = sample();
        let bytes = encode(&whole).unwrap();
        assert_eq!(decode::<Whole>(&bytes).unwrap(), whole);
    }

    #[test]
    fn a_stream_of_only_zeros_is_left_out_and_reads_as_zeros() {
        let mut whole = sample();
        for item in &mut whole.items {
            item.fret = 0;
        }
        let bytes = encode(&whole).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(
            !text.contains("Item.fret"),
            "no stream for an all-zero field"
        );
        assert!(text.contains("Item.name"));
        assert_eq!(decode::<Whole>(&bytes).unwrap(), whole);
    }

    /// A field added later reads as its zero in a payload written before it.
    #[test]
    fn a_field_added_later_reads_as_its_zero() {
        /// The type as an older build wrote it.
        #[derive(Serialize)]
        #[serde(rename = "Note")]
        struct Older {
            fret: i8,
        }
        /// The same type with fields added since.
        #[derive(Debug, PartialEq, Deserialize)]
        struct Note {
            fret: i8,
            added: Option<String>,
            more: Vec<u8>,
            flag: bool,
        }
        let bytes = encode(&Older { fret: 5 }).unwrap();
        assert_eq!(
            decode::<Note>(&bytes).unwrap(),
            Note {
                fret: 5,
                added: None,
                more: Vec::new(),
                flag: false,
            }
        );
    }

    #[test]
    fn a_damaged_or_hostile_payload_is_refused_not_a_panic() {
        let bytes = encode(&sample()).unwrap();
        for cut in 0..bytes.len() {
            let _ = decode::<Whole>(bytes.get(..cut).unwrap());
        }
        for at in 0..bytes.len() {
            let mut damaged = bytes.clone();
            if let Some(byte) = damaged.get_mut(at) {
                *byte ^= 0x5a;
            }
            let _ = decode::<Whole>(&damaged);
        }
        // A sequence claiming billions of items whose streams are all missing.
        let mut out = Vec::new();
        push_varint(&mut out, 0); // no known streams
        push_varint(&mut out, 1);
        let key = b"Whole.items#";
        push_varint(&mut out, key.len() as u64);
        out.extend_from_slice(key);
        let mut length = Vec::new();
        push_varint(&mut length, 1 << 40);
        push_varint(&mut out, (length.len() as u64) << 1);
        out.extend_from_slice(&length);
        let error = decode::<Whole>(&out).unwrap_err();
        assert!(error.to_string().contains("items"), "{error}");
        // A link from a newer build, naming a known stream past this build's table.
        let mut newer = Vec::new();
        push_varint(&mut newer, (KNOWN_KEYS.len() + 8) as u64);
        // The first number past this build's table (bits are read low bit first), whatever
        // the table's length.
        let mut bits = vec![0_u8; (KNOWN_KEYS.len() + 8).div_ceil(8)];
        let past = KNOWN_KEYS.len();
        if let Some(byte) = bits.get_mut(past / 8) {
            *byte = 1 << (past % 8);
        }
        newer.extend_from_slice(&bits);
        push_varint(&mut newer, 0);
        push_varint(&mut newer, 2);
        newer.push(1);
        let error = decode::<Whole>(&newer).unwrap_err();
        assert!(error.to_string().contains("newer build"), "{error}");
    }
}
