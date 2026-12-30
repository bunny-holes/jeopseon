//! What a signature says of itself (RFC 9580, 5.2).

use crate::key::KeyId;
use crate::material::Number;
use crate::packet::Bytes;

/// What a signature on a key is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Use {
    /// The name before it is the key's.
    Name,
    /// It no longer is.
    NameWithdrawn,
    /// The subkey before it is the key's.
    Subkey,
    SubkeyWithdrawn,
    /// Something of the key itself.
    Key,
    KeyWithdrawn,
    /// Nothing that matters here, or made in a way nobody trusts or knows.
    Other,
}

impl Use {
    fn of(kind: u8) -> Self {
        match kind {
            0x10..=0x13 => Self::Name,
            0x30 => Self::NameWithdrawn,
            0x18 => Self::Subkey,
            0x28 => Self::SubkeyWithdrawn,
            0x1F => Self::Key,
            0x20 => Self::KeyWithdrawn,
            _ => Self::Other,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Signature {
    pub(crate) of: Use,
    /// Who says to have made it.
    pub(crate) by: Option<KeyId>,
    /// The seconds since 1970 when it was made.
    pub(crate) made: u32,
    /// How many seconds after it was made the key it is on ends, if it ever does.
    pub(crate) lasts: Option<u32>,
}

impl Signature {
    /// What the `body` of a signature packet says. `None` when it is cut off, or of a version nobody knows.
    pub(crate) fn read(body: &[u8]) -> Option<Self> {
        let mut rest = Bytes(body);
        match rest.byte()? {
            2 | 3 => Self::old(rest),
            4 | 5 => Self::of_today(rest),
            _ => None,
        }
    }

    fn old(mut rest: Bytes<'_>) -> Option<Self> {
        let _length = rest.byte()?;
        let of = Use::of(rest.byte()?);
        let made = rest.time()?;
        let by = KeyId(*rest.array()?);
        let algorithm = rest.byte()?;
        let trusted = trusted(rest.byte()?);
        Some(Self {
            of: if checked(algorithm, rest)? && trusted {
                of
            } else {
                Use::Other
            },
            by: Some(by),
            made,
            lasts: None,
        })
    }

    /// Only what is hashed into it counts, but for who made it: when it is right, that is.
    fn of_today(mut rest: Bytes<'_>) -> Option<Self> {
        let of = Use::of(rest.byte()?);
        let algorithm = rest.byte()?;
        let trusted = trusted(rest.byte()?);
        let size = rest.number(2)?;
        let hashed = Said::read(rest.take(size)?)?;
        let size = rest.number(2)?;
        let beside = Said::read(rest.take(size)?)?;
        Some(Self {
            of: if checked(algorithm, rest)? && trusted {
                of
            } else {
                Use::Other
            },
            by: hashed.by.or(beside.by),
            made: hashed.made.unwrap_or_default(),
            lasts: hashed.lasts.filter(|seconds| *seconds > 0),
        })
    }
}

/// Whether gpg trusts signatures over this digest: MD5 (1) no longer, SHA-1, RIPEMD-160 and all of SHA-2 yes.
fn trusted(digest: u8) -> bool {
    matches!(digest, 2 | 3 | 8..=11)
}

/// Whether gpg can check signatures of `algorithm`, whose numbers follow in `rest` after the first two bytes of the digest. `None`
/// when they are cut off.
fn checked(algorithm: u8, mut rest: Bytes<'_>) -> Option<bool> {
    rest.take(2)?;
    let numbers = match algorithm {
        1 | 3 => 1,
        17 | 19 | 20 | 22 => 2,
        _ => return Some(false),
    };
    for _ in 0..numbers {
        Number::Bits.skip(&mut rest)?;
    }
    Some(true)
}

/// What the parts of one area of a signature say.
#[derive(Debug, Default)]
struct Said {
    by: Option<KeyId>,
    made: Option<u32>,
    lasts: Option<u32>,
}

impl Said {
    fn read(area: &[u8]) -> Option<Self> {
        let mut rest = Bytes(area);
        let mut said = Self::default();
        while let Some(first) = rest.byte() {
            let length = rest.length_after(first)?;
            let mut part = Bytes(rest.take(length)?);
            match part.byte()? & 0x7F {
                2 => said.made = Some(part.time()?),
                9 => said.lasts = Some(part.time()?),
                16 => said.by = Some(KeyId(*part.array()?)),
                33 => {
                    let version = part.byte()?;
                    said.by = said.by.or(KeyId::of(version, part.0));
                }
                _ => {}
            }
        }
        Some(said)
    }
}
