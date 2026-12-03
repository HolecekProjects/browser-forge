//! Windows shortcuts (`.lnk`, the MS-SHLLINK format) and icons (`.ico`) as plain data.
//!
//! This crate does no I/O and starts no process: it parses bytes, changes a few well-defined
//! fields and writes bytes again. Everything it does not understand (the item-ID list, the link
//! info, every extra data block such as the property store that carries the AppUserModelID) is
//! kept byte for byte, so a link that is parsed and written again without changes is identical.

mod ico;
mod lnk;
pub mod testing;

pub use ico::{check_ico, png_to_ico, IcoError, IcoInfo};
pub use lnk::{Lnk, LnkError};

use sha2::{Digest, Sha256};

/// Lower-case hexadecimal SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Lower-case hexadecimal text of `bytes` (for keeping a small file in `state.json`).
pub fn to_hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// The bytes of a hexadecimal text, or `None` if it is not valid hex.
pub fn from_hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}
