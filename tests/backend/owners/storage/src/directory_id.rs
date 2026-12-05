use super::*;

#[test]
fn base32_round_trips_exactly_128_bits() {
    for (bytes, encoded) in [
        ([0; 16], "aaaaaaaaaaaaaaaaaaaaaaaaaa"),
        ([255; 16], "77777777777777777777777774"),
        (*b"abcdefghijklmnop", "mfrggzdfmztwq2lknnwg23tpoa"),
    ] {
        assert_eq!(encode(bytes), encoded);
        assert_eq!(decode(encoded), Some(bytes));
    }
    for invalid in [
        "aaaaaaaaaaaaaaaaaaaaaaaaab",
        "AAAAAAAAAAAAAAAAAAAAAAAAAA",
        "aaaaaaaaaaaaaaaaaaaaaaaaa=",
        "aaaaaaaaaaaaaaaaaaaaaaaaa",
    ] {
        assert_eq!(decode(invalid), None);
    }
}
