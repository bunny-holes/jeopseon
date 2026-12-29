//! A TIFF, of which `ExifTool` makes a new file: here nothing moves, so what stays is compared and not where it is.

use jeopseon_photo::{Error, Kind, strip};

/// A TIFF of one strip with these entries besides those of the picture, whose values follow the picture in their order.
fn tiff(big: bool, more: &[(u16, u16, &[u8])]) -> Vec<u8> {
    let short = |value: u16| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let long = |value: u32| {
        if big {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let mut entries: Vec<(u16, u16, Vec<u8>)> = vec![
        (0x0100, 4, long(4).to_vec()),
        (0x0101, 4, long(2).to_vec()),
        (0x0111, 4, long(8).to_vec()),
        (0x0117, 4, long(8).to_vec()),
    ];
    entries.extend(
        more.iter()
            .map(|(tag, kind, value)| (*tag, *kind, value.to_vec())),
    );
    entries.sort_by_key(|(tag, ..)| *tag);
    // The head, the picture, the list and the values.
    let mut place = 16 + 2 + entries.len() * 12 + 4;
    let mut file = if big {
        b"MM\0*".to_vec()
    } else {
        b"II*\0".to_vec()
    };
    file.extend(long(16));
    file.extend(b"PICTURE!");
    file.extend(short(u16::try_from(entries.len()).expect("few")));
    let mut values = Vec::new();
    for (tag, kind, value) in entries {
        let size = match kind {
            3 => 2,
            4 => 4,
            5 => 8,
            _ => 1,
        };
        file.extend([short(tag), short(kind)].concat());
        file.extend(long(u32::try_from(value.len() / size).expect("short")));
        if value.len() <= 4 {
            let mut inline = value;
            inline.resize(4, 0);
            file.extend(inline);
        } else {
            file.extend(long(u32::try_from(place).expect("near")));
            place += value.len();
            values.extend(value);
        }
    }
    file.extend(long(0));
    file.extend(values);
    file
}

fn has(file: &[u8], what: &[u8]) -> bool {
    file.windows(what.len()).any(|part| part == what)
}

#[test]
fn a_tiff_loses_what_other_programs_wrote() {
    for big in [false, true] {
        let secret: [(u16, u16, &[u8]); 4] = [
            (0x02bc, 1, b"<x:xmpmeta>where I live</x:xmpmeta>"),
            (0x83bb, 4, b"IPTC of me.."),
            (0x8649, 1, b"8BIM what Photoshop knows"),
            (0x8773, 7, b"a profile of colours"),
        ];
        let kept: [(u16, u16, &[u8]); 2] =
            [(0x010f, 2, b"The maker\0"), (0x0131, 2, b"The program\0")];
        let with = tiff(big, &[&secret[..], &kept].concat());
        let stripped = strip(Kind::Tiff, &with).expect("a TIFF");
        assert_eq!(stripped.len(), with.len());
        for (_, _, value) in secret {
            assert!(has(&with, value) && !has(&stripped, value));
        }
        for (_, _, value) in kept {
            assert!(has(&stripped, value));
        }
        assert!(has(&stripped, b"PICTURE!"));
        // The list has the others alone, as if they had never been there.
        let count = [stripped[16], stripped[17]];
        assert_eq!(count, if big { [0, 6] } else { [6, 0] });
        assert_eq!(strip(Kind::Tiff, &stripped).as_ref(), Ok(&stripped));
    }
}

#[test]
fn a_list_of_its_own_goes_with_all_it_leads_to() {
    // GPS: one entry with a value of its own behind it.
    let plain = tiff(false, &[]);
    let at = plain.len() + 12;
    let mut file = tiff(
        false,
        &[(0x8825, 4, &u32::try_from(at).expect("near").to_le_bytes())],
    );
    assert_eq!(file.len(), at);
    file.extend([&[1, 0][..], &[2, 0, 5, 0, 3, 0, 0, 0]].concat());
    file.extend(u32::try_from(at + 18).expect("near").to_le_bytes());
    file.extend([0; 4]);
    file.extend(b"37 deg 30 min at my house");
    let stripped = strip(Kind::Tiff, &file).expect("a TIFF");
    // As much as three fractions take.
    assert!(!has(&stripped, b"37 deg 30 min"));
    assert_eq!(stripped[at..at + 18 + 24], [0; 42]);
    assert_eq!(&stripped[..8], &file[..8]);
}

/// A picture that is said to be where the metadata is stays whole.
#[test]
fn what_the_picture_needs_is_never_overwritten() {
    let mut file = tiff(false, &[(0x02bc, 1, b"AAAAAAAA")]);
    let entry = (0..5)
        .map(|nth| 18 + nth * 12)
        .find(|at| file[*at..at + 2] == [0xbc, 2]);
    let entry = entry.expect("the entry is there");
    file[entry + 8..entry + 12].copy_from_slice(&8_u32.to_le_bytes());
    let stripped = strip(Kind::Tiff, &file).expect("a TIFF");
    assert!(has(&stripped, b"PICTURE!"));
}

#[test]
fn a_tiff_that_is_broken_is_told_so() {
    let whole = tiff(
        false,
        &[
            (0x02bc, 1, b"<x:xmpmeta/>"),
            (0x011a, 5, &[72, 0, 0, 0, 1, 0, 0, 0]),
        ],
    );
    for end in 0..whole.len() - 1 {
        assert_eq!(
            strip(Kind::Tiff, &whole[..end]),
            Err(Error::Broken),
            "{end}"
        );
    }
    for at in 0..whole.len() {
        for byte in [0, 1, 0x7f, 0xff] {
            let mut other = whole.clone();
            other[at] = byte;
            let _ = strip(Kind::Tiff, &other);
        }
    }
    // One list that leads to itself.
    let mut round = tiff(false, &[]);
    let next = 16 + 2 + 4 * 12;
    round[next..next + 4].copy_from_slice(&16_u32.to_le_bytes());
    assert_eq!(strip(Kind::Tiff, &round), Err(Error::Broken));
    assert_eq!(
        strip(Kind::Tiff, b"II+\0\x08\0\0\0\0\0\0\0"),
        Err(Error::Unknown)
    );
}
