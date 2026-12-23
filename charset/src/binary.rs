//! Ported from `CharlockHolmes` 0.7.9 (MIT, `LICENSE-CHARLOCK-HOLMES`): `detect_binary_content` of
//! `ext/charlock_holmes/encoding_detector.c`.
//!
//! Copyright (c) 2014 Brian Lopez.

/// Leading bytes that settle the question, checked in this order: true for binary formats, false for the byte order
/// marks of UTF-16 and UTF-32 and for `PostScript`, which are text even with NUL in them.
const PREFIXES: [(&[u8], bool); 10] = [
    (b"%!PS-Adobe-", false),
    (b"\x89PNG\r\n\x1a\n", true),
    (b"GIF87a", true),
    (b"GIF89a", true),
    (b"%PDF-", true),
    (b"\0\0\xfe\xff", false),
    (b"\xff\xfe\0\0", false),
    (b"\xff\xd8\xff", true),
    (b"\xfe\xff", false),
    (b"\xff\xfe", false),
];

/// Whether `CharlockHolmes` calls the bytes binary: by the mark they start with, else by a NUL in the first `scan_len`
/// bytes. Text in UTF-16 or UTF-32 is not binary only when it starts with a byte order mark.
#[must_use]
pub fn is_binary(data: &[u8], scan_len: usize) -> bool {
    match PREFIXES.iter().find(|(prefix, _)| data.starts_with(prefix)) {
        Some(&(_, binary)) => binary,
        None => data[..data.len().min(scan_len)].contains(&0),
    }
}

#[cfg(test)]
mod tests {
    use super::is_binary;

    #[test]
    fn leading_bytes_decide_before_any_nul() {
        assert!(is_binary(b"\x89PNG\r\n\x1a\nno nul", 1024));
        assert!(is_binary(b"%PDF-1.7", 1024));
        assert!(is_binary(b"\xff\xd8\xff", 1024));
        assert!(!is_binary(b"%!PS-Adobe-3.0\0", 1024));
        assert!(!is_binary(b"\xff\xfea\0b\0", 1024));
        assert!(!is_binary(b"\0\0\xfe\xff\0\0\0a", 1024));
        // A prefix one byte short is no prefix.
        assert!(!is_binary(b"%PDF", 1024));
        assert!(!is_binary(b"GIF89", 1024));
    }

    #[test]
    fn only_nul_within_the_scan_length_counts() {
        assert!(is_binary(b"ab\0", 3));
        assert!(!is_binary(b"ab\0", 2));
        assert!(!is_binary(b"", 0));
    }
}
