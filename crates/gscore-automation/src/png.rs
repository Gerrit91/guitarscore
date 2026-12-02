//! PNG encoding for screenshots, without an image crate.
//!
//! The renderer hands the control channel a `ColorImage`; this writes it as a PNG with an
//! 8-bit RGBA colour type, one `IDAT` chunk compressed as a zlib stream of stored (not
//! deflated) blocks. Stored blocks are larger on disk than deflate would be, but a text
//! interface's screenshot is mostly flat colour and compresses well anyway; more
//! importantly, the encoder is short, deterministic, allocation-bounded and has no
//! dependency or unsafe code to review. The PNG is valid RGB or RGBA, which every viewer
//! and every vision model accepts.

/// The bytes and pixel size of an encoded PNG.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Png {
    /// The PNG file's bytes.
    pub bytes: Vec<u8>,
    /// The picture's width in pixels.
    pub width: u32,
    /// The picture's height in pixels.
    pub height: u32,
}

/// Encodes `rgba` (row by row, top to bottom, four bytes per pixel) as a PNG.
///
/// Fails without allocating for a picture that is empty, has a size that does not match
/// the bytes, or is larger than a PNG's maximum dimensions.
pub fn encode_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<Png, String> {
    if width == 0 || height == 0 {
        return Err("the screenshot is empty".to_owned());
    }
    let width32 = u32::try_from(width).map_err(|_| "the screenshot is too wide".to_owned())?;
    let height32 = u32::try_from(height).map_err(|_| "the screenshot is too tall".to_owned())?;
    let stride = width
        .checked_mul(4)
        .ok_or_else(|| "the screenshot is too wide".to_owned())?;
    let expected = stride
        .checked_mul(height)
        .ok_or_else(|| "the screenshot is too large".to_owned())?;
    if rgba.len() != expected {
        return Err(format!(
            "the screenshot has {} bytes, but {width}x{height} needs {expected}",
            rgba.len()
        ));
    }

    // The raw image as PNG wants it: every row prefixed with filter type 0 (none).
    let mut raw = Vec::with_capacity(expected.saturating_add(height));
    for row in rgba.chunks_exact(stride) {
        raw.push(0);
        raw.extend_from_slice(row);
    }

    let mut bytes = Vec::with_capacity(raw.len().saturating_add(1024));
    bytes.extend_from_slice(&[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);

    let mut header = [0_u8; 13];
    header
        .get_mut(0..4)
        .ok_or_else(|| "the PNG header is too short".to_owned())?
        .copy_from_slice(&width32.to_be_bytes());
    header
        .get_mut(4..8)
        .ok_or_else(|| "the PNG header is too short".to_owned())?
        .copy_from_slice(&height32.to_be_bytes());
    // Bit depth 8, colour type 6 (RGBA), compression 0, filter 0, interlace 0.
    if let Some(tail) = header.get_mut(8..13) {
        tail.copy_from_slice(&[8, 6, 0, 0, 0]);
    }
    push_chunk(&mut bytes, b"IHDR", &header)?;

    let mut zlib = Vec::with_capacity(raw.len().saturating_add(16));
    // zlib header: deflate, 32K window, no dictionary, fastest compression level.
    zlib.extend_from_slice(&[0x78, 0x01]);
    let mut chunks = raw.chunks(0xffff).peekable();
    if chunks.peek().is_none() {
        // An empty payload cannot happen (width and height are positive), but a stream
        // still needs one final block.
        push_stored_block(&mut zlib, &[], true);
    }
    while let Some(chunk) = chunks.next() {
        push_stored_block(&mut zlib, chunk, chunks.peek().is_none());
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());
    push_chunk(&mut bytes, b"IDAT", &zlib)?;
    push_chunk(&mut bytes, b"IEND", &[])?;

    Ok(Png {
        bytes,
        width: width32,
        height: height32,
    })
}

/// One deflate stored block.
fn push_stored_block(out: &mut Vec<u8>, data: &[u8], last: bool) {
    out.push(u8::from(last));
    let len = u16::try_from(data.len()).unwrap_or(u16::MAX);
    let nlen = !len;
    out.extend_from_slice(&len.to_le_bytes());
    out.extend_from_slice(&nlen.to_le_bytes());
    out.extend_from_slice(data);
}

/// A PNG chunk: length, type, data and the CRC of type and data.
fn push_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) -> Result<(), String> {
    let length = u32::try_from(data.len()).map_err(|_| "a PNG chunk is too large".to_owned())?;
    out.extend_from_slice(&length.to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut crc = Crc32::new();
    crc.update(kind);
    crc.update(data);
    out.extend_from_slice(&crc.finish().to_be_bytes());
    Ok(())
}

/// Standard base64 with padding, for putting PNG bytes in a JSON reply.
pub fn encode_base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3).saturating_mul(4));
    for chunk in data.chunks(3) {
        let first = u32::from(chunk.first().copied().unwrap_or(0));
        let second = u32::from(chunk.get(1).copied().unwrap_or(0));
        let third = u32::from(chunk.get(2).copied().unwrap_or(0));
        let bits = first
            .wrapping_shl(16)
            .wrapping_add(second.wrapping_shl(8))
            .wrapping_add(third);
        for index in 0..4_usize {
            let shift = 18_u32.saturating_sub(u32::try_from(index.saturating_mul(6)).unwrap_or(18));
            let six = (bits >> shift) & 63;
            let character = if index > chunk.len() {
                '='
            } else {
                ALPHABET
                    .get(six as usize)
                    .map_or('=', |byte| char::from(*byte))
            };
            out.push(character);
        }
    }
    out
}

