//! What a server checks of a security key or a passkey: the two ceremonies of [WebAuthn Level 3](https://www.w3.org/TR/webauthn-3/), making a
//! key and signing in with it, from the side of whoever people sign in to (the "Relying Party").
//!
//! ```
//! use jeopseon_webauthn::{Asks, Creation, Error, Site};
//!
//! # fn main() {
//! let site = Site::new("https://example.org", "example.org");
//! let asks = Asks { challenge: b"thirty-two random bytes, once.", verified: true };
//! // What the page sends: `JSON.stringify(credential.toJSON())`, or the same written by hand.
//! let made = Creation::from_json("{}").and_then(|creation| site.made(&creation, &asks));
//! assert_eq!(made.err(), Some(Error::Unreadable));
//! # }
//! ```
//!
//! # What it is
//!
//! A Rust implementation written here on `p256` and `rsa`, whose types are not in its API, held to the test vectors of the specification. It draws
//! no random numbers, reads no clock and remembers nothing: whoever asks makes the challenge, takes each for an answer once, and keeps what
//! [`Made`] and [`Used`] say.
//!
//! It asks nobody who made a key: a site that wants no attestation gets none from the browser, or one that a key signs of itself, which is
//! looked at. One with certificates is refused, as nobody here could say whose they are.
//!
//! Keys sign with ES256, PS256 or RS256: what is asked for with [`KINDS`].

#![forbid(unsafe_code)]

mod cbor;
mod key;

use std::fmt;

use base64::Engine as _;
use base64::alphabet::URL_SAFE;
use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};
use serde::Deserialize;
use sha2::{Digest as _, Sha256};

use crate::cbor::Item;
use crate::key::Key;

/// The kinds of signatures that are taken, by their numbers at IANA, which `pubKeyCredParams` asks a browser for: ES256, PS256 and RS256.
pub const KINDS: [i64; 3] = key::KINDS;

/// The most bytes of the id of a key.
const LONGEST_ID: usize = 1023;
/// What `authenticatorData` begins with: the digest of whom the key is for, the flags, and how often it was used.
const HEAD: usize = 32 + 1 + 4;
/// What stands before the id of a new key: what model it is of, and the length of the id.
const MODEL: usize = 16;

/// The flags: somebody was there, it was seen who, the key may be copied, it is, a new one is told, and there is more.
const PRESENT: u8 = 1;
const VERIFIED: u8 = 1 << 2;
const MAY_BE_COPIED: u8 = 1 << 3;
const IS_COPIED: u8 = 1 << 4;
const TELLS_A_KEY: u8 = 1 << 6;
const TELLS_MORE: u8 = 1 << 7;

/// Why something is not taken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Error {
    /// It is not what a browser writes, or a part of it is none.
    Unreadable,
    /// It is of the other ceremony, or of no key.
    Kind,
    /// It answers another challenge.
    Challenge,
    /// It was asked for by a page of somebody else, or within one.
    Origin,
    /// The key is for somebody else.
    Site,
    /// Nobody was there when it was used.
    Absent,
    /// It was not seen who was there, and that is asked for.
    Unverified,
    /// The new key is of a kind that is not asked for, or none.
    Key,
    /// Somebody else says what the key is, or the key says it wrongly.
    Attestation,
    /// The signature is not of this key, or not of this.
    Signature,
    /// It was used as often before: there may be two of it.
    Count,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Unreadable => "the answer of a key that cannot be read",
            Self::Kind => "an answer to something else",
            Self::Challenge => "an answer to another challenge",
            Self::Origin => "a key that was used on another page",
            Self::Site => "a key for somebody else",
            Self::Absent => "a key that nobody touched",
            Self::Unverified => "a key that did not see who used it",
            Self::Key => "a key of a kind that is not taken",
            Self::Attestation => "a key that others vouch for, or that vouches wrongly for itself",
            Self::Signature => "a signature that is not of the key",
            Self::Count => "a key that was used as often before",
        })
    }
}

impl std::error::Error for Error {}

/// Whom people sign in to, as browsers know them.
#[derive(Clone, Debug)]
pub struct Site {
    origin: String,
    /// The digests of whom its keys may be for.
    known: Vec<[u8; 32]>,
}

