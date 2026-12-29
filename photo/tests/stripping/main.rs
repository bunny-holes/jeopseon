//! What stays of a photograph, held to what `ExifTool` 13.59 left of the same file as `exiftool -IPTC= -XMP= - | exiftool -all= -tagsFromFile @
//! -ResolutionUnit -XResolution -YResolution -YCbCrSubSampling -YCbCrPositioning -BitsPerSample -ImageHeight -ImageWidth -ImageSize -Orientation -`.

mod tiff;

use std::collections::HashMap;

use jeopseon_photo::{Error, Kind, strip};

fn bytes(hex: &str) -> Vec<u8> {
    let digits = hex.as_bytes().chunks(2);
    let byte = |two: &[u8]| u8::from_str_radix(str::from_utf8(two).expect("digits"), 16);
    digits.map(|two| byte(two).expect("two digits")).collect()
}

#[test]
fn a_jpeg_keeps_what_exiftool_keeps() {
    let mut pictures = HashMap::new();
    let mut told = 0;
    for line in include_str!("jpeg.txt").lines().skip(1) {
        let parts: Vec<&str> = line.split('\t').collect();
        if let ["picture", name, tables, scan] = parts[..] {
            pictures.insert(name, (bytes(tables), bytes(scan)));
            continue;
        }
        let [name, picture, before, behind, last, ref left @ ..] = parts[..] else {
            panic!("a line that is none: {line}");
        };
        let (tables, scan) = &pictures[picture];
        let whole = |before: &str, behind: &str| {
            [
                b"\xff\xd8",
                &bytes(before)[..],
                tables,
                &bytes(behind),
                scan,
            ]
            .concat()
        };
        let stripped = strip(Kind::Jpeg, &[whole(before, behind), bytes(last)].concat());
        let expected = match left {
            // It leaves bytes that stand between two segments where they are, and nobody knows what they say. Of a fraction it writes one that is
            // near, with fewer digits: here it is the same one.
            [before, behind] => {
                let before = before.trim_start_matches("616263");
                let same = before.replace("0000fa3f000000e2", "0015a06b00001388");
                Ok(whole(&same, behind))
            }
            _ => Err(Error::Broken),
        };
        assert_eq!(stripped, expected, "{name}");
        told += 1;
    }
    assert_eq!(told, 67);
}

/// Wherever a file ends too soon, and whatever is said in the place of a length, nothing but an error comes of it.
#[test]
fn a_jpeg_that_is_broken_is_told_so() {
    let line = include_str!("jpeg.txt")
        .lines()
        .find(|line| line.starts_with("full\t"));
    let parts: Vec<&str> = line.expect("the case is there").split('\t').collect();
    let picture = include_str!("jpeg.txt")
        .lines()
        .find(|line| line.starts_with("picture\ts"));
    let picture: Vec<&str> = picture.expect("the picture is there").split('\t').collect();
    let whole = [
        bytes("ffd8"),
        bytes(parts[2]),
        bytes(picture[2]),
        bytes(picture[3]),
    ]
    .concat();
    assert!(strip(Kind::Jpeg, &whole).is_ok());
    for end in 0..whole.len() {
        assert_eq!(
            strip(Kind::Jpeg, &whole[..end]),
            Err(Error::Broken),
            "{end}"
        );
    }
    for at in 0..whole.len() {
        for byte in [0, 1, 0x7f, 0xff] {
            let mut other = whole.clone();
            other[at] = byte;
            // It may be another picture, and is never a way out of the file.
            let _ = strip(Kind::Jpeg, &other);
        }
    }
}
