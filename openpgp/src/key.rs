//! A key, its names and its subkeys (RFC 9580, 5.5 and 10.1).

use std::collections::HashMap;
use std::fmt;

use crate::Refused;
use crate::material::{Held, Material};
use crate::packet::{Packet, Tag};
use crate::signature::{Signature, Use};

/// The eight bytes a key is called by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct KeyId(pub(crate) [u8; 8]);

impl KeyId {
    /// Its eight bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    /// The id of the key of this `version` with this `fingerprint`.
    pub(crate) fn of(version: u8, fingerprint: &[u8]) -> Option<Self> {
        let id = match version {
            4 => fingerprint.last_chunk(),
            _ => fingerprint.first_chunk(),
        };
        id.map(|id| Self(*id))
    }
}

/// In hexadecimal digits, as programs write it.
impl fmt::Display for KeyId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hexadecimal(&self.0, f)
    }
}

/// The digest that tells a key from all others: of 20 bytes for one of version 4, of 32 for one of version 5.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Fingerprint(pub(crate) Box<[u8]>);

impl Fingerprint {
    /// Its bytes.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Display for Fingerprint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        hexadecimal(&self.0, f)
    }
}

fn hexadecimal(bytes: &[u8], f: &mut fmt::Formatter<'_>) -> fmt::Result {
    bytes.iter().try_for_each(|byte| write!(f, "{byte:02X}"))
}

/// A key that signs, with what it has signed of itself.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Key {
    /// What it is called by.
    pub id: KeyId,
    /// What tells it from all others.
    pub fingerprint: Fingerprint,
    /// The seconds since 1970 when it was made.
    pub made: u32,
    /// The seconds since 1970 when it ends, if it does.
    pub ends: Option<u64>,
    /// Whether its owner has withdrawn it, and with it all its names and subkeys.
    pub withdrawn: bool,
    /// The names it has signed as its own.
    pub names: Vec<Name>,
    /// The keys it has signed as its own.
    pub subkeys: Vec<Subkey>,
}

/// A name, as `Hong Gildong <gildong@example.org>`: what its owner wrote, in whatever encoding.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Name {
    /// The bytes of it.
    pub text: Vec<u8>,
    /// Whether its owner has withdrawn it.
    pub withdrawn: bool,
}

/// A key under another, which it signs or takes messages for.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct Subkey {
    /// What it is called by.
    pub id: KeyId,
    /// What tells it from all others.
    pub fingerprint: Fingerprint,
    /// The seconds since 1970 when it was made.
    pub made: u32,
    /// The seconds since 1970 when it ends, if it does.
    pub ends: Option<u64>,
    /// Whether its owner has withdrawn it.
    pub withdrawn: bool,
}