/// What an answer has to be of.
#[derive(Clone, Copy, Debug)]
pub struct Asks<'a> {
    /// The random bytes the key was asked to sign, thirty-two of them.
    pub challenge: &'a [u8],
    /// Whether the key has to have seen who used it, by a finger, a face or a number: where it is all that is asked for.
    pub verified: bool,
}

/// What `navigator.credentials.create()` came to, as the page sends it.
#[derive(Clone, Debug)]
pub struct Creation {
    answer: Answer,
    attestation: Vec<u8>,
    resident: Option<bool>,
}

/// What `navigator.credentials.get()` came to, as the page sends it.
#[derive(Clone, Debug)]
pub struct Assertion {
    answer: Answer,
    data: Vec<u8>,
    signature: Vec<u8>,
    user: Option<Vec<u8>>,
}

/// What both have.
#[derive(Clone, Debug)]
struct Answer {
    id: Vec<u8>,
    client: Vec<u8>,
}

/// A new key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Made {
    /// By which it is known: up to 1,023 bytes.
    pub id: Vec<u8>,
    /// Its public half, as a `COSE_Key`, to be kept and given back with each answer.
    pub key: Vec<u8>,
    /// How often it was used, where it counts that.
    pub count: u32,
    /// Whether it saw who made it.
    pub verified: bool,
    /// Whether it knows by itself for whom it is, so that nobody has to say who they are: what the browser says of that, when it does (`credProps`).
    pub resident: Option<bool>,
}

/// A key that was used to sign in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Used {
    /// How often it was used now, to be kept in the place of what was.
    pub count: u32,
    /// Whether it saw who used it.
    pub verified: bool,
}

impl Creation {
    /// Reads what `JSON.stringify(credential.toJSON())` writes of a new key.
    ///
    /// # Errors
    ///
    /// [`Error::Unreadable`], or [`Error::Kind`] when it is of no key.
    pub fn from_json(text: &str) -> Result<Self, Error> {
        #[derive(Deserialize)]
        struct Response {
            #[serde(rename = "attestationObject")]
            attestation: Encoded,
        }

        let (answer, Response { attestation }, more) = read(text)?;
        Ok(Self {
            answer,
            attestation: attestation.0,
            resident: more["credProps"]["rk"].as_bool(),
        })
    }

    /// The id that the browser gives it.
    pub fn id(&self) -> &[u8] {
        &self.answer.id
    }
}

impl Assertion {
    /// Reads what `JSON.stringify(credential.toJSON())` writes of a key that was used.
    ///
    /// # Errors
    ///
    /// [`Error::Unreadable`], or [`Error::Kind`] when it is of no key.
    pub fn from_json(text: &str) -> Result<Self, Error> {
        #[derive(Deserialize)]
        struct Response {
            #[serde(rename = "authenticatorData")]
            data: Encoded,
            signature: Encoded,
            #[serde(rename = "userHandle")]
            user: Option<Encoded>,
        }

        let (answer, response, _) = read::<Response>(text)?;
        Ok(Self {
            answer,
            data: response.data.0,
            signature: response.signature.0,
            user: response.user.map(|user| user.0),
        })
    }

    /// The id of the key, by which whoever asks finds what they keep of it.
    pub fn id(&self) -> &[u8] {
        &self.answer.id
    }

    /// The bytes that stood for the user when the key was made (`user.id`), which one that knows for whom it is gives back.
    pub fn user(&self) -> Option<&[u8]> {
        self.user.as_deref()
    }
}

impl Site {
    /// Whom browsers reach at `origin` (`https://git.example.org`, with the port where it is not the usual one), and whose keys are for `domain`: the
    /// name in the origin, or one above it.
    pub fn new(origin: &str, domain: &str) -> Self {
        Self {
            origin: origin.trim_end_matches('/').to_owned(),
            known: vec![Sha256::digest(domain).into()],
        }
    }

    /// The same, which takes keys too that were made for `app`, an address, before there was WebAuthn (its extension `appid`).
    #[must_use]
    pub fn with_app(mut self, app: &str) -> Self {
        self.known.push(Sha256::digest(app).into());
        self
    }

