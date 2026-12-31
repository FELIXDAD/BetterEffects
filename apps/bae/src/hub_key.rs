//! Stable hexadecimal names for locally stored server state.
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

pub(crate) fn hash_hex(bytes: &[u8]) -> String {
    let mut hex = String::with_capacity(64);
    for byte in Sha256::digest(bytes) {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}
