//! A TIFF: lists of tags, one for each picture, that lead to all there is. <https://www.itu.int/itudoc/itu-t/com16/tiff-fx/docs/tiff6.pdf>

use std::ops::Range;

use crate::Error;
use crate::tags::{ENTRY, Entry, Order, Tiff};

/// The most lists a file may have: more than anybody has pictures in one.
const MOST: usize = 4096;

/// The tags that lead to more pictures.
const PICTURES: u16 = 0x014a;

/// The tags whose values are lists of their own: EXIF, GPS, and what is meant for other programs.
const LISTS: [u16; 3] = [0x8769, 0x8825, 0xa005];

/// The tags of what other programs keep there: XMP, IPTC, Photoshop with the pictures it is made of, the colour profile, the notes of a camera
/// and a sound.
const OTHERS: [u16; 8] = [
    0x02bc, 0x83bb, 0x8649, 0x935c, 0x8773, 0x927c, 0xc4a5, 0x87ac,
];

/// What a file is left without.
#[derive(Debug, Default)]
struct Gone {
    /// The lists that stay, each with the entries it keeps, in their order.
    lists: Vec<(usize, Vec<usize>)>,
    /// What is overwritten.
    places: Vec<Range<usize>>,
    /// What is needed, which nothing overwrites.
    needed: Vec<Range<usize>>,
}

pub(crate) fn strip(photograph: &[u8]) -> Result<Vec<u8>, Error> {
    let (tiff, first) = Tiff::read(photograph)?;
    let mut gone = Gone::default();
    let mut lists = vec![first];
    let mut seen = Vec::new();
    while let Some(at) = lists.pop() {
        if seen.contains(&at) || seen.len() == MOST {
            return Err(Error::Broken);
        }
        seen.push(at);
        let (entries, next) = tiff.list(at)?;
        if let next @ 1.. = tiff.long(next)? {
            lists.push(next);
        }
        gone.needed.push(at..next + 4);
        let mut kept = Vec::new();
        for (nth, entry) in entries.iter().enumerate() {
            if LISTS.contains(&entry.tag) || OTHERS.contains(&entry.tag) {
                gone.lets_go(&tiff, entry)?;
                continue;
            }
            if entry.tag == PICTURES {
                lists.extend(places(&tiff, entry)?);
            }
            gone.needs(&tiff, entry, &entries)?;
            kept.push(nth);
        }
        if kept.is_empty() {
            return Err(Error::Broken);
        }
        gone.lists.push((at, kept));
    }
    Ok(gone.from(tiff))
}

/// The numbers `entry` holds, each of them a place.
fn places(tiff: &Tiff<'_>, entry: &Entry) -> Result<Vec<usize>, Error> {
    let value = tiff.value(entry)?;
    if !matches!(entry.kind, 4 | 13) {
        return Err(Error::Broken);
    }
    (0..value.len() / 4)
        .map(|nth| tiff.long(entry.at + nth * 4))
        .collect()
}

impl Gone {
    /// What `entry` leads to goes.
    fn lets_go(&mut self, tiff: &Tiff<'_>, entry: &Entry) -> Result<(), Error> {
        if entry.length > 4 {
            tiff.value(entry)?;
            self.places.push(entry.at..entry.at + entry.length);
        }
        if !LISTS.contains(&entry.tag) {
            return Ok(());
        }
        // A list of its own that cannot be read is not looked for: nothing leads to it any more.
        let Ok(at) = tiff.long(entry.at) else {
            return Ok(());
        };
        let Ok((entries, next)) = tiff.list(at) else {
            return Ok(());
        };
        self.places.push(at..(next + 4).min(tiff.bytes.len()));
        for inner in entries.iter().filter(|inner| inner.length > 4) {
            if tiff.value(inner).is_ok() {
                self.places.push(inner.at..inner.at + inner.length);
            }
        }
        // One list may be in another once: what is meant for other programs is in EXIF.
        for inner in entries.iter().filter(|inner| LISTS.contains(&inner.tag)) {
            if let Ok(at) = tiff.long(inner.at)
                && let Ok((entries, next)) = tiff.list(at)
            {
                self.places.push(at..(next + 4).min(tiff.bytes.len()));
                let long = entries.iter().filter(|entry| entry.length > 4);
                let long = long.filter(|entry| tiff.value(entry).is_ok());
                self.places
                    .extend(long.map(|entry| entry.at..entry.at + entry.length));
            }
        }
        Ok(())
    }

    /// The value of `entry` stays, and the parts of a picture it tells the places of.
    fn needs(&mut self, tiff: &Tiff<'_>, entry: &Entry, all: &[Entry]) -> Result<(), Error> {
        /// Tags of places, each with the tag of how long what is there is: strips, tiles and a picture in JPEG.
        const PARTS: [(u16, u16); 3] = [(0x0111, 0x0117), (0x0144, 0x0145), (0x0201, 0x0202)];
        if entry.length > 4 {
            tiff.value(entry)?;
            self.needed.push(entry.at..entry.at + entry.length);
        }
        let Some((_, lengths)) = PARTS.iter().find(|(places, _)| *places == entry.tag) else {
            return Ok(());
        };
        let numbers = |entry: &Entry| -> Result<Vec<usize>, Error> {
            tiff.value(entry)?;
            let count = usize::try_from(entry.count).map_err(|_| Error::Broken)?;
            let numbers = (0..count).map(|nth| match entry.kind {
                3 => tiff.short(entry.at + nth * 2).map(usize::from),
                4 => tiff.long(entry.at + nth * 4),
                _ => Err(Error::Broken),
            });
            numbers.collect()
        };
        let lengths = all.iter().find(|entry| entry.tag == *lengths);
        let lengths = lengths.map(numbers).transpose()?.unwrap_or_default();
        let end = tiff.bytes.len();
        for (nth, at) in numbers(entry)?.into_iter().enumerate() {
            // Without a length it may be anything up to the end.
            let length = lengths.get(nth).copied().unwrap_or(end);
            self.needed
                .push(at.min(end)..at.saturating_add(length).min(end));
        }
        Ok(())
    }

    /// The file `tiff` without all of this.
    fn from(mut self, tiff: Tiff<'_>) -> Vec<u8> {
        let mut stripped = tiff.bytes.to_vec();
        self.needed.sort_unstable_by_key(|needed| needed.start);
        for place in self.places {
            // A file that says of one place that it is both keeps it.
            let mut at = place.start;
            for needed in &self.needed {
                if needed.end <= at || needed.start >= place.end {
                    continue;
                }
                if needed.start > at {
                    stripped[at..needed.start].fill(0);
                }
                at = at.max(needed.end);
            }
            if at < place.end {
                stripped[at..place.end].fill(0);
            }
        }
        for (at, kept) in self.lists {
            let entries = tiff.list(at).map_or(0, |(entries, _)| entries.len());
            let count = u16::try_from(kept.len()).unwrap_or_default();
            let count = match tiff.order {
                Order::Little => count.to_le_bytes(),
                Order::Big => count.to_be_bytes(),
            };
            let (first, end) = (at + 2, at + 2 + entries * ENTRY + 4);
            let next = &tiff.bytes[end - 4..end];
            let mut list = count.to_vec();
            for nth in kept {
                list.extend(&tiff.bytes[first + nth * ENTRY..][..ENTRY]);
            }
            list.extend(next);
            list.resize(end - at, 0);
            stripped[at..end].copy_from_slice(&list);
        }
        stripped
    }
}