    /// The key that was made, when all of `creation` is right.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong with it.
    pub fn made(&self, creation: &Creation, asks: &Asks<'_>) -> Result<Made, Error> {
        let answer = &creation.answer;
        self.was_asked(&answer.client, "webauthn.create", asks)?;
        let (told, rest) = Item::read(&creation.attestation).ok_or(Error::Unreadable)?;
        let part = |name| told.get(&Item::Text(name));
        let data = part("authData").and_then(Item::bytes);
        let data = data.filter(|_| rest.is_empty()).ok_or(Error::Unreadable)?;
        let (head, more) = Head::read(data)?;
        // Keys of before are taken where they are known, and none is made any more.
        head.is_for(&self.known[..1])?;
        head.is_in_order(asks.verified)?;
        if head.flags & TELLS_A_KEY == 0 {
            return Err(Error::Unreadable);
        }
        let (id, after) = new_id(more).ok_or(Error::Unreadable)?;
        if id != answer.id {
            return Err(Error::Unreadable);
        }
        let (item, more) = Item::read(after).ok_or(Error::Unreadable)?;
        let kept = &after[..after.len() - more.len()];
        head.ends_with(more)?;
        let key = Key::told(&item).ok_or(Error::Key)?;
        vouches(&told, &key, data, &answer.client).ok_or(Error::Attestation)?;
        Ok(Made {
            id: id.to_vec(),
            key: kept.to_vec(),
            count: head.count,
            verified: head.flags & VERIFIED != 0,
            resident: creation.resident,
        })
    }

    /// That the `key`, as [`Made`] had it, was used to sign in, when all of `assertion` is right. `count` is how often it was used before.
    ///
    /// Which key it is whoever asks has found by [`Assertion::id`], and whose it is goes by what they keep, never by what the answer says.
    ///
    /// # Errors
    ///
    /// The first thing that is wrong with it.
    pub fn used(
        &self,
        assertion: &Assertion,
        key: &[u8],
        count: u32,
        asks: &Asks<'_>,
    ) -> Result<Used, Error> {
        let client = &assertion.answer.client;
        self.was_asked(client, "webauthn.get", asks)?;
        let (head, more) = Head::read(&assertion.data)?;
        head.is_for(&self.known)?;
        head.is_in_order(asks.verified)?;
        if head.flags & TELLS_A_KEY != 0 {
            return Err(Error::Unreadable);
        }
        head.ends_with(more)?;
        let key = Key::of(key).ok_or(Error::Key)?;
        if !key.has_signed(&signed(&assertion.data, client), &assertion.signature) {
            return Err(Error::Signature);
        }
        // One that does not count says none each time.
        if (head.count != 0 || count != 0) && head.count <= count {
            return Err(Error::Count);
        }
        Ok(Used {
            count: head.count,
            verified: head.flags & VERIFIED != 0,
        })
    }

    /// Whether what the browser says of itself, `client`, is of the ceremony `kind` on a page of this site, for this challenge.
    fn was_asked(&self, client: &[u8], kind: &str, asks: &Asks<'_>) -> Result<(), Error> {
        #[derive(Deserialize)]
        struct Client {
            #[serde(rename = "type")]
            kind: String,
            challenge: Encoded,
            origin: String,
            #[serde(default, rename = "crossOrigin")]
            is_within: bool,
        }

        let client: Client = serde_json::from_slice(client).map_err(|_| Error::Unreadable)?;
        if client.kind != kind {
            return Err(Error::Kind);
        }
        // Nobody asks with nothing: a site that forgot its challenge takes no answer.
        if asks.challenge.is_empty() || client.challenge.0 != asks.challenge {
            return Err(Error::Challenge);
        }
        if client.origin != self.origin || client.is_within {
            return Err(Error::Origin);
        }
        Ok(())
    }
}

/// What `authenticatorData` begins with.
struct Head<'a> {
    site: &'a [u8],
    flags: u8,
    count: u32,
}

impl<'a> Head<'a> {
    fn read(data: &'a [u8]) -> Result<(Self, &'a [u8]), Error> {
        let (head, rest) = data.split_at_checked(HEAD).ok_or(Error::Unreadable)?;
        let (site, rest_of_head) = head.split_at(32);
        let count = rest_of_head[1..]
            .iter()
            .fold(0, |count, byte| (count << 8) | u32::from(*byte));
        let head = Self {
            site,
            flags: rest_of_head[0],
            count,
        };
        Ok((head, rest))
    }