/// A small CRC-32 (the PNG polynomial), bit by bit; a screenshot has a few megabytes at
/// most, so no table is needed to keep the copy short.
struct Crc32(u32);

impl Crc32 {
    const fn new() -> Self {
        Crc32(0xffff_ffff)
    }

    fn update(&mut self, data: &[u8]) {
        for &byte in data {
            self.0 ^= u32::from(byte);
            for _ in 0..8 {
                let mask = 0_u32.wrapping_sub(self.0 & 1);
                self.0 = (self.0 >> 1) ^ (0xedb8_8320 & mask);
            }
        }
    }

    const fn finish(self) -> u32 {
        self.0 ^ 0xffff_ffff
    }
}

/// The zlib checksum of `data`.
fn adler32(data: &[u8]) -> u32 {
    const MOD: u32 = 65_521;
    let mut a = 1_u32;
    let mut b = 0_u32;
    for &byte in data {
        a = (a.wrapping_add(u32::from(byte))) % MOD;
        b = (b.wrapping_add(a)) % MOD;
    }
    b.wrapping_shl(16) | a
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::arithmetic_side_effects
    )]

    use super::*;

    /// The chunks of a PNG, in order: their type and data.
    fn chunks(bytes: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
        assert_eq!(
            &bytes[0..8],
            &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]
        );
        let mut at = 8;
        let mut found = Vec::new();
        while at < bytes.len() {
            let length = u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
            let kind: [u8; 4] = bytes[at + 4..at + 8].try_into().unwrap();
            let data = bytes[at + 8..at + 8 + length].to_vec();
            let mut crc = Crc32::new();
            crc.update(&kind);
            crc.update(&data);
            let stored =
                u32::from_be_bytes(bytes[at + 8 + length..at + 12 + length].try_into().unwrap());
            assert_eq!(stored, crc.finish(), "the {kind:?} chunk's CRC");
            found.push((kind, data));
            at += 12 + length;
        }
        found
    }

    /// The stored deflate blocks of a zlib stream, joined.
    fn inflate_stored(zlib: &[u8]) -> Vec<u8> {
        assert_eq!(&zlib[0..2], &[0x78, 0x01]);
        let mut at = 2;
        let mut out = Vec::new();
        loop {
            let header = zlib[at];
            at += 1;
            assert_eq!(header & 0b110, 0, "a stored block");
            let len = u16::from_le_bytes([zlib[at], zlib[at + 1]]);
            at += 2;
            let nlen = u16::from_le_bytes([zlib[at], zlib[at + 1]]);
            at += 2;
            assert_eq!(nlen, !len);
            let len = len as usize;
            out.extend_from_slice(&zlib[at..at + len]);
            at += len;
            if header & 1 == 1 {
                break;
            }
        }
        let checksum = u32::from_be_bytes(zlib[at..at + 4].try_into().unwrap());
        assert_eq!(checksum, adler32(&out));
        out
    }

    #[test]
    fn a_two_by_two_picture_round_trips_through_the_chunks() {
        // Red, green / blue, white.
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let png = encode_rgba(2, 2, &rgba).unwrap();
        assert_eq!((png.width, png.height), (2, 2));
        let chunks = chunks(&png.bytes);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[0].0, *b"IHDR");
        assert_eq!(&chunks[0].1[0..8], &[0, 0, 0, 2, 0, 0, 0, 2]);
        assert_eq!(&chunks[0].1[8..13], &[8, 6, 0, 0, 0]);
        assert_eq!(chunks[1].0, *b"IDAT");
        assert_eq!(chunks[2].0, *b"IEND");

        let raw = inflate_stored(&chunks[1].1);
        assert_eq!(raw.len(), 2 * (1 + 8));
        assert_eq!(&raw[0..9], &[0, 255, 0, 0, 255, 0, 255, 0, 255]);
        assert_eq!(&raw[9..18], &[0, 0, 0, 255, 255, 255, 255, 255, 255]);
    }

    #[test]
    fn a_large_picture_is_split_into_stored_blocks() {
        // Wider than one 65535-byte block.
        let width = 200;
        let height = 100;
        let rgba = vec![7_u8; width * height * 4];
        let png = encode_rgba(width, height, &rgba).unwrap();
        let chunks = chunks(&png.bytes);
        let raw = inflate_stored(&chunks[1].1);
        assert_eq!(raw.len(), height * (1 + width * 4));
        assert_eq!(raw[0], 0);
        assert_eq!(&raw[1..5], &[7, 7, 7, 7]);
    }

    #[test]
    fn a_mismatched_size_is_refused_without_panicking() {
        assert!(encode_rgba(0, 1, &[]).is_err());
        assert!(encode_rgba(1, 1, &[]).is_err());
        assert!(encode_rgba(1, 1, &[0, 0, 0]).is_err());
        let png = encode_rgba(1, 1, &[1, 2, 3, 4]).unwrap();
        assert_eq!(png.bytes.len(), png.bytes.len());
    }

    #[test]
    fn the_checksums_match_their_reference_values() {
        let mut crc = Crc32::new();
        crc.update(b"123456789");
        assert_eq!(crc.finish(), 0xcbf4_3926);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        assert_eq!(adler32(&[]), 1);
    }

    #[test]
    fn base64_matches_known_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
