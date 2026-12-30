//! The packets of a block of public keys (RFC 9580, 4).

use crate::Refused;

/// A packet a public key may have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tag {
    Signature,
    Key,
    Subkey,
    Name,
    /// A picture, or something else that stands for the owner beside the names.
    Picture,
    /// What a program puts between the others for itself: a marker, or how far it trusts the key.
    Aside,
}

impl Tag {
    fn of(number: u8) -> Option<Self> {
        Some(match number {
            2 => Self::Signature,
            6 => Self::Key,
            10 | 12 => Self::Aside,
            13 => Self::Name,
            14 => Self::Subkey,
            17 => Self::Picture,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Packet<'a> {
    pub(crate) tag: Tag,
    pub(crate) body: &'a [u8],
}

/// All packets of `block`. The first that is not as it has to be says why there are none.
pub(crate) fn all(block: &[u8], longest_name: usize) -> Result<Vec<Packet<'_>>, Refused> {
    let mut rest = Bytes(block);
    let mut packets = Vec::new();
    while !rest.0.is_empty() {
        let (number, body) = next(&mut rest).ok_or(Refused::Packet)?;
        let tag = Tag::of(number).ok_or(Refused::Foreign)?;
        if tag == Tag::Name && body.len() > longest_name {
            return Err(Refused::Name);
        }
        packets.push(Packet { tag, body });
    }
    Ok(packets)
}

/// The number of the tag and the body of the packet at the start of `rest`. Lengths that are told piece by piece or not at all are
/// for data only, so a packet that has one is malformed here.
fn next<'a>(rest: &mut Bytes<'a>) -> Option<(u8, &'a [u8])> {
    let head = rest.byte()?;
    if head & 0x80 == 0 {
        return None;
    }
    let (tag, length) = if head & 0x40 == 0 {
        let size = match head & 3 {
            0 => 1,
            1 => 2,
            2 => 4,
            _ => return None,
        };
        ((head >> 2) & 15, rest.number(size)?)
    } else {
        let first = rest.byte()?;
        if (224..255).contains(&first) {
            return None;
        }
        (head & 63, rest.length_after(first)?)
    };
    Some((tag, rest.take(length)?))
}

/// Bytes that are read from the front. What would go past their end is not there.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Bytes<'a>(pub(crate) &'a [u8]);

impl<'a> Bytes<'a> {
    pub(crate) fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(taken)
    }

    pub(crate) fn array<const N: usize>(&mut self) -> Option<&'a [u8; N]> {
        let (taken, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(taken)
    }

    pub(crate) fn byte(&mut self) -> Option<u8> {
        self.array().map(|[byte]| *byte)
    }

    /// Seconds, in four bytes.
    pub(crate) fn time(&mut self) -> Option<u32> {
        self.array().map(|bytes| u32::from_be_bytes(*bytes))
    }

    /// A number of `size` bytes, the greatest first.
    pub(crate) fn number(&mut self, size: usize) -> Option<usize> {
        let taken = self.take(size)?;
        Some(
            taken
                .iter()
                .fold(0, |number, byte| (number << 8) | usize::from(*byte)),
        )
    }

    /// A length of one, two or five bytes, of which `first` is the first.
    pub(crate) fn length_after(&mut self, first: u8) -> Option<usize> {
        match first {
            0..192 => Some(first.into()),
            255 => self.number(4),
            _ => Some(((usize::from(first) - 192) << 8) + self.number(1)? + 192),
        }
    }
}
