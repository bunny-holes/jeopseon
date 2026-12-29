//! The public half of a key, as it is told and kept: a `COSE_Key` (RFC 9052).

use p256::ecdsa;
use p256::ecdsa::signature::Verifier as _;
use rsa::sha2::Sha256;
use rsa::{BoxedUint, pkcs1v15, pss};

use crate::cbor::Item;

/// The kinds of signatures, by their numbers at IANA, in the order they are asked for: ES256, PS256 and RS256.
pub(crate) const KINDS: [i64; 3] = [ES256, PS256, RS256];
const ES256: i64 = -7;
const PS256: i64 = -37;
const RS256: i64 = -257;

/// The bytes of a point of P-256 with both its numbers, and what they begin with.
const POINT: usize = 65;
const WHOLE: u8 = 4;
/// The fewest bytes of the modulus of an RSA key: nobody makes shorter ones for this.
const SHORTEST: usize = 256;

/// The public half of a key.
#[derive(Clone, Debug)]
pub(crate) enum Key {
    Curve(ecdsa::VerifyingKey),
    Rsa {
        key: rsa::PublicKey,
        /// Whether it signs as RSASSA-PSS has it, and not as PKCS #1 v1.5 does.
        is_pss: bool,
    },
}

impl Key {
    /// The key that `kept` is all of. Before it was a `COSE_Key`, programs kept the bare point of it.
    pub(crate) fn of(kept: &[u8]) -> Option<Self> {
        if kept.len() == POINT && kept[0] == WHOLE {
            return Self::on_curve(kept);
        }
        let (item, rest) = Item::read(kept)?;
        if rest.is_empty() {
            Self::told(&item)
        } else {
            None
        }
    }

    /// The key of a map of its parts.
    pub(crate) fn told(item: &Item<'_>) -> Option<Self> {
        let part = |name| item.get(&Item::Number(name));
        let kind = part(1)?.number()?;
        match (kind, part(3)?.number()?) {
            // An elliptic curve, and P-256 among them.
            (2, ES256) if part(-1)?.number()? == 1 => {
                let (x, y) = (part(-2)?.bytes()?, part(-3)?.bytes()?);
                (x.len() == 32 && y.len() == 32)
                    .then(|| [&[WHOLE], x, y].concat())
                    .and_then(|point| Self::on_curve(&point))
            }
            (3, signs @ (PS256 | RS256)) => {
                let (modulus, exponent) = (part(-1)?.bytes()?, part(-2)?.bytes()?);
                if modulus.len() < SHORTEST || exponent.len() > 8 {
                    return None;
                }
                let number = BoxedUint::from_be_slice_vartime;
                let key = rsa::PublicKey::new(number(modulus), number(exponent)).ok()?;
                let is_pss = signs == PS256;
                Some(Self::Rsa { key, is_pss })
            }
            _ => None,
        }
    }

    /// A point that is not on the curve is no key.
    fn on_curve(point: &[u8]) -> Option<Self> {
        let key = ecdsa::VerifyingKey::from_sec1_bytes(point).ok()?;
        Some(Self::Curve(key))
    }

    /// The number of the kind of its signatures.
    pub(crate) fn kind(&self) -> i64 {
        match self {
            Self::Curve(_) => ES256,
            Self::Rsa { is_pss: true, .. } => PS256,
            Self::Rsa { .. } => RS256,
        }
    }

    /// Whether `signature` is its own of `signed`.
    pub(crate) fn has_signed(&self, signed: &[u8], signature: &[u8]) -> bool {
        match self {
            Self::Curve(key) => ecdsa::Signature::from_der(signature)
                .is_ok_and(|signature| key.verify(signed, &signature).is_ok()),
            Self::Rsa { key, is_pss: true } => {
                let key = pss::VerifyingKey::<Sha256>::new(key.clone());
                pss::Signature::try_from(signature)
                    .is_ok_and(|signature| key.verify(signed, &signature).is_ok())
            }
            Self::Rsa { key, .. } => {
                let key = pkcs1v15::VerifyingKey::<Sha256>::new(key.clone());
                pkcs1v15::Signature::try_from(signature)
                    .is_ok_and(|signature| key.verify(signed, &signature).is_ok())
            }
        }
    }
}
