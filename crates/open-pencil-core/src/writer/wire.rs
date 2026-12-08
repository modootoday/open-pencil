//! Kiwi wire-format encoder used by the `.fig` writer.
//!
//! Mirrors the primitives understood by `open_pencil_fig::kiwi::Reader`.

/// Append-only Kiwi byte buffer.
#[derive(Debug, Default, Clone)]
pub(super) struct Wire {
    buf: Vec<u8>,
}

impl Wire {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub(super) fn bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub(super) fn byte(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub(super) fn bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    pub(super) fn varuint(&mut self, mut value: u32) {
        loop {
            let low = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                self.buf.push(low);
                break;
            }
            self.buf.push(low | 0x80);
        }
    }

    /// Zig-zag encoded signed integer.
    pub(super) fn varint(&mut self, value: i32) {
        let encoded = if value < 0 {
            !((value as u32) << 1)
        } else {
            (value as u32) << 1
        };
        self.varuint(encoded);
    }

    /// Kiwi float: a single zero byte for `0.0`, else the exponent-first 32-bit layout.
    pub(super) fn float(&mut self, value: f32) {
        if value == 0.0 {
            self.buf.push(0);
            return;
        }
        let rotated = value.to_bits().rotate_left(9).to_le_bytes();
        self.buf.extend_from_slice(&rotated);
    }

    /// NUL-terminated UTF-8 string; embedded NUL bytes are dropped.
    pub(super) fn string(&mut self, value: &str) {
        self.buf
            .extend(value.as_bytes().iter().copied().filter(|&b| b != 0));
        self.buf.push(0);
    }
}

#[cfg(test)]
mod tests {
    use open_pencil_fig::kiwi::Reader;

    use super::*;

    #[test]
    fn round_trips_through_upstream_reader() {
        let mut wire = Wire::new();
        wire.varuint(0);
        wire.varuint(150);
        wire.varuint(u32::MAX);
        wire.varint(0);
        wire.varint(-2);
        wire.varint(2);
        wire.varint(i32::MIN);
        wire.varint(i32::MAX);
        wire.float(0.0);
        wire.float(1.0);
        wire.float(-42.25);
        wire.string("a\0b");
        let bytes = wire.into_bytes();
        let mut reader = Reader::new(&bytes);
        assert_eq!(reader.varuint(), Ok(0));
        assert_eq!(reader.varuint(), Ok(150));
        assert_eq!(reader.varuint(), Ok(u32::MAX));
        assert_eq!(reader.varint(), Ok(0));
        assert_eq!(reader.varint(), Ok(-2));
        assert_eq!(reader.varint(), Ok(2));
        assert_eq!(reader.varint(), Ok(i32::MIN));
        assert_eq!(reader.varint(), Ok(i32::MAX));
        assert_eq!(reader.float(), Ok(0.0));
        assert_eq!(reader.float(), Ok(1.0));
        assert_eq!(reader.float(), Ok(-42.25));
        let span = reader.span();
        assert!(span.is_ok());
        if let Ok(span) = span {
            assert_eq!(&bytes[span.range()], b"ab");
        }
        assert_eq!(reader.position, bytes.len());
    }
}
