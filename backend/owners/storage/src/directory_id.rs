//! Canonical RFC 4648 encoding for 128-bit storage identifiers.

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
const ENCODED_LENGTH: usize = 26;

/// Encodes the bytes most significant bit first, with two zero pad bits.
pub fn encode(bytes: [u8; 16]) -> String {
    let value = u128::from_be_bytes(bytes);
    let mut encoded = String::with_capacity(ENCODED_LENGTH);
    for shift in (3..=123).rev().step_by(5) {
        encoded.push(char::from(ALPHABET[((value >> shift) & 31) as usize]));
    }
    encoded.push(char::from(ALPHABET[((value & 7) << 2) as usize]));
    encoded
}

/// Decodes canonical lowercase unpadded Base32, rejecting nonzero pad bits.
pub fn decode(encoded: &str) -> Option<[u8; 16]> {
    if encoded.len() != ENCODED_LENGTH {
        return None;
    }
    let mut value = 0u128;
    let (last, prefix) = encoded.as_bytes().split_last()?;
    for &byte in prefix {
        value = (value << 5) | digit(byte)?;
    }
    let last = digit(*last)?;
    (last & 3 == 0).then(|| ((value << 3) | (last >> 2)).to_be_bytes())
}

fn digit(byte: u8) -> Option<u128> {
    match byte {
        b'a'..=b'z' => Some(u128::from(byte - b'a')),
        b'2'..=b'7' => Some(u128::from(byte - b'2' + 26)),
        _ => None,
    }
}

#[cfg(test)]
#[path = "../../../../tests/backend/owners/storage/src/directory_id.rs"]
mod tests;
