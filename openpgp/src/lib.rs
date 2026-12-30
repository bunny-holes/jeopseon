//! What a PGP public key says of itself, read from the text `gpg --armor --export` writes: its id and fingerprint, its names,
//! its subkeys, and when it ends. Without any I/O.
//!
//! **Nothing is proven here.** Of a signature only is looked at who says to have made it, of what, and what it says; not whether it
//! is right. A name is what a key claims for itself. Whoever is to believe it has to ask something that can check signatures.
//!
//! What is taken for a key is what gpg 2.5 takes when it imports one, as far as that can be seen without checking signatures: a key
//! has to be of a kind gpg knows and has to have signed a name of its own, and only what it has signed counts.
//!
//! ```
//! use jeopseon_openpgp::{Limits, Refused, read};
//!
//! let limits = Limits { text: 1 << 20, name: 1024 };
//! assert_eq!(read("no key", limits).err(), Some(Refused::Armor));
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here of the packets of RFC 9580 and RFC 4880 that a public key is made of. It uses `base64`, `sha1` and
//! `sha2`, and none of their types is in this crate's API.
#![forbid(unsafe_code)]

mod armor;
mod key;
mod material;
mod packet;
mod signature;

pub use key::{Fingerprint, Key, KeyId, Name, Subkey};

/// How much a text may hold. Whoever takes texts from strangers sets it.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// The bytes of the text.
    pub text: usize,
    /// The bytes of one name.
    pub name: usize,
}

/// Why a text is no public key block.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Refused {
    /// It is longer than [`Limits::text`].
    #[error("the text is longer than it may be")]
    Long,
    /// It has not the lines around a public key block, or its checksum is another.
    #[error("the text is no armored public key block, or its checksum is wrong")]
    Armor,
    /// A packet ends before it says it does, or has a header that none has.
    #[error("a packet is cut off or malformed")]
    Packet,
    /// A packet holds less than one of its kind does, or is of a version that is not known.
    #[error("what is in a packet is cut off, or of a version that is not known")]
    Content,
    /// A packet belongs to something else.
    #[error("a packet has no place in a public key, as one of a private key")]
    Foreign,
    /// A name is longer than [`Limits::name`].
    #[error("a name is longer than it may be")]
    Name,
}

/// The keys in the armored `text`, in their order. There are none when all of it is sound but nothing in it is a key that can be used.
///
/// # Errors
/// When the text is not a block of packets that belong to public keys.
pub fn read(text: &str, limits: Limits) -> Result<Vec<Key>, Refused> {
    if text.len() > limits.text {
        return Err(Refused::Long);
    }
    let block = armor::public_key(text.as_bytes()).ok_or(Refused::Armor)?;
    let packets = packet::all(&block, limits.name)?;
    key::among(&packets)
}
