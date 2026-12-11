//! TXT properties: the `key=value` pairs a service says about itself (RFC 6763, section 6).

use super::Error;

/// The TXT properties of a service: `key=value` pairs of text, in order.
///
/// A key is one or more printable ASCII characters other than `=`, and appears once whatever its case. A value is text
/// with no control characters. A pair, written `key=value`, is at most 255 bytes. Keys are compared without regard to
/// ASCII case, as DNS-SD compares them.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Txt(Vec<(String, String)>);

impl Txt {
    /// A pair is written after one length byte.
    const PAIR_MAX_BYTES: usize = 255;

    /// The properties `pairs` gives, in its order. `Txt::default()` has none.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] when a key or value breaks a rule above, or a key comes twice.
    pub fn new<K, V>(pairs: impl IntoIterator<Item = (K, V)>) -> Result<Self, Error>
    where
        K: Into<String>,
        V: Into<String>,
    {
        let mut txt = Self::default();
        for (key, value) in pairs {
            let (key, value) = (key.into(), value.into());
            check(&key, &value)?;
            if txt.get(&key).is_some() {
                return Err(Error::Invalid("a TXT key comes once, whatever its case"));
            }
            txt.0.push((key, value));
        }
        Ok(txt)
    }

    /// The value of `key`, whatever its case, or `None` when there is no such key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(own, _)| own.eq_ignore_ascii_case(key))
            .map(|(_, value)| value.as_str())
    }

    /// The pairs, in order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.0
            .iter()
            .map(|(key, value)| (key.as_str(), value.as_str()))
    }

    /// The properties a record claims, or `None` when one breaks a rule and the record is dropped. As RFC 6763 says
    /// (section 6.4), a pair with an empty key is skipped and only the first pair of a key counts; a key with no `=`
    /// reads as an empty value.
    pub(super) fn from_claim<'a>(
        pairs: impl IntoIterator<Item = (&'a str, Option<&'a [u8]>)>,
    ) -> Option<Self> {
        let mut txt = Self::default();
        for (key, value) in pairs {
            if key.is_empty() || txt.get(key).is_some() {
                continue;
            }
            let value = std::str::from_utf8(value.unwrap_or_default()).ok()?;
            check(key, value).ok()?;
            txt.0.push((key.to_owned(), value.to_owned()));
        }
        Some(txt)
    }
}

fn check(key: &str, value: &str) -> Result<(), Error> {
    let printable = |b: u8| (b' '..=b'~').contains(&b) && b != b'=';
    if key.is_empty() || !key.bytes().all(printable) {
        return Err(Error::Invalid(
            "a TXT key is one or more printable ASCII characters other than `=`",
        ));
    }
    if value.chars().any(char::is_control) {
        return Err(Error::Invalid("a TXT value has no control characters"));
    }
    if key.len() + 1 + value.len() > Txt::PAIR_MAX_BYTES {
        return Err(Error::Invalid(
            "a TXT pair, `key=value`, is at most 255 bytes",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pairs_keep_their_order_and_are_read_by_key_in_any_case() {
        let txt = Txt::new([("id", "3f9a"), ("Version", "1.2"), ("empty", "")])
            .expect("the pairs keep the rules");

        assert_eq!(
            txt.iter().collect::<Vec<_>>(),
            [("id", "3f9a"), ("Version", "1.2"), ("empty", "")]
        );
        assert_eq!(txt.get("ID"), Some("3f9a"));
        assert_eq!(txt.get("version"), Some("1.2"));
        assert_eq!(txt.get("empty"), Some(""));
        assert_eq!(txt.get("missing"), None);
    }

    #[test]
    fn a_pair_of_255_bytes_is_taken_and_one_more_is_not() {
        assert!(Txt::new([("k", "a".repeat(253))]).is_ok());
        assert!(matches!(
            Txt::new([("k", "a".repeat(254))]),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn a_pair_that_breaks_a_rule_is_refused() {
        for (key, value) in [
            ("", "x"),
            ("a=b", "x"),
            ("ключ", "x"),
            ("tab\t", "x"),
            ("k", "line\nbreak"),
            ("k", "nul\0"),
            ("k", "escape\u{1b}[31m"),
        ] {
            assert!(
                matches!(Txt::new([(key, value)]), Err(Error::Invalid(_))),
                "{key:?}={value:?} was taken"
            );
        }
    }

    #[test]
    fn a_key_given_twice_in_any_case_is_refused() {
        assert!(matches!(
            Txt::new([("id", "1"), ("ID", "2")]),
            Err(Error::Invalid(_))
        ));
    }

    #[test]
    fn a_claim_keeps_the_first_pair_of_a_key_skips_empty_keys_and_reads_a_bare_key_as_empty() {
        let claimed = Txt::from_claim([
            ("id", Some(&b"1"[..])),
            ("ID", Some(&b"2"[..])),
            ("", Some(&b"x"[..])),
            ("flag", None),
        ]);

        assert_eq!(
            claimed,
            Some(Txt::new([("id", "1"), ("flag", "")]).expect("the pairs keep the rules"))
        );
    }

    #[test]
    fn a_claim_with_a_pair_that_breaks_a_rule_is_dropped() {
        let long = "a".repeat(300);
        for (key, value) in [
            ("k", &[0xff_u8][..]),
            ("k", &b"escape\x1b[31m"[..]),
            ("k", &b"line\nbreak"[..]),
            ("ключ", &b"x"[..]),
            ("k", long.as_bytes()),
        ] {
            assert_eq!(
                Txt::from_claim([("id", Some(&b"1"[..])), (key, Some(value))]),
                None,
                "{key:?}={value:?} was taken"
            );
        }
    }
}
