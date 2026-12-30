//! A text as a QR code, and its picture as one path for a page or a window to draw.
//!
//! ```
//! let code = jeopseon_qr::Code::of("https://example.com/").expect("a short text");
//! assert_eq!(code.size(), 25);
//! assert!(code.is_dark(0, 0));
//! assert!(code.path().starts_with("M0 0h7v1h-7z"));
//! ```
//!
//! # What it is
//!
//! It wraps `qrcodegen`, a Rust implementation of ISO/IEC 18004, whose types are not in its API. A camera reads a code that is dark on light
//! and has a rim of four light squares around it: whoever draws one sees to both.

#![forbid(unsafe_code)]

use std::fmt::Write as _;

use qrcodegen::{QrCode, QrCodeEcc};

/// A QR code: a square of squares, dark and light.
#[derive(Clone)]
pub struct Code(QrCode);

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Code({0}×{0})", self.size())
    }
}

impl Code {
    /// The smallest code that holds `text` and is still read when about a seventh of it cannot be seen. `None` when `text` is too long for one:
    /// 2,331 bytes fit into the largest, and a few more of plain digits or capitals.
    #[must_use]
    pub fn of(text: &str) -> Option<Self> {
        QrCode::encode_text(text, QrCodeEcc::Medium).ok().map(Self)
    }

    /// How many squares it has from side to side, without the rim.
    #[must_use]
    pub fn size(&self) -> u32 {
        self.0.size().unsigned_abs()
    }

    /// Whether the square `x` from the left and `y` from the top is dark. Around the code there are none.
    #[must_use]
    pub fn is_dark(&self, x: u32, y: u32) -> bool {
        let at = |at: u32| i32::try_from(at).unwrap_or(i32::MAX);
        self.0.get_module(at(x), at(y))
    }

    /// Its dark squares as the `d` of a path of SVG, where a square is one by one: a box for each run of them in a row.
    #[must_use]
    pub fn path(&self) -> String {
        let mut path = String::new();
        for y in 0..self.size() {
            let mut began = None;
            // One more than there are, so that a run at the end of a row ends too.
            for x in 0..=self.size() {
                match (began, self.is_dark(x, y)) {
                    (None, true) => began = Some(x),
                    (Some(from), false) => {
                        let run = x - from;
                        write!(path, "M{from} {y}h{run}v1h-{run}z")
                            .expect("a String takes what is written");
                        began = None;
                    }
                    _ => {}
                }
            }
        }
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_has_its_three_corners() {
        let code = Code::of("otpauth://totp/a:b?secret=GEZDGNBVGY3TQOJQ&issuer=a").expect("short");
        let last = code.size() - 1;
        for (x, y) in [(0, 0), (last, 0), (0, last)] {
            assert!(code.is_dark(x, y), "{x} {y}");
        }
        // The fourth has none, and there is nothing beyond the last.
        assert!(!code.is_dark(last + 1, 0));
        assert!(!code.is_dark(u32::MAX, u32::MAX));
        assert_eq!(format!("{code:?}"), "Code(33×33)");
    }

    #[test]
    fn a_path_has_every_dark_square_once() {
        let code = Code::of("가나다라").expect("short");
        let size = code.size();
        let mut drawn = vec![false; (size * size) as usize];
        for run in code.path().split_terminator('z') {
            let (at, long) = run.trim_start_matches('M').split_once('h').expect("a run");
            let (x, y) = at.split_once(' ').expect("two numbers");
            let long: u32 = long
                .split('v')
                .next()
                .and_then(|long| long.parse().ok())
                .expect("a number");
            let (x, y): (u32, u32) = (x.parse().expect("a number"), y.parse().expect("a number"));
            for x in x..x + long {
                let square = &mut drawn[(y * size + x) as usize];
                assert!(!*square, "{x} {y} twice");
                *square = true;
            }
        }
        for y in 0..size {
            for x in 0..size {
                assert_eq!(
                    drawn[(y * size + x) as usize],
                    code.is_dark(x, y),
                    "{x} {y}"
                );
            }
        }
    }

    #[test]
    fn a_text_that_is_too_long_has_none() {
        assert!(Code::of(&"a".repeat(2_331)).is_some());
        assert!(Code::of(&"a".repeat(2_332)).is_none());
    }
}