/// The keys the `packets` hold: each begins with its own packet. What comes before the first belongs to none.
pub(crate) fn among(packets: &[Packet<'_>]) -> Result<Vec<Key>, Refused> {
    let items: Option<Vec<Item<'_>>> = packets.iter().map(Item::read).collect();
    let (mut found, mut places): (Vec<Signed<'_>>, _) = (Vec::new(), HashMap::new());
    // The key that what comes next belongs to, and the last part of it, by their places.
    let mut at: Option<(usize, usize)> = None;
    for item in items.ok_or(Refused::Content)? {
        match (item, &mut at) {
            (Item::Key(own), at) => {
                *at = own.map(|own| (Signed::place(&mut found, &mut places, own), 0));
            }
            (Item::Part(part), Some((key, last))) => *last = found[*key].place_of(part),
            (Item::Signature(signature), Some((key, last))) => found[*key].sign(*last, signature),
            _ => {}
        }
    }
    Ok(found.iter().filter_map(Signed::key).collect())
}

/// What is in a packet.
enum Item<'a> {
    /// A key, unless it is one nobody can use.
    Key(Option<Material>),
    Part(Part<'a>),
    Signature(Signature),
    Aside,
}

impl<'a> Item<'a> {
    /// `None` when it is cut off, or of a version nobody knows.
    fn read(packet: &Packet<'a>) -> Option<Self> {
        let body = packet.body;
        Some(match packet.tag {
            Tag::Key => Self::Key(match Material::read(body)? {
                Held::Key(own) => Some(own).filter(|own| own.known),
                Held::Old => None,
            }),
            Tag::Subkey => match Material::read(body)? {
                Held::Key(subkey) => Self::Part(Part::Subkey(subkey)),
                // No key of today has one of the old.
                Held::Old => return None,
            },
            Tag::Name => Self::Part(Part::Name(body)),
            Tag::Picture => Self::Part(Part::Picture(body)),
            Tag::Signature => Self::Signature(Signature::read(body)?),
            Tag::Aside => Self::Aside,
        })
    }
}

/// What a key can sign of itself.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Part<'a> {
    Itself,
    Name(&'a [u8]),
    Picture(&'a [u8]),
    Subkey(Material),
}

impl Part<'_> {
    /// Whether a signature for this belongs on it.
    fn takes(&self, of: Use) -> bool {
        match of {
            Use::Key | Use::KeyWithdrawn => *self == Self::Itself,
            Use::Name | Use::NameWithdrawn => matches!(self, Self::Name(_) | Self::Picture(_)),
            Use::Subkey | Use::SubkeyWithdrawn => matches!(self, Self::Subkey(_)),
            Use::Other => false,
        }
    }
}

/// A key and its parts, itself first, each once and with the signatures the key has made on it.
struct Signed<'a> {
    own: Material,
    parts: Vec<(Part<'a>, Vec<Signature>)>,
    /// Where each of the parts is among them: a text can have very many names.
    places: HashMap<Part<'a>, usize>,
}

impl<'a> Signed<'a> {
    /// The place of the key among those `found`, where it is from then on, as `places` has it.
    fn place(found: &mut Vec<Self>, places: &mut HashMap<Material, usize>, own: Material) -> usize {
        *places.entry(own).or_insert_with_key(|own| {
            found.push(Self {
                own: own.clone(),
                parts: vec![(Part::Itself, Vec::new())],
                places: HashMap::from([(Part::Itself, 0)]),
            });
            found.len() - 1
        })
    }

    fn place_of(&mut self, part: Part<'a>) -> usize {
        *self.places.entry(part).or_insert_with_key(|part| {
            self.parts.push((part.clone(), Vec::new()));
            self.parts.len() - 1
        })
    }

    /// Takes the `signature` that comes after the part `last`, when it is the key's own.
    fn sign(&mut self, last: usize, signature: Signature) {
        if signature.by != Some(self.own.id) {
            return;
        }
        // What it says of itself may stand anywhere.
        let on = if Part::Itself.takes(signature.of) {
            0
        } else {
            last
        };
        let (part, signatures) = &mut self.parts[on];
        if part.takes(signature.of) {
            signatures.push(signature);
        }
    }

    /// The key, when it has signed a name or a picture as its own, even if only to withdraw it.
    fn key(&self) -> Option<Key> {
        let names = || {
            let is_name = |part: &Part<'_>| matches!(part, Part::Name(_) | Part::Picture(_));
            self.parts.iter().filter(move |(part, _)| is_name(part))
        };
        if names().all(|(_, signatures)| signatures.is_empty()) {
            return None;
        }
        let (_, itself) = self.parts.first()?;
        let withdrawn = has(itself, Use::KeyWithdrawn);
        // When it ends it says of itself, or else with the name it signed last. gpg does not look behind the first subkey.
        let to_subkeys = |(part, _): &&(Part<'_>, _)| !matches!(part, Part::Subkey(_));
        let before = self.parts.iter().take_while(to_subkeys);
        let on_names = before.filter_map(|(_, signatures)| {
            newest(signatures, &[Use::Name, Use::NameWithdrawn])
                .filter(|signature| signature.of == Use::Name)
        });
        let last = newest(itself, &[Use::Key])
            .filter(|signature| signature.lasts.is_some())
            .or(on_names.max_by_key(|signature| signature.made));
        let ends = |made: u32, signature: &Signature| {
            let lasts = signature.lasts?;
            Some(u64::from(made) + u64::from(lasts))
        };
        let mut key = Key {
            id: self.own.id,
            fingerprint: self.own.fingerprint.clone(),
            made: self.own.made,
            ends: last.and_then(|last| ends(self.own.made, last)),
            withdrawn,
            names: Vec::new(),
            subkeys: Vec::new(),
        };
        for (part, signatures) in &self.parts {
            match part {
                Part::Name(text) => {
                    if let Some(last) = newest(signatures, &[Use::Name, Use::NameWithdrawn]) {
                        key.names.push(Name {
                            text: text.to_vec(),
                            withdrawn: withdrawn || last.of == Use::NameWithdrawn,
                        });
                    }
                }
                Part::Subkey(subkey) => {
                    if let Some(bound) = newest(signatures, &[Use::Subkey]) {
                        key.subkeys.push(Subkey {
                            id: subkey.id,
                            fingerprint: subkey.fingerprint.clone(),
                            made: subkey.made,
                            ends: ends(subkey.made, bound),
                            // Once withdrawn it stays so, whatever is signed later.
                            withdrawn: withdrawn || has(signatures, Use::SubkeyWithdrawn),
                        });
                    }
                }
                Part::Itself | Part::Picture(_) => {}
            }
        }
        Some(key)
    }
}

/// The last of the `signatures` that are for one of these; of those made in the same second the one that comes last.
fn newest<'a>(signatures: &'a [Signature], of: &[Use]) -> Option<&'a Signature> {
    let of_these = signatures.iter().filter(|one| of.contains(&one.of));
    of_these.max_by_key(|one| one.made)
}

fn has(signatures: &[Signature], of: Use) -> bool {
    signatures.iter().any(|one| one.of == of)
}