    /// Whether the key is for one of `known`.
    fn is_for(&self, known: &[[u8; 32]]) -> Result<(), Error> {
        let is_known = known.iter().any(|known| known == self.site);
        is_known.then_some(()).ok_or(Error::Site)
    }

    /// Whether somebody was there, and was seen where that is asked for.
    fn is_in_order(&self, verified: bool) -> Result<(), Error> {
        if self.flags & PRESENT == 0 {
            return Err(Error::Absent);
        }
        if verified && self.flags & VERIFIED == 0 {
            return Err(Error::Unverified);
        }
        // What is copied may be.
        if self.flags & IS_COPIED != 0 && self.flags & MAY_BE_COPIED == 0 {
            return Err(Error::Unreadable);
        }
        Ok(())
    }

    /// Whether `more` is all that the flags say comes at the end: a map of what was asked for beside, or nothing.
    fn ends_with(&self, more: &[u8]) -> Result<(), Error> {
        let is_right = if self.flags & TELLS_MORE == 0 {
            more.is_empty()
        } else {
            matches!(Item::read(more), Some((Item::Map(_), [])))
        };
        is_right.then_some(()).ok_or(Error::Unreadable)
    }
}

/// The id of the new key that `data` tells of, and what comes after it.
fn new_id(data: &[u8]) -> Option<(&[u8], &[u8])> {
    let (_, rest) = data.split_at_checked(MODEL)?;
    let (long, rest) = rest.split_first_chunk::<2>()?;
    let long = usize::from(u16::from_be_bytes(*long));
    rest.split_at_checked(long)
}

/// Looks at who says what the new `key` is, in what was `told` of it: nobody, or the key itself.
fn vouches(told: &Item<'_>, key: &Key, data: &[u8], client: &[u8]) -> Option<()> {
    let statement = told.get(&Item::Text("attStmt"))?;
    match told.get(&Item::Text("fmt"))? {
        Item::Text("none") => matches!(statement, Item::Map(pairs) if pairs.is_empty()),
        Item::Text("packed") => {
            let part = |name| statement.get(&Item::Text(name));
            let is_own = part("x5c").is_none() && part("alg")?.number()? == key.kind();
            is_own && key.has_signed(&signed(data, client), part("sig")?.bytes()?)
        }
        _ => false,
    }
    .then_some(())
}

/// What a key signs.
fn signed(data: &[u8], client: &[u8]) -> Vec<u8> {
    [data, &Sha256::digest(client)].concat()
}

/// Bytes, as the JSON of a page has them: in Base64 with the letters of addresses.
#[derive(Clone, Debug)]
struct Encoded(Vec<u8>);

impl<'de> Deserialize<'de> for Encoded {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        const LETTERS: GeneralPurpose = GeneralPurpose::new(
            &URL_SAFE,
            GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
        );
        let text = String::deserialize(from)?;
        let bytes = LETTERS.decode(text).map_err(serde::de::Error::custom)?;
        Ok(Self(bytes))
    }
}

/// Reads what both ceremonies have, what this one has in its `response`, and what the browser says beside.
fn read<R: for<'de> Deserialize<'de>>(text: &str) -> Result<(Answer, R, serde_json::Value), Error> {
    #[derive(Deserialize)]
    struct Credential<R> {
        id: Encoded,
        #[serde(rename = "rawId")]
        raw_id: Encoded,
        #[serde(rename = "type")]
        kind: String,
        response: R,
        #[serde(default, rename = "clientExtensionResults")]
        more: serde_json::Value,
    }
    #[derive(Deserialize)]
    struct Response<R> {
        #[serde(rename = "clientDataJSON")]
        client: Encoded,
        #[serde(flatten)]
        own: R,
    }

    let read: Credential<Response<R>> =
        serde_json::from_str(text).map_err(|_| Error::Unreadable)?;
    if read.kind != "public-key" {
        return Err(Error::Kind);
    }
    let id = read.raw_id.0;
    if id != read.id.0 || !(1..=LONGEST_ID).contains(&id.len()) {
        return Err(Error::Unreadable);
    }
    let answer = Answer {
        id,
        client: read.response.client.0,
    };
    Ok((answer, read.response.own, read.more))
}
