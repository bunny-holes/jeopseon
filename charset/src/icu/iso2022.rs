//! Ported from ICU 78.3 (Unicode-3.0 and ICU, `LICENSE-ICU`): `icu4c/source/i18n/csr2022.cpp`, the detectors
//! that count escape sequences.

use super::{Charset, Guess, Input};

const JP: [&[u8]; 12] = [
    b"\x1b$(C", b"\x1b$(D", b"\x1b$@", b"\x1b$A", b"\x1b$B", b"\x1b&@", b"\x1b(B", b"\x1b(H",
    b"\x1b(I", b"\x1b(J", b"\x1b.A", b"\x1b.F",
];

const KR: [&[u8]; 1] = [b"\x1b$)C"];

const CN: [&[u8]; 11] = [
    b"\x1b$)A", b"\x1b$)G", b"\x1b$*H", b"\x1b$)E", b"\x1b$+I", b"\x1b$+J", b"\x1b$+K", b"\x1b$+L",
    b"\x1b$+M", b"\x1bN", b"\x1bO",
];

/// Each ESC starts a known sequence (a hit) or not (a miss). The quality is the share of hits less the share of
/// misses, less 10 for each of hits and shift bytes (SO, SI outside sequences) short of 5.
fn quality(text: &[u8], sequences: &[&[u8]]) -> u8 {
    let (mut hits, mut misses, mut shifts) = (0_i64, 0_i64, 0_i64);
    let mut i = 0;
    while i < text.len() {
        if text[i] == 0x1B {
            if let Some(sequence) = sequences
                .iter()
                .find(|sequence| text[i..].starts_with(sequence))
            {
                hits += 1;
                i += sequence.len();
                continue;
            }
            misses += 1;
        }
        if text[i] == 0x0E || text[i] == 0x0F {
            shifts += 1;
        }
        i += 1;
    }
    if hits == 0 {
        return 0;
    }
    let mut quality = (100 * hits - 100 * misses) / (hits + misses);
    if hits + shifts < 5 {
        quality -= (5 - (hits + shifts)) * 10;
    }
    u8::try_from(quality.max(0)).expect("the share of hits is at most 100")
}

pub(super) fn jp(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Iso2022Jp,
        confidence: quality(input.head, &JP),
    }
}

pub(super) fn kr(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Iso2022Kr,
        confidence: quality(input.head, &KR),
    }
}

pub(super) fn cn(input: &Input<'_>) -> Guess {
    Guess {
        charset: Charset::Iso2022Cn,
        confidence: quality(input.head, &CN),
    }
}
