//! The lists of tags that TIFF is made of, and EXIF as well, which is a TIFF without a picture.

use crate::Error;

/// Which end of a number comes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    Little,
    Big,
}

/// Bytes with places in them, as TIFF counts them: from the first.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Tiff<'a> {
    pub(crate) bytes: &'a [u8],
    pub(crate) order: Order,
}

/// An entry of a list of tags.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Entry {
    pub(crate) tag: u16,
    pub(crate) kind: u16,
    pub(crate) count: u32,
    /// Where its value is, which is within the entry itself when it is short, and how long that is.
    pub(crate) at: usize,
    pub(crate) length: usize,
}

/// How many bytes an entry of a list takes.
pub(crate) const ENTRY: usize = 12;

impl<'a> Tiff<'a> {
    /// What begins with the head of a TIFF, and where its first list is.
    pub(crate) fn read(bytes: &'a [u8]) -> Result<(Self, usize), Error> {
        let order = match bytes.get(..4) {
            Some(b"II*\0") => Order::Little,
            Some(b"MM\0*") => Order::Big,
            Some(b"II+\0" | b"MM\0+") => return Err(Error::Unknown),
            _ => return Err(Error::Broken),
        };
        let tiff = Self { bytes, order };
        let first = tiff.long(4)?;
        Ok((tiff, first))
    }

    pub(crate) fn short(&self, at: usize) -> Result<u16, Error> {
        let two = self
            .bytes
            .get(at..at.saturating_add(2))
            .and_then(|two| two.try_into().ok());
        let two: [u8; 2] = two.ok_or(Error::Broken)?;
        Ok(match self.order {
            Order::Little => u16::from_le_bytes(two),
            Order::Big => u16::from_be_bytes(two),
        })
    }

    fn number(&self, at: usize) -> Result<u32, Error> {
        let four = self
            .bytes
            .get(at..at.saturating_add(4))
            .and_then(|four| four.try_into().ok());
        let four: [u8; 4] = four.ok_or(Error::Broken)?;
        Ok(match self.order {
            Order::Little => u32::from_le_bytes(four),
            Order::Big => u32::from_be_bytes(four),
        })
    }

    /// A number of 32 bits that is a place or a length.
    pub(crate) fn long(&self, at: usize) -> Result<usize, Error> {
        usize::try_from(self.number(at)?).map_err(|_| Error::Broken)
    }

    /// The entries of the list at `at`, and the place of what says where the next list is.
    pub(crate) fn list(&self, at: usize) -> Result<(Vec<Entry>, usize), Error> {
        let count = usize::from(self.short(at)?);
        let first = at + 2;
        let end = first + count * ENTRY;
        if end > self.bytes.len() {
            return Err(Error::Broken);
        }
        let entries = (0..count).map(|nth| self.entry(first + nth * ENTRY));
        Ok((entries.collect::<Result<_, _>>()?, end))
    }

    fn entry(&self, at: usize) -> Result<Entry, Error> {
        let (tag, kind, count) = (self.short(at)?, self.short(at + 2)?, self.number(at + 4)?);
        let size = match kind {
            3 | 8 => 2,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 => 8,
            // Texts, bytes and what nobody knows.
            _ => 1,
        };
        let length = usize::try_from(count)
            .ok()
            .and_then(|count| count.checked_mul(size));
        let length = length.ok_or(Error::Broken)?;
        let at = if length <= 4 {
            at + 8
        } else {
            self.long(at + 8)?
        };
        Ok(Entry {
            tag,
            kind,
            count,
            at,
            length,
        })
    }

    /// The bytes of the value of `entry`.
    pub(crate) fn value(&self, entry: &Entry) -> Result<&'a [u8], Error> {
        let end = entry.at.checked_add(entry.length).ok_or(Error::Broken)?;
        self.bytes.get(entry.at..end).ok_or(Error::Broken)
    }

    /// The one whole number that `entry` says, if it says one, also as digits.
    pub(crate) fn whole(&self, entry: &Entry) -> Option<u32> {
        if entry.kind == 2 {
            let text = str::from_utf8(self.value(entry).ok()?).ok()?;
            return text.trim_end_matches('\0').trim().parse().ok();
        }
        match (entry.kind, entry.count) {
            (1, 1) => self.value(entry).ok()?.first().map(|byte| u32::from(*byte)),
            (3, 1) => self.short(entry.at).ok().map(u32::from),
            (4, 1) => self.number(entry.at).ok(),
            _ => None,
        }
    }

    /// The one fraction that `entry` says, in its smallest terms.
    pub(crate) fn fraction(&self, entry: &Entry) -> Option<(u32, u32)> {
        if entry.kind != 5 {
            return self.whole(entry).map(|whole| (whole, 1));
        }
        if entry.count != 1 {
            return None;
        }
        let over = self.number(entry.at).ok()?;
        let under = self.number(entry.at.checked_add(4)?).ok()?;
        let by = common(over, under).max(1);
        Some((over / by, under / by))
    }
}

/// The largest number that divides both.
fn common(mut one: u32, mut other: u32) -> u32 {
    while other != 0 {
        (one, other) = (other, one % other);
    }
    one
}
