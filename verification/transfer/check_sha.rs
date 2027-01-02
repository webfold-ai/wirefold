//! Run through hash.sh with Apeiron at the Cargo.lock revision.
mod edges;
mod extent;
mod sha256;
use edges::PublicationError;

#[kani::proof]
#[kani::unwind(66)]
fn sha256_abc() {
    // Known answer for the standard three-byte test message. The pin is symbolic.
    let expected = [
        0xba, 0x78, 0x16, 0xbf, 0x8f, 0x01, 0xcf, 0xea, 0x41, 0x41, 0x40, 0xde, 0x5d, 0xae, 0x22,
        0x23, 0xb0, 0x03, 0x61, 0xa3, 0x96, 0x17, 0x7a, 0x9c, 0xb4, 0x10, 0xff, 0x61, 0xf2, 0x00,
        0x15, 0xad,
    ];
    let pin: [u8; 32] = kani::any();
    let result = edges::authentic(b"abc", pin, sha256::sha256, |_| unreachable!());
    assert!(result == (pin == expected));
}
