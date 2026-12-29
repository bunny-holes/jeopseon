//! The two ceremonies, held to the test vectors of the specification (`w3c.json`, WebAuthn Level 3, section 16) and to what an RSA key signs with
//! OpenSSL (`rsa.json`).

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jeopseon_webauthn::{Asks, Assertion, Creation, Error, Made, Site, Used};
use serde_json::{Value, json};

const ORIGIN: &str = "https://example.org";
const DOMAIN: &str = "example.org";

fn hex(text: &Value) -> Vec<u8> {
    let text = text.as_str().expect("a text of digits");
    let digit = |at| u8::from_str_radix(&text[at..at + 2], 16).expect("two digits");
    (0..text.len()).step_by(2).map(digit).collect()
}

fn letters(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

/// What a page sends of a key that was made.
fn creation(id: &[u8], client: &[u8], attestation: &[u8]) -> Result<Creation, Error> {
    let sent = json!({
        "id": letters(id), "rawId": letters(id), "type": "public-key", "authenticatorAttachment": "platform",
        "clientExtensionResults": {"credProps": {"rk": true}},
        "response": {"clientDataJSON": letters(client), "attestationObject": letters(attestation), "transports": ["internal"]},
    });
    Creation::from_json(&sent.to_string())
}

/// What a page sends of a key that was used.
fn assertion(id: &[u8], client: &[u8], data: &[u8], signature: &[u8]) -> Result<Assertion, Error> {
    let sent = json!({
        "id": letters(id), "rawId": letters(id), "type": "public-key", "clientExtensionResults": {},
        "response": {"clientDataJSON": letters(client), "authenticatorData": letters(data), "signature": letters(signature), "userHandle": null},
    });
    Assertion::from_json(&sent.to_string())
}

/// One pair of ceremonies of the specification.
struct Case {
    title: String,
    id: Vec<u8>,
    made: [Vec<u8>; 3],
    used: [Vec<u8>; 4],
}

impl Case {
    fn all() -> Vec<Self> {
        let told: Value =
            serde_json::from_str(include_str!("w3c.json")).expect("the vectors are JSON");
        let told = told.as_array().expect("a list").iter();
        told.map(|case| Self {
            title: case["title"].as_str().unwrap_or_default().to_owned(),
            id: hex(&case["id"]),
            made: ["challenge", "client", "attestation"].map(|name| hex(&case["made"][name])),
            used: ["challenge", "client", "data", "signature"].map(|name| hex(&case["used"][name])),
        })
        .collect()
    }

    fn named(title: &str) -> Self {
        let mut all = Self::all().into_iter();
        all.find(|case| case.title.starts_with(title))
            .expect("one of them")
    }

    fn make(&self, site: &Site, verified: bool) -> Result<Made, Error> {
        let [challenge, client, attestation] = &self.made;
        let asks = Asks {
            challenge,
            verified,
        };
        site.made(&creation(&self.id, client, attestation)?, &asks)
    }

    fn use_it(&self, site: &Site, key: &[u8], count: u32) -> Result<Used, Error> {
        let [challenge, client, data, signature] = &self.used;
        let asks = Asks {
            challenge,
            verified: false,
        };
        site.used(
            &assertion(&self.id, client, data, signature)?,
            key,
            count,
            &asks,
        )
    }

    /// The public half, which is the last of what an attestation tells.
    fn key(&self) -> Vec<u8> {
        let attestation = &self.made[2];
        let at = attestation
            .windows(self.id.len())
            .position(|part| part == self.id);
        attestation[at.expect("the id is in it") + self.id.len()..].to_vec()
    }
}

fn site() -> Site {
    Site::new(ORIGIN, DOMAIN)
}

#[test]
fn the_vectors_of_the_specification_are_taken_as_this_site_would() {
    let site = site();
    let all = Case::all();
    assert_eq!(all.len(), 15);
    for case in all {
        let title = case.title.as_str();
        let (made, used) = (
            case.make(&site, false),
            case.use_it(&site, &case.key(), 0).map(|used| used.count),
        );
        let (not_made, was_used) = match title {
            "ES256 Credential with No Attestation"
            | "ES256 Credential with Self Attestation"
            | "ES256 Credential with very long credential ID" => (None, Ok(0)),
            // Asked for within a page of somebody else.
            _ if title.contains("Origin\"") => (Some(Error::Origin), Err(Error::Origin)),
            _ if ["ES384", "ES512", "Ed25519", "Ed448"]
                .iter()
                .any(|kind| title.contains(kind)) =>
            {
                (Some(Error::Key), Err(Error::Key))
            }
            // Somebody else vouches for these, and the keys are good.
            _ => (Some(Error::Attestation), Ok(0)),
        };
        assert_eq!(made.as_ref().err(), not_made.as_ref(), "{title}");
        assert_eq!(used, was_used, "{title}");
        if let Ok(made) = made {
            assert_eq!(
                (made.id, made.key, made.count, made.resident),
                (case.id.clone(), case.key(), 0, Some(true)),
                "{title}"
            );
        }
    }
}

#[test]
fn a_key_is_for_one_site_and_one_challenge() {
    let case = Case::named("ES256 Credential with No Attestation");
    let key = case.key();
    for (site, error) in [
        (Site::new("https://example.com", DOMAIN), Error::Origin),
        (Site::new("http://example.org", DOMAIN), Error::Origin),
        (Site::new("https://example.org:8443", DOMAIN), Error::Origin),
        (Site::new(ORIGIN, "example.com"), Error::Site),
    ] {
        assert_eq!(case.make(&site, false), Err(error));
        assert_eq!(case.use_it(&site, &key, 0), Err(error));
    }
    // One of before WebAuthn is known by an address. It is used, and none is made so.
    let older = Site::new(ORIGIN, "example.com").with_app(DOMAIN);
    assert!(case.use_it(&older, &key, 0).is_ok());
    assert_eq!(case.make(&older, false), Err(Error::Site));

    let [_, client, data, signature] = &case.used;
    let used = assertion(&case.id, client, data, signature).expect("it can be read");
    for challenge in [&b"another"[..], &[], &case.made[0]] {
        let asks = Asks {
            challenge,
            verified: false,
        };
        assert_eq!(site().used(&used, &key, 0, &asks), Err(Error::Challenge));
    }
    // What answers one ceremony is no answer to the other.
    let [challenge, client, _] = &case.made;
    let other = assertion(&case.id, client, data, signature).expect("it can be read");
    let asks = Asks {
        challenge,
        verified: false,
    };
    assert_eq!(site().used(&other, &key, 0, &asks), Err(Error::Kind));
}

#[test]
fn nothing_of_an_answer_may_be_another() {
    let case = Case::named("ES256 Credential with No Attestation");
    let (site, key) = (site(), case.key());
    let [challenge, client, data, signature] = &case.used;
    let asks = Asks {
        challenge,
        verified: false,
    };
    let taken = |client: &[u8], data: &[u8], signature: &[u8], key: &[u8]| {
        let used = assertion(&case.id, client, data, signature);
        used.and_then(|used| site.used(&used, key, 0, &asks))
    };
    assert!(taken(client, data, signature, &key).is_ok());
    for (what, bytes) in [client, data, signature, &key].into_iter().enumerate() {
        for at in 0..bytes.len() {
            for bit in [1, 0x80] {
                let mut other = bytes.clone();
                other[at] ^= bit;
                let mut all = [client, data, signature, &key];
                all[what] = &other;
                let [client, data, signature, key] = all;
                let answer = taken(client, data, signature, key);
                assert!(answer.is_err(), "{what}, byte {at}: {answer:?}");
            }
        }
        // Nor may something be missing, or be there beside.
        for other in [&bytes[..bytes.len() - 1], &[&bytes[..], &[0]].concat()] {
            let mut all = [&client[..], data, signature, &key];
            all[what] = other;
            let [client, data, signature, key] = all;
            assert!(taken(client, data, signature, key).is_err(), "{what}");
        }
    }
    let other = Case::named("ES256 Credential with Self Attestation").key();
    assert_eq!(
        taken(client, data, signature, &other),
        Err(Error::Signature)
    );
}

#[test]
fn nothing_of_a_new_key_may_be_another() {
    let case = Case::named("ES256 Credential with Self Attestation");
    let (site, [challenge, client, attestation]) = (site(), &case.made);
    let asks = Asks {
        challenge,
        verified: false,
    };
    let taken = |client: &[u8], attestation: &[u8]| {
        creation(&case.id, client, attestation).and_then(|made| site.made(&made, &asks))
    };
    assert!(taken(client, attestation).is_ok());
    for at in 0..attestation.len() {
        let mut other = attestation.clone();
        other[at] ^= 1;
        assert!(taken(client, &other).is_err(), "byte {at}");
        assert!(taken(client, &attestation[..at]).is_err(), "{at} bytes");
    }
    assert!(taken(client, &[&attestation[..], &[0]].concat()).is_err());
    // The browser says another id than the key does.
    let other = creation(b"another", client, attestation).expect("it can be read");
    assert_eq!(site.made(&other, &asks), Err(Error::Unreadable));
}

/// An answer of the RSA key, which was used seven times and saw who used it.
fn of_rsa(kind: &str) -> (Vec<u8>, Assertion, Vec<u8>) {
    let told: Value = serde_json::from_str(include_str!("rsa.json")).expect("it is JSON");
    let own = &told[kind];
    let used = assertion(
        b"rsa",
        &hex(&told["client"]),
        &hex(&told["data"]),
        &hex(&own["signature"]),
    );
    (
        hex(&told["challenge"]),
        used.expect("it can be read"),
        hex(&own["key"]),
    )
}

#[test]
fn an_rsa_key_signs_in_one_of_two_ways() {
    for (kind, other) in [("ps256", "rs256"), ("rs256", "ps256")] {
        let (challenge, used, key) = of_rsa(kind);
        let asks = Asks {
            challenge: &challenge,
            verified: true,
        };
        let taken = Used {
            count: 7,
            verified: true,
        };
        assert_eq!(site().used(&used, &key, 6, &asks), Ok(taken), "{kind}");
        let (.., other) = of_rsa(other);
        let came = site().used(&used, &other, 6, &asks);
        assert_eq!(came, Err(Error::Signature), "{kind}");
        // It says that it was used no more often than it was known to be: there may be two of it.
        for count in [7, 8, u32::MAX] {
            let came = site().used(&used, &key, count, &asks);
            assert_eq!(came, Err(Error::Count), "{kind}, {count}");
        }
        assert!(site().used(&used, &key, 0, &asks).is_ok());
    }
}

#[test]
fn a_key_says_whether_somebody_was_there_and_seen() {
    // This one saw nobody.
    let case = Case::named("ES256 Credential with No Attestation");
    let [challenge, client, data, signature] = &case.used;
    let asks = Asks {
        challenge,
        verified: true,
    };
    let of = |flags: u8| {
        let mut data = data.clone();
        data[32] = flags;
        let used = assertion(&case.id, client, &data, signature);
        site().used(&used.expect("it can be read"), &case.key(), 0, &asks)
    };
    assert_eq!(data[32] & 4, 0);
    assert_eq!(of(data[32]), Err(Error::Unverified));
    assert_eq!(of(4), Err(Error::Absent));
    // One that is copied and may not be.
    assert_eq!(of(1 | 4 | 16), Err(Error::Unreadable));
    // The flags are signed too.
    assert_eq!(of(1 | 4), Err(Error::Signature));
    assert_eq!(case.make(&site(), true).err(), {
        let verified = case.make(&site(), false).expect("it is good").verified;
        (!verified).then_some(Error::Unverified)
    });
}

#[test]
fn what_no_browser_writes_is_not_read() {
    let good = json!({
        "id": "AQI", "rawId": "AQI=", "type": "public-key", "clientExtensionResults": {},
        "response": {"clientDataJSON": "e30", "authenticatorData": "AA", "signature": "AA", "userHandle": "dXNlcg"},
    });
    let read = |edit: &dyn Fn(&mut Value)| {
        let mut sent = good.clone();
        edit(&mut sent);
        Assertion::from_json(&sent.to_string())
    };
    let one = read(&|_| ()).expect("it is as browsers write it");
    assert_eq!((one.id(), one.user()), (&[1, 2][..], Some(&b"user"[..])));
    assert_eq!(
        read(&|sent| sent["type"] = "password".into()).err(),
        Some(Error::Kind)
    );
    let long = letters(&[0; 1024]);
    let edits: [&dyn Fn(&mut Value); 6] = [
        &|sent| sent["rawId"] = "AQM".into(),
        &|sent| (sent["id"], sent["rawId"]) = ("".into(), "".into()),
        &|sent| (sent["id"], sent["rawId"]) = (long.clone().into(), long.clone().into()),
        &|sent| sent["response"]["signature"] = "a+b/".into(),
        &|sent| sent["response"]["signature"] = Value::Null,
        &|sent| sent["response"] = json!({}),
    ];
    for (at, edit) in edits.into_iter().enumerate() {
        assert_eq!(read(edit).err(), Some(Error::Unreadable), "{at}");
    }
    assert!(Assertion::from_json("nothing").is_err() && Creation::from_json("[]").is_err());
}
