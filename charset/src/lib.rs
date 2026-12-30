//! What bytes are: binary or text, and text in which encoding, as the Ruby gem `CharlockHolmes` 0.7.9 answers with ICU
//! 78.3.
//!
//! - [`detect`] tells binary from text and gives the best guess at the encoding of text.
//! - [`guesses`] gives every guess, the surest first.
//! - [`is_binary`] is the check for binary alone.
//!
//! ```
//! use jeopseon_charset::{Charset, Detection, SCAN_LEN, detect};
//!
//! let korean = b"\xbb\xf5 \xb9\xf6\xc0\xfc \xc0\xdb\xbe\xf7\xc0\xcc \xb0\xc5\xc0\xc7 \xb3\xa1\xb3\xb5\xbd\xc0\xb4\xcf\xb4\xd9";
//! let Some(Detection::Text(guess)) = detect(korean, SCAN_LEN) else {
//!     panic!("it is text");
//! };
//! assert_eq!(guess.charset, Charset::EucKr);
//! assert_eq!(guess.charset.name(), "EUC-KR");
//!
//! assert_eq!(detect(b"GIF89a...", SCAN_LEN), Some(Detection::Binary));
//! ```
//!
//! A guess is one: ICU counts characters and groups of letters that are common in a language, so a short text says
//! little, and [`Guess::confidence`] says how much. This crate does not convert text. Nothing in it can fail, so it has
//! no error type, and it takes bytes of any kind and length: it reads them a fixed number of times.
//!
//! # What it is
//!
//! A Rust implementation written here, ported from ICU's detector and `CharlockHolmes`' check; each file names its
//! origin. It wraps no crate, and needs no ICU. It is for an app that must answer as a Ruby program with
//! `CharlockHolmes` does, or as ICU's `ucsdet` does with no declared encoding.

#![forbid(unsafe_code)]

mod binary;
mod icu;

pub use binary::is_binary;
pub use icu::{Charset, Guess, guesses};

/// How many leading bytes `CharlockHolmes` searches for NUL unless told otherwise (`DEFAULT_BINARY_SCAN_LEN`): 1 MiB.
pub const SCAN_LEN: usize = 1024 * 1024;

/// What bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detection {
    /// They look binary.
    Binary,
    /// They are text, and this is the best guess at its encoding.
    Text(Guess),
}

/// `CharlockHolmes::EncodingDetector.new(scan_len).detect(data)`: binary when [`is_binary`] says so, else the best of
/// [`guesses`]. `None` where it answers `nil`: no detector of ICU takes the bytes.
#[must_use]
pub fn detect(data: &[u8], scan_len: usize) -> Option<Detection> {
    if is_binary(data, scan_len) {
        return Some(Detection::Binary);
    }
    guesses(data).first().copied().map(Detection::Text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_comes_before_the_charset_detector() {
        assert_eq!(
            detect(b"GIF89a plain words", SCAN_LEN),
            Some(Detection::Binary)
        );
        assert_eq!(detect(b"words\0", SCAN_LEN), Some(Detection::Binary));
        assert_eq!(
            detect(b"words\0", 5),
            Some(Detection::Text(Guess {
                charset: Charset::Utf16Le,
                confidence: 20
            }))
        );
    }

    #[test]
    fn nothing_matches_bytes_no_detector_accepts() {
        assert_eq!(detect(b"\xff", SCAN_LEN), None);
        assert_eq!(guesses(b"\xff"), Vec::new());
        // Nothing at all is ASCII, which UTF-8 takes with 15.
        assert_eq!(
            guesses(b""),
            [Guess {
                charset: Charset::Utf8,
                confidence: 15
            }]
        );
    }
}
