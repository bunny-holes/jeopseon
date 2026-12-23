//! Ported from ICU 78.3 (Unicode-3.0 and ICU, `LICENSE-ICU`): `icu4c/source/i18n/csrmbcs.cpp`, the multibyte
//! detectors. Each walks all the bytes as characters of its encoding, counts the broken ones and how many of the
//! double-byte ones are among the most common of the encoding.

use super::tables::{COMMON_BIG5, COMMON_EUC_JP, COMMON_EUC_KR, COMMON_GB18030, COMMON_SHIFT_JIS};
use super::{Charset, Guess, Input};

/// One character: its bytes as one number (a byte past the end leaves it shorter), or broken.
struct Char {
    value: u32,
    broken: bool,
}

/// Walks the bytes (`IteratedChar`). Past the end, a byte reads as -1, which every check treats as out of range.
struct Chars<'a> {
    bytes: &'a [u8],
    next: usize,
}

impl Chars<'_> {
    fn byte(&mut self) -> Option<u8> {
        let byte = self.bytes.get(self.next).copied();
        if byte.is_some() {
            self.next += 1;
        }
        byte
    }
}

/// Appends a byte to a character's value, when there is one.
fn push(value: u32, byte: Option<u8>) -> u32 {
    byte.map_or(value, |byte| (value << 8) | u32::from(byte))
}

fn within(byte: Option<u8>, low: u8, high: u8) -> bool {
    byte.is_some_and(|byte| (low..=high).contains(&byte))
}

/// `Shift_JIS`: one byte up to 0x7F and from 0xA1 to 0xDF, else a second byte from 0x40 to 0xFE.
fn shift_jis_char(chars: &mut Chars<'_>) -> Option<Char> {
    let first = chars.byte()?;
    if first <= 0x7F || (0xA1..=0xDF).contains(&first) {
        return Some(Char {
            value: u32::from(first),
            broken: false,
        });
    }
    let second = chars.byte();
    Some(Char {
        value: push(u32::from(first), second),
        broken: !within(second, 0x40, 0xFE),
    })
}

/// EUC-JP and EUC-KR: one byte up to 0x8D; a second byte from 0xA1 after 0x8E or 0xA1 to 0xFE; three bytes after 0x8F,
/// the third from 0xA1. A lead from 0x90 to 0xA0 takes any second byte.
fn euc_char(chars: &mut Chars<'_>) -> Option<Char> {
    let first = chars.byte()?;
    if first <= 0x8D {
        return Some(Char {
            value: u32::from(first),
            broken: false,
        });
    }
    let second = chars.byte();
    let value = push(u32::from(first), second);
    if first >= 0xA1 || first == 0x8E {
        // 0xFF is no lead in EUC, but ICU's check (from 0xA1 to 0xFE) lets it fall through to the end, unbroken.
        if first == 0xFF {
            return Some(Char {
                value,
                broken: false,
            });
        }
        return Some(Char {
            value,
            broken: !within(second, 0xA1, 0xFF),
        });
    }
    if first == 0x8F {
        let third = chars.byte();
        return Some(Char {
            value: push(value, third),
            broken: !within(third, 0xA1, 0xFF),
        });
    }
    Some(Char {
        value,
        broken: false,
    })
}

/// Big5: one byte up to 0x7F and 0xFF, else a second byte from 0x40 but not 0x7F or 0xFF.
fn big5_char(chars: &mut Chars<'_>) -> Option<Char> {
    let first = chars.byte()?;
    if first <= 0x7F || first == 0xFF {
        return Some(Char {
            value: u32::from(first),
            broken: false,
        });
    }
    let second = chars.byte();
    let broken = !within(second, 0x40, 0xFE) || second == Some(0x7F);
    Some(Char {
        value: push(u32::from(first), second),
        broken,
    })
}

/// GB18030: one byte up to 0x80; after a lead from 0x81 to 0xFE a second byte from 0x40 to 0xFE, or four bytes with the
/// second and fourth digits and the third from 0x81 to 0xFE. ICU writes the second range's start as 80, not 0x80, so
/// 0x7F passes. A lead of 0xFF takes any second byte.
fn gb18030_char(chars: &mut Chars<'_>) -> Option<Char> {
    let first = chars.byte()?;
    if first <= 0x80 {
        return Some(Char {
            value: u32::from(first),
            broken: false,
        });
    }
    let second = chars.byte();
    let value = push(u32::from(first), second);
    if first == 0xFF || within(second, 0x40, 0xFE) {
        return Some(Char {
            value,
            broken: false,
        });
    }
    if within(second, 0x30, 0x39) {
        let third = chars.byte();
        if within(third, 0x81, 0xFE) {
            let fourth = chars.byte();
            if within(fourth, 0x30, 0x39) {
                return Some(Char {
                    value: push(push(value, third), fourth),
                    broken: false,
                });
            }
        }
    }
    Some(Char {
        value,
        broken: true,
    })
}

/// `match_mbcs`.
fn confidence(bytes: &[u8], next: fn(&mut Chars<'_>) -> Option<Char>, common: &[u16]) -> u8 {
    let (mut double, mut hits, mut broken, mut total) = (0_u32, 0_u32, 0_u32, 0_u32);
    let mut chars = Chars { bytes, next: 0 };
    while let Some(character) = next(&mut chars) {
        total += 1;
        if character.broken {
            broken += 1;
        } else if character.value > 0xFF {
            double += 1;
            // ICU searches with the low 16 bits only, also of a three- or four-byte character.
            #[expect(
                clippy::cast_possible_truncation,
                reason = "ICU keeps the low 16 bits, as this does"
            )]
            let low = character.value as u16;
            if common.binary_search(&low).is_ok() {
                hits += 1;
            }
        }
        if broken >= 2 && broken * 5 >= double {
            return 0;
        }
    }
    if double <= 10 && broken == 0 {
        return if double == 0 && total < 10 { 0 } else { 10 };
    }
    if double < 20 * broken {
        return 0;
    }
    let scale = 90.0 / (f64::from(double) / 4.0).ln();
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "more than 10 double-byte characters keep the scale positive, and ICU truncates the same way"
    )]
    let confidence = ((f64::from(hits) + 1.0).ln() * scale + 10.0) as u8;
    confidence.min(100)
}

pub(super) fn shift_jis(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::ShiftJis,
        confidence: confidence(input.raw, shift_jis_char, &COMMON_SHIFT_JIS),
    }
}

pub(super) fn gb18030(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Gb18030,
        confidence: confidence(input.raw, gb18030_char, &COMMON_GB18030),
    }
}

pub(super) fn euc_jp(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::EucJp,
        confidence: confidence(input.raw, euc_char, &COMMON_EUC_JP),
    }
}

pub(super) fn euc_kr(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::EucKr,
        confidence: confidence(input.raw, euc_char, &COMMON_EUC_KR),
    }
}

pub(super) fn big5(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Big5,
        confidence: confidence(input.raw, big5_char, &COMMON_BIG5),
    }
}
