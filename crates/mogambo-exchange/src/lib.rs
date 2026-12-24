//! File formats: writing Mogambo's results for other tools.
//!
//! Writers return bytes and never touch the file system, so the engine stays
//! free of I/O and every output can be checked in memory. The same input
//! always gives the same bytes.

pub mod picture;
pub mod step;
pub mod step_read;
pub mod stl;
pub mod threemf;
pub mod view;
mod zip;

/// A 64-bit FNV-1a checksum of `bytes`, written as 16 hexadecimal digits.
///
/// It identifies an output for comparison across runs and platforms. It is
/// not a cryptographic hash.
pub fn checksum(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

#[cfg(test)]
mod tests {
    #[test]
    fn checksum_matches_the_reference_values() {
        assert_eq!(super::checksum(b""), "cbf29ce484222325");
        assert_eq!(super::checksum(b"a"), "af63dc4c8601ec8c");
    }
}
