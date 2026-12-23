//! Ported from ICU 78.3 (Unicode-3.0 and ICU, `LICENSE-ICU`): the charset detector of
//! `icu4c/source/i18n/csdetect.cpp` and `inputext.cpp` as `ucsdet_detectAll` runs it for `CharlockHolmes`, with tag
//! stripping off and no declared encoding.
//!
//! Copyright © 2016-2025 Unicode, Inc. Copyright (c) 1995-2016 International Business Machines Corporation and others.

mod iso2022;
mod mbcs;
mod sbcs;
mod tables;
mod unicode;

/// An encoding ICU can name, by the name it gives.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Charset {
    /// UTF-8, and so plain ASCII too.
    Utf8,
    /// UTF-16, big-endian.
    Utf16Be,
    /// UTF-16, little-endian.
    Utf16Le,
    /// UTF-32, big-endian.
    Utf32Be,
    /// UTF-32, little-endian.
    Utf32Le,
    /// ISO-8859-1, Latin-1: Western Europe.
    Iso8859_1,
    /// ISO-8859-2, Latin-2: Central Europe.
    Iso8859_2,
    /// ISO-8859-5: Cyrillic.
    Iso8859_5,
    /// ISO-8859-6: Arabic.
    Iso8859_6,
    /// ISO-8859-7: Greek.
    Iso8859_7,
    /// ISO-8859-8: Hebrew in visual order.
    Iso8859_8,
    /// ISO-8859-8-I: Hebrew in logical order.
    Iso8859_8I,
    /// ISO-8859-9, Latin-5: Turkish.
    Iso8859_9,
    /// windows-1250: Central Europe.
    Windows1250,
    /// windows-1251: Cyrillic.
    Windows1251,
    /// windows-1252: Western Europe.
    Windows1252,
    /// windows-1253: Greek.
    Windows1253,
    /// windows-1254: Turkish.
    Windows1254,
    /// windows-1255: Hebrew.
    Windows1255,
    /// windows-1256: Arabic.
    Windows1256,
    /// KOI8-R: Russian.
    Koi8R,
    /// `Shift_JIS`: Japanese.
    ShiftJis,
    /// GB18030, and so GBK and GB2312: Chinese.
    Gb18030,
    /// EUC-JP: Japanese.
    EucJp,
    /// EUC-KR: Korean.
    EucKr,
    /// Big5: traditional Chinese.
    Big5,
    /// ISO-2022-JP: Japanese in 7 bits.
    Iso2022Jp,
    /// ISO-2022-KR: Korean in 7 bits.
    Iso2022Kr,
    /// ISO-2022-CN: Chinese in 7 bits.
    Iso2022Cn,
    /// IBM424, an EBCDIC encoding: Hebrew from right to left.
    Ibm424Rtl,
    /// IBM424: Hebrew from left to right.
    Ibm424Ltr,
    /// IBM420, an EBCDIC encoding: Arabic from right to left.
    Ibm420Rtl,
    /// IBM420: Arabic from left to right.
    Ibm420Ltr,
}

