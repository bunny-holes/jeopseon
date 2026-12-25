//! What a key packet holds (RFC 9580, 5.5.2). gpg writes keys of version 5 as draft-koch-librepgp says.

use sha1::{Digest as _, Sha1};
use sha2::Sha256;

use crate::key::{Fingerprint, KeyId};
use crate::packet::Bytes;

pub(crate) enum Held {
    Key(Material),
    /// A key of version 2 or 3, whose id anybody can give another key too: programs no longer take one.
    Old,
}

/// A key without what it is signed with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Material {
    pub(crate) id: KeyId,
    pub(crate) fingerprint: Fingerprint,
    /// The seconds since 1970 when it was made.
    pub(crate) made: u32,
    /// Whether it is for an algorithm gpg knows.
    pub(crate) known: bool,
}

impl Material {
    /// What the `body` of a key packet holds. `None` when that is cut off, or of a version nobody knows. What follows the numbers
    /// of the key is no part of it.
    pub(crate) fn read(body: &[u8]) -> Option<Held> {
        let mut rest = Bytes(body);
        let version = rest.byte()?;
        let made = rest.time()?;
        if matches!(version, 2 | 3) {
            return Some(Held::Old);
        }
        let numbers = numbers_of(rest.byte()?);
        match (version, numbers) {
            (4, Some(numbers)) => numbers
                .iter()
                .try_for_each(|number| number.skip(&mut rest))?,
            (4, None) => rest = Bytes(&[]),
            // It says itself how long they are.
            (5, _) => Number::Long.skip(&mut rest)?,
            _ => return None,
        }
        let own = &body[..body.len() - rest.0.len()];
        let fingerprint: Box<[u8]> = if version == 4 {
            let length = u16::try_from(own.len()).ok()?;
            let hash = Sha1::new_with_prefix([0x99]).chain_update(length.to_be_bytes());
            hash.chain_update(own).finalize()[..].into()
        } else {
            let length = u32::try_from(own.len()).ok()?;
            let hash = Sha256::new_with_prefix([0x9A]).chain_update(length.to_be_bytes());
            hash.chain_update(own).finalize()[..].into()
        };
        Some(Held::Key(Self {
            id: KeyId::of(version, &fingerprint)?,
            fingerprint: Fingerprint(fingerprint),
            made,
            known: numbers.is_some(),
        }))
    }
}

/// How something a key or a signature consists of is written.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Number {
    /// After how many bits it has, in two bytes.
    Bits,
    /// After how many bytes it has, in one: the name of a curve, or how a secret is made from what two keys share.
    Short,
    /// The same, in four.
    Long,
}

impl Number {
    pub(crate) fn skip(self, rest: &mut Bytes<'_>) -> Option<()> {
        let size = match self {
            Self::Bits => rest.number(2)?.div_ceil(8),
            Self::Short => rest.number(1)?,
            Self::Long => rest.number(4)?,
        };
        rest.take(size).map(drop)
    }
}

/// What a key for `algorithm` consists of, for those gpg knows: RSA, Kyber, Elgamal and DSA, and the three over
/// curves.
fn numbers_of(algorithm: u8) -> Option<&'static [Number]> {
    use Number::{Bits, Long, Short};
    Some(match algorithm {
        1..=3 => &[Bits, Bits],
        8 => &[Short, Bits, Long],
        16 | 20 => &[Bits, Bits, Bits],
        17 => &[Bits, Bits, Bits, Bits],
        18 => &[Short, Bits, Short],
        19 | 22 => &[Short, Bits],
        _ => return None,
    })
}
