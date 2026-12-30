//! A JPEG: segments that each say how long they are, and between them the picture. <https://www.w3.org/Graphics/JPEG/itu-t81.pdf>, annex B.

use crate::Error;
use crate::tags::Tiff;

/// The bytes that are behind the `ff` of a marker.
const START: u8 = 0xd8;
const END: u8 = 0xd9;
const SCAN: u8 = 0xda;
const COMMENT: u8 = 0xfe;

/// What EXIF in a JPEG begins with.
const EXIF: &[u8] = b"Exif\0\0";

/// What is known of a picture that stays, from the least to the most telling: what is found later takes the place of what was there.
#[derive(Debug, Default)]
struct Known {
    orientation: Option<u16>,
    across: Option<(u32, u32)>,
    down: Option<(u32, u32)>,
    unit: Option<u16>,
    positions: Option<u16>,
}

/// What the picture says of itself where its frame begins.
#[derive(Debug)]
struct Frame {
    bits: u8,
    height: u16,
    width: u16,
    /// How often the first of three colours is sampled for each of the others, across and down.
    sampled: Option<(u16, u16)>,
}

/// A segment: its marker and what it holds.
type Segment<'a> = (u8, &'a [u8]);

pub(crate) fn strip(photograph: &[u8]) -> Result<Vec<u8>, Error> {
    let (segments, picture) = segments(photograph)?;
    let frame = segments
        .iter()
        .find_map(|(marker, holds)| frame(*marker, holds));
    let frame = frame.ok_or(Error::Broken)?;
    let known = known(&segments)?;
    let exif = exif(&frame, &known);
    // It takes the place of the one there was, or comes first.
    let place = segments
        .iter()
        .position(|(marker, holds)| is_exif(*marker, holds));
    let mut stripped = Vec::with_capacity(photograph.len() + exif.len());
    stripped.extend([0xff, START]);
    if place.is_none() {
        stripped.extend(&exif);
    }
    for (nth, (marker, holds)) in segments.iter().enumerate() {
        if place == Some(nth) {
            stripped.extend(&exif);
        }
        if stays(*marker, holds) {
            push(&mut stripped, *marker, holds);
        }
    }
    stripped.extend(picture);
    Ok(stripped)
}

/// The segments of `photograph` up to its picture, and that to its end: what is behind it is left out.
fn segments(photograph: &[u8]) -> Result<(Vec<Segment<'_>>, &[u8]), Error> {
    let mut rest = photograph
        .strip_prefix(&[0xff, START])
        .ok_or(Error::Broken)?;
    let mut segments = Vec::new();
    loop {
        // Bytes that belong to no segment hold what nobody knows. Any number of `ff` may stand before a marker.
        let stray = rest.iter().take_while(|byte| **byte != 0xff).count();
        rest = &rest[stray..];
        let filled = rest.iter().take_while(|byte| **byte == 0xff).count();
        let marker = *rest.get(filled).ok_or(Error::Broken)?;
        if marker == SCAN {
            let picture = &rest[filled - 1..];
            return Ok((segments, &picture[..end(picture)?]));
        }
        // Those that stand alone belong into the picture.
        if matches!(marker, 0 | 1 | 0xd0..=END) {
            return Err(Error::Broken);
        }
        let after = &rest[filled + 1..];
        let length = after
            .first_chunk()
            .map(|two| usize::from(u16::from_be_bytes(*two)));
        let length = length.filter(|length| *length >= 2).ok_or(Error::Broken)?;
        let holds = after.get(2..length).ok_or(Error::Broken)?;
        segments.push((marker, holds));
        rest = &after[length..];
    }
}

/// Where the picture that begins with a scan has its end. More segments and scans may be in it.
fn end(picture: &[u8]) -> Result<usize, Error> {
    let mut at = 0;
    loop {
        let next = picture[at..]
            .iter()
            .position(|byte| *byte == 0xff)
            .ok_or(Error::Broken)?;
        at += next + 1;
        match *picture.get(at).ok_or(Error::Broken)? {
            END => return Ok(at + 1),
            // One that belongs to the data, one that begins it anew, and one more before a marker.
            0 | 1 | 0xd0..=0xd7 => at += 1,
            0xff => {}
            _ => {
                let length = picture.get(at + 1..).and_then(<[u8]>::first_chunk);
                let length = length.map(|two| usize::from(u16::from_be_bytes(*two)));
                at += 1 + length.ok_or(Error::Broken)?;
                if at > picture.len() {
                    return Err(Error::Broken);
                }
            }
        }
    }
}

