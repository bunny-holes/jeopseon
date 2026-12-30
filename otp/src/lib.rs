//! The codes an authenticator app shows, six digits that are others every thirty seconds: time-based one-time passwords (RFC 6238) of
//! HMAC-SHA1, as every such app makes them.
//!
//! ```
//! use jeopseon_otp::{Secret, step};
//!
//! let secret = Secret::from_base32("GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ").expect("letters of Base32");
//! let shown = secret.code(step(59));
//! assert_eq!(shown, "287082");
//!
//! // Half a minute off either way, and not one that was taken before.
//! let taken = secret.takes(&shown, 75, 30, None);
//! assert_eq!(taken, Some(1));
//! assert_eq!(secret.takes(&shown, 75, 30, taken), None);
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here on `hmac` and `sha1`, whose types are not in its API. It reads no clock: whoever asks says what time
//! it is, in seconds since 1970. It remembers nothing either: a code is good once, so keep the step that [`Secret::takes`] gives and give it
//! back the next time.

#![forbid(unsafe_code)]

use std::fmt::{self, Write as _};

use hmac::{Hmac, KeyInit as _, Mac as _};
use sha1::Sha1;

/// For how many seconds a code is shown.
const INTERVAL: u64 = 30;
/// What the digits of a code are left of: a million.
const CODES: u32 = 1_000_000;

/// The step of the clock at `seconds` since 1970: the number of the code that is shown then.
#[must_use]
pub const fn step(seconds: u64) -> u64 {
    seconds / INTERVAL
}

/// What an app and a server share.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(Vec<u8>);

/// Says that there is one, and not what it is.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(…)")
    }
}

impl Secret {
    /// The secret that these random `bytes` are: twenty, says the RFC. `None` when there are none.
    #[must_use]
    pub fn new(bytes: Vec<u8>) -> Option<Self> {
        (!bytes.is_empty()).then_some(Self(bytes))
    }

    /// It in Base32, to be typed into an app: capitals and digits, with no `=` at the end.
    #[must_use]
    pub fn to_base32(&self) -> String {
        const LETTERS: &[u8; 32] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let mut text = String::with_capacity(self.0.len().div_ceil(5) * 8);
        for five in self.0.chunks(5) {
            let mut bits = [0; 8];
            bits[3..3 + five.len()].copy_from_slice(five);
            let bits = u64::from_be_bytes(bits);
            // Five bytes are eight letters, and fewer as many as their bits need.
            for at in 0..(five.len() * 8).div_ceil(5) {
                let letter = (bits >> (35 - 5 * at)) & 0x1f;
                text.push(char::from(LETTERS[usize::try_from(letter).unwrap_or(0)]));
            }
        }
        text
    }

