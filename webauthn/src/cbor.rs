//! CBOR (RFC 8949) as authenticators write it: every length is said before what has it, and nothing is tagged (CTAP 2, "message encoding").

/// How deep lists and maps may be within one another. Nothing a key says is deeper than four.
const DEEPEST: usize = 8;

/// One item.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Item<'a> {
    Number(i64),
    Bytes(&'a [u8]),
    Text(&'a str),
    List(Vec<Item<'a>>),
    Map(Vec<(Item<'a>, Item<'a>)>),
    /// What there is only one of, or two: `true`, `false`, `null` and the like.
    Simple(u8),
}

impl<'a> Item<'a> {
    /// The item that `bytes` begin with, and what comes after it.
    pub(crate) fn read(bytes: &'a [u8]) -> Option<(Self, &'a [u8])> {
        read(bytes, DEEPEST)
    }

    /// What a map has under `key`. A map that has it twice has nothing: nobody could say which of the two counts.
    pub(crate) fn get(&self, key: &Item<'_>) -> Option<&Item<'a>> {
        let Self::Map(pairs) = self else {
            return None;
        };
        let mut found = pairs.iter().filter(|(name, _)| name == key);
        let (_, value) = found.next()?;
        found.next().is_none().then_some(value)
    }

    pub(crate) fn bytes(&self) -> Option<&'a [u8]> {
        match self {
            Self::Bytes(bytes) => Some(bytes),
            _ => None,
        }
    }

    pub(crate) fn number(&self) -> Option<i64> {
        match self {
            Self::Number(number) => Some(*number),
            _ => None,
        }
    }
}

fn read(bytes: &[u8], deep: usize) -> Option<(Item<'_>, &[u8])> {
    let (&head, rest) = bytes.split_first()?;
    let (kind, short) = (head >> 5, head & 0x1f);
    if kind == 7 {
        // Numbers with a point are none of what a key says.
        return matches!(short, 20..=23).then_some((Item::Simple(short), rest));
    }
    let (size, rest) = size(short, rest)?;
    match kind {
        0 => Some((Item::Number(i64::try_from(size).ok()?), rest)),
        1 => Some((Item::Number(-1 - i64::try_from(size).ok()?), rest)),
        2 | 3 => {
            let (all, rest) = rest.split_at_checked(usize::try_from(size).ok()?)?;
            let item = if kind == 2 {
                Item::Bytes(all)
            } else {
                Item::Text(str::from_utf8(all).ok()?)
            };
            Some((item, rest))
        }
        4 | 5 => {
            let deep = deep.checked_sub(1)?;
            // Each item is a byte at least: more than there are bytes left are not there, and no room is made for them.
            let many = usize::try_from(size)
                .ok()
                .filter(|many| *many <= rest.len())?;
            let mut rest = rest;
            let mut next = || {
                let (item, after) = read(rest, deep)?;
                rest = after;
                Some(item)
            };
            let item = if kind == 4 {
                Item::List((0..many).map(|_| next()).collect::<Option<_>>()?)
            } else {
                let pairs = (0..many).map(|_| Some((next()?, next()?)));
                Item::Map(pairs.collect::<Option<_>>()?)
            };
            Some((item, rest))
        }
        _ => None,
    }
}

/// The number that the five bits `short` of a head tell, or that follows it. A length that is not told has no number.
fn size(short: u8, rest: &[u8]) -> Option<(u64, &[u8])> {
    let more = match short {
        0..=23 => return Some((short.into(), rest)),
        24..=27 => 1 << (short - 24),
        _ => return None,
    };
    let (number, rest) = rest.split_at_checked(more)?;
    let number = number
        .iter()
        .fold(0, |number, byte| (number << 8) | u64::from(*byte));
    Some((number, rest))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(bytes: &[u8]) -> Option<Item<'_>> {
        let (item, rest) = Item::read(bytes)?;
        rest.is_empty().then_some(item)
    }

    #[test]
    fn items_are_read_as_the_rfc_has_them() {
        assert_eq!(of(&[0x17]), Some(Item::Number(23)));
        assert_eq!(of(&[0x19, 0x03, 0xe8]), Some(Item::Number(1000)));
        assert_eq!(of(&[0x39, 0x01, 0x00]), Some(Item::Number(-257)));
        assert_eq!(of(&[0x43, 1, 2, 3]), Some(Item::Bytes(&[1, 2, 3])));
        assert_eq!(of(&[0x62, 0xc3, 0xbc]), Some(Item::Text("ü")));
        assert_eq!(of(&[0xf5]), Some(Item::Simple(21)));
        let map = of(&[0xa2, 0x01, 0x02, 0x20, 0x81, 0x03]).expect("a map");
        assert_eq!(map.get(&Item::Number(1)), Some(&Item::Number(2)));
        assert_eq!(
            map.get(&Item::Number(-1)),
            Some(&Item::List(vec![Item::Number(3)]))
        );
        assert_eq!(map.get(&Item::Number(3)), None);
    }

    #[test]
    fn what_is_not_whole_or_not_told_is_nothing() {
        for bytes in [
            &[][..],
            // Shorter than it says, a text that is none, more items than there are bytes.
            &[0x43, 1, 2],
            &[0x19, 1],
            &[0x62, 0xc3, 0x28],
            &[0x9b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
            &[0xa1, 0x01],
            // A length that is not told, a tag, a number with a point, one that is too great.
            &[0x5f, 0x41, 1, 0xff],
            &[0xc0, 0x00],
            &[0xf9, 0x3c, 0x00],
            &[0x1b, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff],
        ] {
            assert_eq!(of(bytes), None, "{bytes:x?}");
        }
        // As deep as may be, and one deeper.
        assert!(of(&[&[0x81; DEEPEST][..], &[0x00]].concat()).is_some());
        assert_eq!(of(&[&[0x81; DEEPEST + 1][..], &[0x00]].concat()), None);
        // Twice the same name.
        let twice = of(&[0xa2, 0x01, 0x02, 0x01, 0x03]).expect("a map");
        assert_eq!(twice.get(&Item::Number(1)), None);
    }
}
