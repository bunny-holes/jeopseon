//! Ported from ICU 78.3 (Unicode-3.0 and ICU, `LICENSE-ICU`): `icu4c/source/i18n/csrsbcs.cpp`, the single-byte
//! detectors. Each maps the first bytes through its byte map and counts how many trigrams are among the 64 most common
//! of a language.

use super::tables::{
    MAP_8859_1, MAP_8859_2, MAP_8859_5, MAP_8859_6, MAP_8859_7, MAP_8859_8, MAP_8859_9, MAP_IBM420,
    MAP_IBM424, MAP_KOI8_R, MAP_WINDOWS_1251, MAP_WINDOWS_1256, NGRAMS_8859_1, NGRAMS_8859_2,
    NGRAMS_8859_5_RU, NGRAMS_8859_6_AR, NGRAMS_8859_7_EL, NGRAMS_8859_8_HE, NGRAMS_8859_8_I_HE,
    NGRAMS_8859_9_TR, NGRAMS_IBM420_LTR, NGRAMS_IBM420_RTL, NGRAMS_IBM424_LTR, NGRAMS_IBM424_RTL,
    NGRAMS_KOI8_R, NGRAMS_WINDOWS_1251, NGRAMS_WINDOWS_1256, UNSHAPE_IBM420,
};
use super::{Charset, Guess, Input};

/// Trigram counts (`NGramParser`).
struct Trigrams<'a> {
    common: &'a [u32; 64],
    map: &'a [u8; 256],
    trigram: u32,
    seen: u32,
    hits: u32,
    after_space: bool,
}

impl<'a> Trigrams<'a> {
    fn new(common: &'a [u32; 64], map: &'a [u8; 256]) -> Self {
        Self {
            common,
            map,
            trigram: 0,
            seen: 0,
            hits: 0,
            after_space: false,
        }
    }

    fn add(&mut self, mapped: u8) {
        self.trigram = ((self.trigram << 8) + u32::from(mapped)) & 0x00FF_FFFF;
        self.seen += 1;
        if self.common.binary_search(&self.trigram).is_ok() {
            self.hits += 1;
        }
    }

    /// One byte through the map: a byte mapped to 0 is dropped, and a space right after a space too.
    fn byte(&mut self, byte: u8) {
        let mapped = self.map[usize::from(byte)];
        if mapped != 0 {
            if !(mapped == 0x20 && self.after_space) {
                self.add(mapped);
            }
            self.after_space = mapped == 0x20;
        }
    }

    /// Ends with a space, then turns the share of common trigrams into a confidence: 98 above a third, else 300 times
    /// it.
    fn confidence(mut self) -> u8 {
        self.add(0x20);
        let share = f64::from(self.hits) / f64::from(self.seen);
        if share > 0.33 {
            98
        } else {
            #[expect(
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "the share is from 0 to 0.33, so 300 times it is from 0 to 99, and ICU truncates the same way"
            )]
            let confidence = (share * 300.0) as u8;
            confidence
        }
    }
}

fn confidence(head: &[u8], common: &[u32; 64], map: &[u8; 256]) -> u8 {
    let mut trigrams = Trigrams::new(common, map);
    for &byte in head {
        trigrams.byte(byte);
    }
    trigrams.confidence()
}

/// The best language of several sharing one map.
fn best(head: &[u8], languages: &[[u32; 64]], map: &[u8; 256]) -> u8 {
    languages
        .iter()
        .map(|common| confidence(head, common, map))
        .max()
        .unwrap_or(0)
}

fn named(input: &Input<'_>, iso: Charset, windows: Charset) -> Charset {
    if input.c1 { windows } else { iso }
}

pub(super) fn iso8859_1(input: &Input<'_>) -> Guess {
    Guess {
        charset: named(input, Charset::Iso8859_1, Charset::Windows1252),
        confidence: best(input.head, &NGRAMS_8859_1, &MAP_8859_1),
    }
}

