/// Minimal pure-Rust writer for Kiwi binary primitives matching `open_pencil_fig::kiwi::Reader`.
#[derive(Debug, Default, Clone)]
pub(crate) struct KiwiWriter {
    buf: Vec<u8>,
}

impl KiwiWriter {
    #[must_use]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub(crate) fn into_bytes(self) -> Vec<u8> {
        self.buf
    }

    pub(crate) fn write_bytes(&mut self, bytes: &[u8]) {
        self.buf.extend_from_slice(bytes);
    }

    pub(crate) fn write_byte(&mut self, value: u8) {
        self.buf.push(value);
    }

    pub(crate) fn write_bool(&mut self, value: bool) {
        self.buf.push(u8::from(value));
    }

    pub(crate) fn write_varuint(&mut self, mut value: u32) {
        loop {
            let byte = (value & 0x7f) as u8;
            value >>= 7;
            if value == 0 {
                self.buf.push(byte);
                break;
            }
            self.buf.push(byte | 0x80);
        }
    }

    #[cfg(test)]
    fn write_varint(&mut self, value: i32) {
        let encoded = if value < 0 {
            (!((value as i64) << 1)) as u32
        } else {
            (value as u32) << 1
        };
        self.write_varuint(encoded);
    }

    /// Encodes `f32` using Kiwi's exponent-first representation.
    pub(crate) fn write_float(&mut self, value: f32) {
        if value == 0.0 {
            self.buf.push(0);
            return;
        }
        let rotated = value.to_bits().rotate_left(9).to_le_bytes();
        self.buf.extend_from_slice(&rotated);
    }

    /// Writes a NUL-terminated UTF-8 string (stripping embedded NUL bytes if any).
    pub(crate) fn write_string(&mut self, value: &str) {
        for &b in value.as_bytes() {
            if b != 0 {
                self.buf.push(b);
            }
        }
        self.buf.push(0);
    }

    #[cfg(test)]
    fn write_guid(&mut self, session_id: u32, local_id: u32) {
        self.write_varuint(session_id);
        self.write_varuint(local_id);
    }
}

#[cfg(test)]
mod tests {
    use open_pencil_fig::kiwi::Reader;

    use super::*;

    #[test]
    fn round_trips_kiwi_primitives_with_upstream_reader() {
        let mut writer = KiwiWriter::new();
        writer.write_bool(true);
        writer.write_bool(false);
        writer.write_varuint(0);
        writer.write_varuint(150);
        writer.write_varuint(u32::MAX);
        writer.write_varint(0);
        writer.write_varint(-2);
        writer.write_varint(2);
        writer.write_varint(-123_456);
        writer.write_float(0.0);
        writer.write_float(1.0);
        writer.write_float(0.5);
        writer.write_float(-42.25);
        writer.write_string("hello openpencil");
        writer.write_guid(12, 345);

        let bytes = writer.into_bytes();
        let mut reader = Reader::new(&bytes);

        assert_eq!(reader.bool(), Ok(true));
        assert_eq!(reader.bool(), Ok(false));
        assert_eq!(reader.varuint(), Ok(0));
        assert_eq!(reader.varuint(), Ok(150));
        assert_eq!(reader.varuint(), Ok(u32::MAX));
        assert_eq!(reader.varint(), Ok(0));
        assert_eq!(reader.varint(), Ok(-2));
        assert_eq!(reader.varint(), Ok(2));
        assert_eq!(reader.varint(), Ok(-123_456));
        assert_eq!(reader.float(), Ok(0.0));
        assert_eq!(reader.float(), Ok(1.0));
        assert_eq!(reader.float(), Ok(0.5));
        assert_eq!(reader.float(), Ok(-42.25));
        let span = reader.span().expect("string span");
        assert_eq!(&bytes[span.range()], b"hello openpencil");
        assert_eq!(reader.guid(), Ok((12u64 << 32) | 345u64));
        assert_eq!(reader.position, bytes.len());
    }
}
