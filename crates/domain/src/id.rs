//! UUIDv7: sortable by creation time, unique without a server.

/// Builds a UUIDv7 from a UTC time in milliseconds and 10 random bytes.
pub fn new_id(now_ms: i64, random: [u8; 10]) -> String {
    let mut b = [0u8; 16];
    b[..6].copy_from_slice(&now_ms.to_be_bytes()[2..]);
    b[6..].copy_from_slice(&random);
    b[6] = (b[6] & 0x0F) | 0x70; // version 7
    b[8] = (b[8] & 0x3F) | 0x80; // RFC 9562 variant
    let mut s = String::with_capacity(36);
    for (i, byte) in b.iter().enumerate() {
        if matches!(i, 4 | 6 | 8 | 10) {
            s.push('-');
        }
        s.push(char::from_digit((byte >> 4) as u32, 16).unwrap());
        s.push(char::from_digit((byte & 15) as u32, 16).unwrap());
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_and_order() {
        // Example from RFC 9562, appendix A.6.
        let r = [0x0C, 0xC3, 0x18, 0xC4, 0xDC, 0x0C, 0x0C, 0x07, 0x39, 0x8F];
        assert_eq!(
            new_id(0x017F22E279B0, r),
            "017f22e2-79b0-7cc3-98c4-dc0c0c07398f"
        );
        assert!(new_id(1, [255; 10]) < new_id(2, [0; 10]));
    }
}