pub(super) fn iso8859_2(input: &Input<'_>) -> Guess {
    Guess {
        charset: named(input, Charset::Iso8859_2, Charset::Windows1250),
        confidence: best(input.head, &NGRAMS_8859_2, &MAP_8859_2),
    }
}

pub(super) fn iso8859_5(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Iso8859_5,
        confidence: confidence(input.head, &NGRAMS_8859_5_RU, &MAP_8859_5),
    }
}

pub(super) fn iso8859_6(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Iso8859_6,
        confidence: confidence(input.head, &NGRAMS_8859_6_AR, &MAP_8859_6),
    }
}

pub(super) fn iso8859_7(input: &Input<'_>) -> Guess {
    Guess {
        charset: named(input, Charset::Iso8859_7, Charset::Windows1253),
        confidence: confidence(input.head, &NGRAMS_8859_7_EL, &MAP_8859_7),
    }
}

pub(super) fn iso8859_8_i(input: &Input<'_>) -> Guess {
    Guess {
        charset: named(input, Charset::Iso8859_8I, Charset::Windows1255),
        confidence: confidence(input.head, &NGRAMS_8859_8_I_HE, &MAP_8859_8),
    }
}

pub(super) fn iso8859_8(input: &Input<'_>) -> Guess {
    Guess {
        charset: named(input, Charset::Iso8859_8, Charset::Windows1255),
        confidence: confidence(input.head, &NGRAMS_8859_8_HE, &MAP_8859_8),
    }
}

pub(super) fn windows_1251(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Windows1251,
        confidence: confidence(input.head, &NGRAMS_WINDOWS_1251, &MAP_WINDOWS_1251),
    }
}

pub(super) fn windows_1256(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Windows1256,
        confidence: confidence(input.head, &NGRAMS_WINDOWS_1256, &MAP_WINDOWS_1256),
    }
}

pub(super) fn koi8_r(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Koi8R,
        confidence: confidence(input.head, &NGRAMS_KOI8_R, &MAP_KOI8_R),
    }
}

pub(super) fn iso8859_9(input: &Input<'_>) -> Guess {
    Guess {
        charset: named(input, Charset::Iso8859_9, Charset::Windows1254),
        confidence: confidence(input.head, &NGRAMS_8859_9_TR, &MAP_8859_9),
    }
}

pub(super) fn ibm424_rtl(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Ibm424Rtl,
        confidence: confidence(input.head, &NGRAMS_IBM424_RTL, &MAP_IBM424),
    }
}

pub(super) fn ibm424_ltr(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Ibm424Ltr,
        confidence: confidence(input.head, &NGRAMS_IBM424_LTR, &MAP_IBM424),
    }
}

/// The lam-alef ligatures of IBM420 as the alef they end with, or 0 (`isLamAlef`).
fn alef_of(byte: u8) -> u8 {
    match byte {
        0xB2 | 0xB3 => 0x47,
        0xB4 | 0xB5 => 0x49,
        0xB8 | 0xB9 => 0x56,
        _ => 0,
    }
}

/// IBM420 Arabic (`NGramParser_IBM420`): stops at the first NUL, reads each shaped letter as its plain form, and a
/// lam-alef ligature as lam then its alef.
fn ibm420(head: &[u8], common: &[u32; 64]) -> u8 {
    let mut trigrams = Trigrams::new(common, &MAP_IBM420);
    for &byte in head.iter().take_while(|&&byte| byte != 0) {
        let alef = alef_of(byte);
        if alef == 0 {
            trigrams.byte(UNSHAPE_IBM420[usize::from(byte)]);
        } else {
            trigrams.byte(0xB1);
            trigrams.byte(alef);
        }
    }
    trigrams.confidence()
}

pub(super) fn ibm420_rtl(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Ibm420Rtl,
        confidence: ibm420(input.head, &NGRAMS_IBM420_RTL),
    }
}

pub(super) fn ibm420_ltr(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Ibm420Ltr,
        confidence: ibm420(input.head, &NGRAMS_IBM420_LTR),
    }
}
