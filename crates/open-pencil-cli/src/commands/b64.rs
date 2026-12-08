use crate::CliError;

/// Decodes standard-alphabet base64 (with or without `=` padding), ignoring ASCII whitespace.
pub(crate) fn decode(input: &str) -> Result<Vec<u8>, CliError> {
    let mut out = Vec::with_capacity(input.len() / 4 * 3 + 3);
    let mut acc: u32 = 0;
    let mut bits: u32 = 0;
    let mut padding = 0_usize;

    for byte in input.bytes() {
        if byte.is_ascii_whitespace() {
            continue;
        }
        if byte == b'=' {
            padding += 1;
            continue;
        }
        if padding > 0 {
            return Err(invalid("data after padding"));
        }
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err(invalid("unexpected character")),
        };
        acc = (acc << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(u8::try_from((acc >> bits) & 0xFF).unwrap_or_default());
        }
    }

    if padding > 2 || bits >= 6 {
        return Err(invalid("truncated input"));
    }
    Ok(out)
}

fn invalid(reason: &str) -> CliError {
    CliError::InvalidArgument(format!("invalid base64 payload: {reason}"))
}

#[cfg(test)]
mod tests {
    use super::decode;

    #[test]
    fn decodes_padded_unpadded_and_whitespace_input() {
        assert_eq!(decode("").unwrap_or_default(), b"");
        assert_eq!(decode("Zg==").unwrap_or_default(), b"f");
        assert_eq!(decode("Zm8=").unwrap_or_default(), b"fo");
        assert_eq!(decode("Zm9v").unwrap_or_default(), b"foo");
        assert_eq!(decode("Zm9vYg").unwrap_or_default(), b"foob");
        assert_eq!(decode("Zm9v\nYmFy\r\n").unwrap_or_default(), b"foobar");
        assert_eq!(decode("+/8=").unwrap_or_default(), vec![0xFB, 0xFF]);
    }

    #[test]
    fn rejects_malformed_input() {
        assert!(decode("Zm9v*").is_err());
        assert!(decode("Zg==Zg==").is_err());
        assert!(decode("Z").is_err());
        assert!(decode("Zg===").is_err());
    }
}
