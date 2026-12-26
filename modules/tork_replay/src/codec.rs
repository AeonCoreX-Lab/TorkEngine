//! Small binary codec primitives shared by the replay format:
//! unsigned LEB128 varints, zigzag signed varints, fixed-point
//! quantisation, and CRC-32 (IEEE) integrity checks.
//!
//! Everything is bounds-checked: decoding truncated or corrupt input
//! returns `None`/an error, never panics — replay files are untrusted
//! input (downloaded, shared, possibly tampered with).

/// Append `value` as an unsigned LEB128 varint.
pub fn write_uvarint(out: &mut Vec<u8>, mut value: u64) {
    loop {
        let byte = (value & 0x7F) as u8;
        value >>= 7;
        if value == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// Append `value` as a zigzag-encoded signed varint (small magnitudes
/// of either sign stay short).
pub fn write_ivarint(out: &mut Vec<u8>, value: i64) {
    let zigzag = ((value << 1) ^ (value >> 63)) as u64;
    write_uvarint(out, zigzag);
}

/// Cursor reader over a byte slice.
#[derive(Clone, Copy, Debug)]
pub struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, pos: 0 }
    }

    pub fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn read_byte(&mut self) -> Option<u8> {
        let byte = *self.bytes.get(self.pos)?;
        self.pos += 1;
        Some(byte)
    }

    pub fn read_exact(&mut self, n: usize) -> Option<&'a [u8]> {
        let slice = self.bytes.get(self.pos..self.pos + n)?;
        self.pos += n;
        Some(slice)
    }

    /// Read an unsigned LEB128 varint. Rejects overlong encodings
    /// beyond 64 bits instead of silently wrapping.
    pub fn read_uvarint(&mut self) -> Option<u64> {
        let mut value: u64 = 0;
        for i in 0..10 {
            let byte = self.read_byte()?;
            let low = (byte & 0x7F) as u64;
            if i == 9 && low > 1 {
                return None; // would overflow u64
            }
            value |= low << (i * 7);
            if byte & 0x80 == 0 {
                return Some(value);
            }
        }
        None
    }

    pub fn read_ivarint(&mut self) -> Option<i64> {
        let zigzag = self.read_uvarint()?;
        Some(((zigzag >> 1) as i64) ^ -((zigzag & 1) as i64))
    }
}

/// Quantise a float to fixed-point integers: `round(value * scale)`.
/// Positions at scale 1000 give millimetre precision in a varint.
pub fn quantize(value: f32, scale: f32) -> i64 {
    (value * scale).round() as i64
}

pub fn dequantize(value: i64, scale: f32) -> f32 {
    value as f32 / scale
}

/// CRC-32 (IEEE 802.3, polynomial 0xEDB88320), bitwise implementation.
/// Replay files are small enough that a table is unnecessary; this
/// runs at load/save time, not per tick.
pub fn crc32(bytes: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in bytes {
        crc ^= byte as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uvarint_round_trip_edges() {
        for value in [0u64, 1, 127, 128, 300, 16_384, u32::MAX as u64, u64::MAX] {
            let mut buf = Vec::new();
            write_uvarint(&mut buf, value);
            let mut reader = Reader::new(&buf);
            assert_eq!(reader.read_uvarint(), Some(value));
            assert!(reader.is_empty());
        }
        // Small values stay one byte.
        let mut buf = Vec::new();
        write_uvarint(&mut buf, 127);
        assert_eq!(buf.len(), 1);
    }

    #[test]
    fn ivarint_round_trip_signs() {
        for value in [0i64, -1, 1, -64, 64, -123_456, 123_456, i64::MIN, i64::MAX] {
            let mut buf = Vec::new();
            write_ivarint(&mut buf, value);
            let mut reader = Reader::new(&buf);
            assert_eq!(reader.read_ivarint(), Some(value));
        }
    }

    #[test]
    fn reader_rejects_truncated_and_overlong() {
        let mut reader = Reader::new(&[0x80]); // continuation, then EOF
        assert_eq!(reader.read_uvarint(), None);
        let overlong = [0xFF; 11];
        let mut reader = Reader::new(&overlong);
        assert_eq!(reader.read_uvarint(), None);
        let mut reader = Reader::new(&[1, 2]);
        assert_eq!(reader.read_exact(3), None);
        assert_eq!(reader.read_exact(2), Some(&[1u8, 2][..]));
    }

    #[test]
    fn quantize_round_trip_within_step() {
        for value in [0.0f32, 1.234, -56.789, 1000.0] {
            let q = quantize(value, 1000.0);
            let back = dequantize(q, 1000.0);
            assert!((back - value).abs() <= 0.0005, "{value} -> {back}");
        }
    }

    #[test]
    fn crc32_known_vector_and_sensitivity() {
        // Standard check value for CRC-32/ISO-HDLC.
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
        assert_ne!(crc32(b"replay-a"), crc32(b"replay-b"));
    }
}
