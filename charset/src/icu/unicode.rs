//! Ported from ICU 78.3 (Unicode-3.0 and ICU, `LICENSE-ICU`): `icu4c/source/i18n/csrutf8.cpp` and
//! `icu4c/source/i18n/csrucode.cpp`.

use super::{Charset, Guess, Input};

/// Counts well-formed and broken sequences by their lead and continuation bytes only: an overlong form or a surrogate
/// counts as well formed. A broken sequence also swallows the byte that broke it.
pub(super) fn utf8(input: &Input<'_>) -> Guess {
    let bytes = input.raw;
    let bom = bytes.starts_with(&[0xEF, 0xBB, 0xBF]);
    let (mut valid, mut invalid) = (0_usize, 0_usize);
    let mut i = 0;
    while i < bytes.len() {
        let lead = bytes[i];
        i += 1;
        if lead & 0x80 == 0 {
            continue;
        }
        let mut trail = if lead & 0xE0 == 0xC0 {
            1
        } else if lead & 0xF0 == 0xE0 {
            2
        } else if lead & 0xF8 == 0xF0 {
            3
        } else {
            invalid += 1;
            continue;
        };
        while let Some(&byte) = bytes.get(i) {
            i += 1;
            if byte & 0xC0 != 0x80 {
                invalid += 1;
                break;
            }
            trail -= 1;
            if trail == 0 {
                valid += 1;
                break;
            }
        }
    }
    let confidence = if bom && invalid == 0 {
        100
    } else if bom && valid > invalid * 10 {
        80
    } else if valid > 3 && invalid == 0 {
        100
    } else if valid > 0 && invalid == 0 {
        80
    } else if valid == 0 && invalid == 0 {
        15
    } else if valid > invalid * 10 {
        25
    } else {
        0
    };
    Guess {
        charset: Charset::Utf8,
        confidence,
    }
}

/// Reads up to the first 30 bytes as code units: a byte order mark first is 100, then each NUL takes 10 and each
/// Latin-1 character or line feed adds 10, from 10 and within 0 and 100, stopping at either end. Fewer than 4 bytes are
/// 0 without a byte order mark.
fn utf16(raw: &[u8], charset: Charset, unit: fn([u8; 2]) -> u16) -> Guess {
    let checked = &raw[..raw.len().min(30)];
    let mut confidence: i32 = 10;
    for (index, &pair) in checked.as_chunks::<2>().0.iter().enumerate() {
        let unit = unit(pair);
        if index == 0 && unit == 0xFEFF {
            confidence = 100;
            // A UTF-32LE byte order mark starts like a UTF-16LE one.
            if charset == Charset::Utf16Le && raw.len() >= 4 && raw[2] == 0 && raw[3] == 0 {
                confidence = 0;
            }
            break;
        }
        if unit == 0 {
            confidence -= 10;
        } else if (0x20..=0xFF).contains(&unit) || unit == 0x0A {
            confidence += 10;
        }
        confidence = confidence.clamp(0, 100);
        if confidence == 0 || confidence == 100 {
            break;
        }
    }
    if checked.len() < 4 && confidence < 100 {
        confidence = 0;
    }
    Guess {
        charset,
        confidence: percent(confidence),
    }
}

pub(super) fn utf16_be(input: &Input<'_>) -> Guess {
    utf16(input.raw, Charset::Utf16Be, u16::from_be_bytes)
}

pub(super) fn utf16_le(input: &Input<'_>) -> Guess {
    utf16(input.raw, Charset::Utf16Le, u16::from_le_bytes)
}

/// Reads every whole group of 4 bytes as a code point. 0x10FFFF itself counts as invalid, as in ICU.
fn utf32(raw: &[u8], charset: Charset, read: fn([u8; 4]) -> u32) -> Guess {
    let points = raw.as_chunks::<4>().0.iter().map(|&group| read(group));
    let bom = points.clone().next() == Some(0xFEFF);
    let (mut valid, mut invalid) = (0_usize, 0_usize);
    for point in points {
        if point >= 0x10_FFFF || (0xD800..=0xDFFF).contains(&point) {
            invalid += 1;
        } else {
            valid += 1;
        }
    }
    let confidence = if bom && invalid == 0 {
        100
    } else if bom && valid > invalid * 10 {
        80
    } else if valid > 3 && invalid == 0 {
        100
    } else if valid > 0 && invalid == 0 {
        80
    } else if valid > invalid * 10 {
        25
    } else {
        0
    };
    Guess {
        charset,
        confidence,
    }
}

pub(super) fn utf32_be(input: &Input<'_>) -> Guess {
    utf32(input.raw, Charset::Utf32Be, u32::from_be_bytes)
}

pub(super) fn utf32_le(input: &Input<'_>) -> Guess {
    utf32(input.raw, Charset::Utf32Le, u32::from_le_bytes)
}

/// A confidence the detectors keep within 0 and 100.
fn percent(confidence: i32) -> u8 {
    u8::try_from(confidence.clamp(0, 100)).expect("a value from 0 to 100 fits in a byte")
}