    /// The address that tells an app of it, which a phone opens or reads from a picture: an `account` at the server or service `issuer`.
    #[must_use]
    pub fn address(&self, issuer: &str, account: &str) -> String {
        let escaped = |text: &str| {
            let mut out = String::with_capacity(text.len());
            for byte in text.bytes() {
                if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                    out.push(char::from(byte));
                } else {
                    let _ = write!(out, "%{byte:02X}");
                }
            }
            out
        };
        let (issuer, account) = (escaped(issuer), escaped(account));
        let secret = self.to_base32();
        format!("otpauth://totp/{issuer}:{account}?secret={secret}&issuer={issuer}")
    }

    /// The secret that `text` is in Base32, as a server shows it to be typed: in either case, with or without the `=` at its end and with
    /// spaces between. `None` when something else is in it, or nothing.
    #[must_use]
    pub fn from_base32(text: &str) -> Option<Self> {
        let (mut bytes, mut held, mut bits) =
            (Vec::with_capacity(text.len() * 5 / 8), 0_u32, 0_u32);
        for letter in text
            .trim_end_matches('=')
            .bytes()
            .filter(|byte| *byte != b' ')
        {
            let value = match letter.to_ascii_uppercase() {
                letter @ b'A'..=b'Z' => letter - b'A',
                digit @ b'2'..=b'7' => digit - b'2' + 26,
                _ => return None,
            };
            held = (held << 5) | u32::from(value);
            bits += 5;
            if bits >= 8 {
                bits -= 8;
                let [.., byte] = (held >> bits).to_be_bytes();
                bytes.push(byte);
                held &= (1 << bits) - 1;
            }
        }
        (!bytes.is_empty()).then_some(Self(bytes))
    }

    /// The code that is shown at `step`: six digits.
    ///
    /// # Panics
    ///
    /// Never: HMAC takes a key of any length.
    #[must_use]
    pub fn code(&self, step: u64) -> String {
        let mut mac =
            Hmac::<Sha1>::new_from_slice(&self.0).expect("HMAC takes a key of any length");
        mac.update(&step.to_be_bytes());
        let digest = mac.finalize().into_bytes();
        // The last four bits say where the number is taken from (RFC 4226, 5.3).
        let at = usize::from(digest[19] & 0xf);
        let number = [
            digest[at] & 0x7f,
            digest[at + 1],
            digest[at + 2],
            digest[at + 3],
        ];
        format!("{:06}", u32::from_be_bytes(number) % CODES)
    }

    /// The step of `code` when it is one that is shown at `seconds` since 1970, or up to `drift` seconds off, and later than the step `after`,
    /// that of the code that was taken last. Spaces in it are passed over.
    #[must_use]
    pub fn takes(&self, code: &str, seconds: u64, drift: u64, after: Option<u64>) -> Option<u64> {
        let code: Vec<u8> = code
            .bytes()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        let steps = step(seconds.saturating_sub(drift))..=step(seconds.saturating_add(drift));
        // All are looked at, so that how long it takes tells nothing.
        steps.fold(None, |taken, step| {
            let shown = self.code(step);
            let same = shown.len() == code.len()
                && shown
                    .bytes()
                    .zip(&code)
                    .fold(0, |other, (a, b)| other | (a ^ b))
                    == 0;
            let later = after.is_none_or(|after| step > after);
            if same && later { Some(step) } else { taken }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The secret of RFC 6238, appendix B: `12345678901234567890`.
    fn secret() -> Secret {
        Secret(b"12345678901234567890".to_vec())
    }

    #[test]
    fn codes_are_those_of_the_rfc() {
        for (seconds, code) in [
            (59, "287082"),
            (1_111_111_109, "081804"),
            (1_111_111_111, "050471"),
            (1_234_567_890, "005924"),
            (2_000_000_000, "279037"),
            (20_000_000_000, "353130"),
        ] {
            assert_eq!(secret().code(step(seconds)), code, "{seconds}");
        }
    }

    #[test]
    fn a_code_is_good_for_a_while_and_once() {
        let now = 1_234_567_890;
        let code = secret().code(step(now));
        for (seconds, takes) in [
            (now, true),
            (now + 30, true),
            (now - 30, true),
            (now + 61, false),
            (now - 61, false),
        ] {
            assert_eq!(
                secret().takes(&code, seconds, 30, None).is_some(),
                takes,
                "{seconds}"
            );
        }
        let taken = secret().takes(" 005 924 ", now, 30, None);
        assert_eq!(taken, Some(step(now)));
        assert_eq!(secret().takes(&code, now, 30, taken), None);
        assert_eq!(secret().takes(&code, now, 30, Some(step(now) - 1)), taken);
        for wrong in ["", "005925", "0059240", "005９24"] {
            assert_eq!(secret().takes(wrong, now, 30, None), None, "{wrong}");
        }
    }

    #[test]
    fn a_secret_is_read_as_it_is_typed() {
        let typed = "gezd gnbv GY3TQOJQ GEZDGNBVGY3TQOJQ====";
        assert_eq!(Secret::from_base32(typed), Some(secret()));
        for wrong in ["", "====", "GEZD1", "가", "G"] {
            assert_eq!(Secret::from_base32(wrong), None, "{wrong}");
        }
        assert_eq!(format!("{:?}", secret()), "Secret(…)");
    }

    #[test]
    fn a_secret_is_written_as_it_is_read() {
        assert_eq!(secret().to_base32(), "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        // The values of RFC 4648, 10.
        for (bytes, text) in [
            ("f", "MY"),
            ("fo", "MZXQ"),
            ("foo", "MZXW6"),
            ("foob", "MZXW6YQ"),
            ("fooba", "MZXW6YTB"),
            ("foobar", "MZXW6YTBOI"),
        ] {
            let secret = Secret::new(bytes.into()).expect("some bytes");
            assert_eq!(secret.to_base32(), text);
            assert_eq!(Secret::from_base32(text), Some(secret));
        }
        assert_eq!(Secret::new(Vec::new()), None);
        assert_eq!(
            secret().address("a.example", "나@b"),
            "otpauth://totp/a.example:%EB%82%98%40b?secret=GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ&issuer=a.example"
        );
    }
}