impl Charset {
    /// The name ICU gives, which `CharlockHolmes` answers as `:encoding`, such as `UTF-8`, `windows-1252` or
    /// `Shift_JIS`.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf16Be => "UTF-16BE",
            Self::Utf16Le => "UTF-16LE",
            Self::Utf32Be => "UTF-32BE",
            Self::Utf32Le => "UTF-32LE",
            Self::Iso8859_1 => "ISO-8859-1",
            Self::Iso8859_2 => "ISO-8859-2",
            Self::Iso8859_5 => "ISO-8859-5",
            Self::Iso8859_6 => "ISO-8859-6",
            Self::Iso8859_7 => "ISO-8859-7",
            Self::Iso8859_8 => "ISO-8859-8",
            Self::Iso8859_8I => "ISO-8859-8-I",
            Self::Iso8859_9 => "ISO-8859-9",
            Self::Windows1250 => "windows-1250",
            Self::Windows1251 => "windows-1251",
            Self::Windows1252 => "windows-1252",
            Self::Windows1253 => "windows-1253",
            Self::Windows1254 => "windows-1254",
            Self::Windows1255 => "windows-1255",
            Self::Windows1256 => "windows-1256",
            Self::Koi8R => "KOI8-R",
            Self::ShiftJis => "Shift_JIS",
            Self::Gb18030 => "GB18030",
            Self::EucJp => "EUC-JP",
            Self::EucKr => "EUC-KR",
            Self::Big5 => "Big5",
            Self::Iso2022Jp => "ISO-2022-JP",
            Self::Iso2022Kr => "ISO-2022-KR",
            Self::Iso2022Cn => "ISO-2022-CN",
            Self::Ibm424Rtl => "IBM424_rtl",
            Self::Ibm424Ltr => "IBM424_ltr",
            Self::Ibm420Rtl => "IBM420_rtl",
            Self::Ibm420Ltr => "IBM420_ltr",
        }
    }
}

/// One detector's guess: an encoding and how sure it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Guess {
    /// The encoding.
    pub charset: Charset,
    /// How sure the detector is, from 1 to 100. Of the guesses for one text only their order says much: short text in
    /// one language may be 10 and right.
    pub confidence: u8,
}

/// The bytes as the detectors read them (`InputText`).
struct Input<'a> {
    /// All of it. The UTF and multibyte detectors read this.
    raw: &'a [u8],
    /// The first [`HEAD_LEN`] bytes. The single-byte and ISO-2022 detectors read only these.
    head: &'a [u8],
    /// Whether `head` has a byte from 0x80 to 0x9F. The ISO-8859 detectors then name the windows encoding instead.
    c1: bool,
}

/// `BUFFER_SIZE` of `inputext.cpp`.
const HEAD_LEN: usize = 8192;

type Detector = fn(&Input<'_>) -> Guess;

/// Every detector in ICU's order, which breaks ties. ICU runs the four EBCDIC ones too: they are off only in the list
/// of detectable charsets, which `detectAll` does not consult.
const DETECTORS: [Detector; 28] = [
    unicode::utf8,
    unicode::utf16_be,
    unicode::utf16_le,
    unicode::utf32_be,
    unicode::utf32_le,
    sbcs::iso8859_1,
    sbcs::iso8859_2,
    sbcs::iso8859_5,
    sbcs::iso8859_6,
    sbcs::iso8859_7,
    sbcs::iso8859_8_i,
    sbcs::iso8859_8,
    sbcs::windows_1251,
    sbcs::windows_1256,
    sbcs::koi8_r,
    sbcs::iso8859_9,
    mbcs::shift_jis,
    mbcs::gb18030,
    mbcs::euc_jp,
    mbcs::euc_kr,
    mbcs::big5,
    iso2022::jp,
    iso2022::kr,
    iso2022::cn,
    sbcs::ibm424_rtl,
    sbcs::ibm424_ltr,
    sbcs::ibm420_rtl,
    sbcs::ibm420_ltr,
];

/// Every guess for a text, the surest first and ties in ICU's order: `ucsdet_detectAll`, or the text part of
/// `CharlockHolmes`' `detect_all`. It does not look for binary, and gives none for bytes no detector takes.
#[must_use]
pub fn guesses(data: &[u8]) -> Vec<Guess> {
    let head = &data[..data.len().min(HEAD_LEN)];
    let input = Input {
        raw: data,
        head,
        c1: head.iter().any(|byte| (0x80..=0x9F).contains(byte)),
    };
    let mut found: Vec<Guess> = DETECTORS
        .iter()
        .map(|detector| detector(&input))
        .filter(|found| found.confidence > 0)
        .collect();
    // Stable, as ICU sorts.
    found.sort_by_key(|found| std::cmp::Reverse(found.confidence));
    found
}