/// What a segment says of the picture, if it is the one that begins a frame.
fn frame(marker: u8, holds: &[u8]) -> Option<Frame> {
    let begins = matches!(marker, 0xc0..=0xcf) && !matches!(marker, 0xc4 | 0xc8 | 0xcc);
    let [bits, high, low, wide, narrow, colours, rest @ ..] = holds else {
        return None;
    };
    let sampled = |nth: usize| {
        let both = *rest.get(nth * 3 + 1)?;
        Some((u16::from(both >> 4), u16::from(both & 15)))
    };
    let three = || {
        let (first, others) = (sampled(0)?, [sampled(1)?, sampled(2)?]);
        let across = others.iter().map(|(across, _)| *across).min()?;
        let down = others.iter().map(|(_, down)| *down).min()?;
        Some((first.0.checked_div(across)?, first.1.checked_div(down)?))
    };
    begins.then(|| Frame {
        bits: *bits,
        height: u16::from_be_bytes([*high, *low]),
        width: u16::from_be_bytes([*wide, *narrow]),
        sampled: (*colours == 3).then(three).flatten(),
    })
}

fn is_exif(marker: u8, holds: &[u8]) -> bool {
    marker == 0xe1 && holds.starts_with(EXIF)
}

/// Whether a segment belongs to the picture: all do but those of applications and comments, and one of these, which tells how the colours are meant.
fn stays(marker: u8, holds: &[u8]) -> bool {
    match marker {
        0xee => holds.starts_with(b"Adobe"),
        COMMENT | 0xe0..=0xef => false,
        _ => true,
    }
}

