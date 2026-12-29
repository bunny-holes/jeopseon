//! Takes out of a photograph what the camera and other programs wrote into it: where and when it was taken, with what, by whom, the small
//! picture of how it looked before it was cut. What it takes to show it stays.
//!
//! ```
//! use jeopseon_photo::{Error, Kind, strip};
//!
//! // What is no photograph, or is broken, is not made into one.
//! assert_eq!(strip(Kind::Jpeg, b"GIF89a"), Err(Error::Broken));
//! ```
//!
//! # What stays
//!
//! Of a JPEG the picture itself, byte by byte, with the segment `Adobe` that tells how its colours are meant, and one piece of EXIF: how large it
//! is, how many bits a dot has and how the colours are sampled, all three as the picture itself says, which way is up, and how many dots there
//! are to an inch or a centimetre. It is laid out as `ExifTool` 13 lays out the same tags. All other segments go, the colour profile too, and all
//! that is behind the picture, as the film some phones put there.
//!
//! Of a TIFF the pictures and the lists of tags they are in, without what leads elsewhere: EXIF, GPS, XMP, IPTC, what Photoshop keeps and the
//! colour profile. `ExifTool` leaves the tags of the picture itself be, so a TIFF still says which program wrote it.
//!
//! # What it is
//!
//! A Rust implementation written here, with no dependency. What it does was found out by asking `ExifTool` 13.59 about files of every kind of segment,
//! and it is held to what that answered. It reads and writes nothing, and takes all that a file says for a claim.

#![forbid(unsafe_code)]

mod jpeg;
mod tags;
mod tiff;

/// What a photograph is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    /// A JPEG.
    Jpeg,
    /// A TIFF, of either order of bytes. One with places of 64 bits, a `BigTIFF`, is [`Error::Unknown`].
    Tiff,
}

/// Why nothing was made of a photograph.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// It is none, it ends too soon, or what it says of itself leads out of it.
    Broken,
    /// It is one of a kind this crate does not take apart.
    Unknown,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Broken => "the photograph is broken",
            Self::Unknown => "the photograph is of a kind that is not known",
        })
    }
}

impl std::error::Error for Error {}

/// The same photograph without what was written into it, but for what it takes to show it.
///
/// # Errors
///
/// When it cannot be told what is in it: then it may hold anything, and is not to be shown to others as it is.
pub fn strip(kind: Kind, photograph: &[u8]) -> Result<Vec<u8>, Error> {
    match kind {
        Kind::Jpeg => jpeg::strip(photograph),
        Kind::Tiff => tiff::strip(photograph),
    }
}
