//! Canonical RFC 4648 encoding for 128-bit storage identifiers.

const ALPHABET: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
const CHUNK: usize = 5;
const MASK: u128 = (1 << CHUNK) - 1;
const BITS: usize = u128::BITS as usize;
const ENCODED_LENGTH: usize = BITS.div_ceil(CHUNK);
const LAST_BITS: usize = BITS % CHUNK;
const PADDING: usize = CHUNK - LAST_BITS;

/// Encodes the bytes most significant bit first, with two zero pad bits.
pub fn encode(bytes: [u8; 16]) -> String {
    let value = u128::from_be_bytes(bytes);
    let mut encoded = String::with_capacity(ENCODED_LENGTH);
    for shift in (LAST_BITS..BITS).rev().skip(CHUNK - 1).step_by(CHUNK) {
        encoded.push(char::from(ALPHABET[((value >> shift) & MASK) as usize]));
    }
    encoded.push(char::from(ALPHABET[((value << PADDING) & MASK) as usize]));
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
        value = (value << CHUNK) | digit(byte)?;
    }
    let last = digit(*last)?;
    ((last & ((1 << PADDING) - 1)) == 0)
        .then(|| ((value << LAST_BITS) | (last >> PADDING)).to_be_bytes())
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