/// What the segments say that stays.
fn known(segments: &[Segment<'_>]) -> Result<Known, Error> {
    let mut known = Known::default();
    let of = |wanted: u8| {
        let those = segments.iter().filter(move |(marker, _)| *marker == wanted);
        those.map(|(_, holds)| *holds)
    };
    // The resolution that Photoshop keeps, in the 16 bits before the point, is asked last.
    if let Some(resolution) = of(0xed).find_map(resolution) {
        (known.across, known.down) = (Some((resolution.0, 1)), Some((resolution.1, 1)));
    }
    if let Some([unit, wide, narrow, high, low, ..]) =
        of(0xe0).find_map(|holds| holds.strip_prefix(b"JFIF\0")?.get(2..))
    {
        known.across = Some((u32::from(u16::from_be_bytes([*wide, *narrow])), 1));
        known.down = Some((u32::from(u16::from_be_bytes([*high, *low])), 1));
        // It counts from none, EXIF from one.
        known.unit = Some(u16::from(*unit) + u16::from(*unit < 3));
    }
    let mut found = Known::default();
    for holds in of(0xe1).filter_map(|holds| holds.strip_prefix(EXIF)) {
        // Some programs leave the place of it empty.
        if !holds.is_empty() {
            found.read(holds)?;
        }
    }
    Ok(Known {
        orientation: found.orientation,
        across: found.across.or(known.across),
        down: found.down.or(known.down),
        unit: found.unit.or(known.unit),
        positions: found.positions,
    })
}

impl Known {
    /// Takes what a piece of EXIF says that is not known yet: of the picture itself, and then of the small one beside it.
    fn read(&mut self, exif: &[u8]) -> Result<(), Error> {
        let (tiff, first) = Tiff::read(exif)?;
        let (entries, next) = tiff.list(first)?;
        let mut all = entries;
        if let Ok(next @ 1..) = tiff.long(next)
            && next != first
            && let Ok((small, _)) = tiff.list(next)
        {
            all.extend(small);
        }
        for entry in &all {
            let short = || {
                tiff.whole(entry)
                    .and_then(|whole| u16::try_from(whole).ok())
            };
            match entry.tag {
                0x0112 => self.orientation = self.orientation.or_else(short),
                0x011a => self.across = self.across.or_else(|| tiff.fraction(entry)),
                0x011b => self.down = self.down.or_else(|| tiff.fraction(entry)),
                0x0128 => self.unit = self.unit.or_else(short),
                0x0213 => self.positions = self.positions.or_else(short),
                _ => {}
            }
        }
        Ok(())
    }
}

/// The dots across and down that Photoshop keeps in its own segment.
fn resolution(holds: &[u8]) -> Option<(u32, u32)> {
    let mut rest = holds.strip_prefix(b"Photoshop 3.0\0")?;
    while let Some(after) = rest.strip_prefix(b"8BIM") {
        let (number, after) = after.split_first_chunk::<2>()?;
        // The name, with its length before it, and what holds the value are each filled up to an even length.
        let name = usize::from(*after.first()?) + 1;
        let after = after.get(name.next_multiple_of(2)..)?;
        let (length, after) = after.split_first_chunk::<4>()?;
        let length = usize::try_from(u32::from_be_bytes(*length)).ok()?;
        let value = after.get(..length)?;
        if *number == 0x03ed_u16.to_be_bytes() {
            let whole = |at: usize| {
                Some(u32::from(u16::from_be_bytes(
                    *value.get(at..)?.first_chunk()?,
                )))
            };
            return Some((whole(0)?, whole(8)?));
        }
        rest = after.get(length.next_multiple_of(2)..)?;
    }
    None
}

/// The segment of EXIF that says these.
fn exif(frame: &Frame, known: &Known) -> Vec<u8> {
    const SHORT: u16 = 3;
    const LONG: u16 = 4;
    const FRACTION: u16 = 5;
    let short = |value: u16| [&value.to_be_bytes()[..], &[0, 0]].concat();
    let long = |value: u16| u32::from(value).to_be_bytes().to_vec();
    let fraction = |(over, under): (u32, u32)| [over.to_be_bytes(), under.to_be_bytes()].concat();
    let sampled = |(across, down): (u16, u16)| [across.to_be_bytes(), down.to_be_bytes()].concat();
    let entries = [
        Some((0x0100, LONG, 1, long(frame.width))),
        Some((0x0101, LONG, 1, long(frame.height))),
        Some((0x0102, SHORT, 1, short(u16::from(frame.bits)))),
        known
            .orientation
            .map(|value| (0x0112, SHORT, 1, short(value))),
        known
            .across
            .map(|value| (0x011a, FRACTION, 1, fraction(value))),
        known
            .down
            .map(|value| (0x011b, FRACTION, 1, fraction(value))),
        known.unit.map(|value| (0x0128, SHORT, 1, short(value))),
        frame
            .sampled
            .map(|value| (0x0212, SHORT, 2, sampled(value))),
        Some((0x0213, SHORT, 1, short(known.positions.unwrap_or(1)))),
    ];
    let entries: Vec<(u16, u16, u32, Vec<u8>)> = entries.into_iter().flatten().collect();
    // The list is behind the head, and the values that are too long for it behind that.
    let mut place = 8 + 2 + entries.len() * 12 + 4;
    let count = u16::try_from(entries.len()).unwrap_or_default();
    let mut list = [b"MM\0*\0\0\0\x08", &count.to_be_bytes()[..]].concat();
    let mut values = Vec::new();
    for (tag, kind, count, value) in entries {
        list.extend(tag.to_be_bytes().into_iter().chain(kind.to_be_bytes()));
        list.extend(count.to_be_bytes());
        if value.len() > 4 {
            list.extend(u32::try_from(place).unwrap_or_default().to_be_bytes());
            place += value.len();
            values.extend(value);
        } else {
            list.extend(value);
        }
    }
    let holds = [EXIF, &list, &[0; 4], &values].concat();
    let mut segment = Vec::new();
    push(&mut segment, 0xe1, &holds);
    segment
}

fn push(to: &mut Vec<u8>, marker: u8, holds: &[u8]) {
    // What was read of a file was no longer, and what is made here is short.
    let length = u16::try_from(holds.len() + 2).unwrap_or(u16::MAX);
    to.extend([0xff, marker]);
    to.extend(length.to_be_bytes());
    to.extend(holds);
}
