//! What gpg 2.5.24 made of keys when it imported them, against what is read in the same texts. `keys.json` has keys gpg generated,
//! whole and with their packets taken apart, changed or put together anew, each with what `gpg --list-keys` told of it then. The domain in
//! their names was another then: the signatures on them are no longer right, which nothing here looks at.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use jeopseon_openpgp::{Limits, Refused, read};
use serde::Deserialize;

const LIMITS: Limits = Limits {
    text: 1 << 20,
    name: 160,
};

#[derive(Deserialize)]
struct Case {
    text: String,
    keys: Vec<Key>,
    /// Why gpg says something else: it checks signatures.
    unseen: Option<String>,
}

#[derive(Debug, PartialEq, Deserialize)]
struct Key {
    id: String,
    fingerprint: String,
    made: u32,
    ends: Option<u64>,
    withdrawn: bool,
    #[serde(default)]
    names: Vec<Name>,
    #[serde(default)]
    subkeys: Vec<Key>,
}

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
struct Name {
    text: String,
    withdrawn: bool,
}

fn cases() -> anyhow::Result<BTreeMap<String, Case>> {
    Ok(serde_json::from_str(include_str!("keys.json"))?)
}

/// The keys of a text as gpg would list them: none when it refuses it. gpg lists the names in another order.
fn listed(text: &str) -> Vec<Key> {
    let keys = read(text, LIMITS).unwrap_or_default();
    let listed = keys.into_iter().map(|key| {
        let names = key.names.iter().map(|name| Name {
            text: shown(&name.text),
            withdrawn: name.withdrawn,
        });
        let subkeys = key.subkeys.iter().map(|subkey| Key {
            id: subkey.id.to_string(),
            fingerprint: subkey.fingerprint.to_string(),
            made: subkey.made,
            ends: subkey.ends,
            withdrawn: subkey.withdrawn,
            names: Vec::new(),
            subkeys: Vec::new(),
        });
        let mut names: Vec<Name> = names.collect();
        names.sort();
        Key {
            id: key.id.to_string(),
            fingerprint: key.fingerprint.to_string(),
            made: key.made,
            ends: key.ends,
            withdrawn: key.withdrawn,
            names,
            subkeys: subkeys.collect(),
        }
    });
    listed.collect()
}

/// A name as gpg shows it: what is no UTF-8 as `\xE9`.
fn shown(text: &[u8]) -> String {
    let shown = text.utf8_chunks().map(|chunk| {
        let broken = chunk.invalid().iter().map(|byte| format!("\\x{byte:02x}"));
        chunk.valid().to_owned() + &broken.collect::<String>()
    });
    shown.collect()
}

#[test]
fn keys_are_read_as_gpg_reads_them() -> anyhow::Result<()> {
    let mut others = Vec::new();
    for (name, mut case) in cases()? {
        for key in &mut case.keys {
            key.names.sort();
        }
        let listed = listed(&case.text);
        if (listed == case.keys) == case.unseen.is_some() {
            others.push(format!("{name}: {listed:#?}\ngpg: {:#?}", case.keys));
        }
    }
    assert!(others.is_empty(), "{}", others.join("\n\n"));
    Ok(())
}

#[test]
fn a_text_says_why_it_is_refused() -> anyhow::Result<()> {
    let cases = cases()?;
    let of = |name: &str| cases.get(name).map(|case| case.text.as_str());
    let whole = of("default").context("no such case")?;
    let refused = |text: &str, limits| read(text, limits).err();
    assert_eq!(refused(whole, LIMITS), None);
    let short = Limits {
        text: 100,
        ..LIMITS
    };
    assert_eq!(refused(whole, short), Some(Refused::Long));
    let nameless = Limits { name: 10, ..LIMITS };
    assert_eq!(refused(whole, nameless), Some(Refused::Name));
    assert_eq!(refused(&whole[1..], LIMITS), Some(Refused::Armor));
    let cut = of("subkey-cut").context("no such case")?;
    assert_eq!(refused(cut, LIMITS), Some(Refused::Content));
    // A packet that says it has 5 bytes and has 1, one that says it comes in pieces, and a private key.
    let block = |body: &str| {
        format!(
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n{body}\n-----END PGP PUBLIC KEY BLOCK-----"
        )
    };
    assert_eq!(refused(&block("xgUE"), LIMITS), Some(Refused::Packet));
    assert_eq!(refused(&block("xuAE"), LIMITS), Some(Refused::Packet));
    assert_eq!(refused(&block("xQEE"), LIMITS), Some(Refused::Foreign));
    Ok(())
}

/// A text may have as many names as fit into it. Reading them takes longer only as the text is longer.
#[test]
fn very_many_names_are_read_at_once() -> anyhow::Result<()> {
    // The first packet of this one is the key, in the old format with two bytes for its length.
    let cases = cases()?;
    let bodies = cases.values().map(|case| {
        let lines = case.text.lines().skip_while(|line| !line.is_empty());
        let body = lines.take_while(|line| !line.starts_with(['=', '-']));
        STANDARD
            .decode(body.collect::<String>())
            .unwrap_or_default()
    });
    let mut bodies = bodies.filter(|body| body.first() == Some(&0x99));
    let packets = bodies.next().context("no key of the old format")?;
    let [_, high, low, ..] = packets[..] else {
        anyhow::bail!("a key that is cut off");
    };
    let long = 3 + usize::from(u16::from_be_bytes([high, low]));
    let mut many = packets[..long].to_vec();
    for name in 0..60_000 {
        let name = format!("{name:07}");
        many.push(0xCD);
        many.push(u8::try_from(name.len())?);
        many.extend(name.into_bytes());
    }
    let body = STANDARD.encode(many);
    let block = "PGP PUBLIC KEY BLOCK-----";
    let text = format!("-----BEGIN {block}\n\n{body}\n-----END {block}\n");
    let begun = Instant::now();
    // Nobody has signed any of them, so there is no key.
    assert!(read(&text, LIMITS).map_or(true, |keys| keys.is_empty()));
    let took = begun.elapsed();
    assert!(took < Duration::from_secs(5), "{took:?}");
    Ok(())
}
