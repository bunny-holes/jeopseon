//! The text around a block of packets (RFC 9580, 6): two lines, headers, Base64 and a checksum.
//!
//! Ported from GitLab CE 19.6.3 (MIT, `LICENSE-GITLAB`): `lib/gitlab/gpg/packet_guard.rb`, which says how far a text that went
//! through a mail or a web page may be off.

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD;

const BEGIN: &[u8] = b"-----BEGIN PGP PUBLIC KEY BLOCK-----";
const END: &[u8] = b"-----END PGP PUBLIC KEY BLOCK-----";

/// Characters that show nothing, which copying a text brings in: spaces that do not break or have no width, and byte order marks.
const UNSEEN: [&[u8]; 6] = [
    b"\xC2\xA0",
    b"\xE2\x80\x8B",
    b"\xE2\x80\x8C",
    b"\xE2\x80\x8D",
    b"\xE2\x81\xA0",
    b"\xEF\xBB\xBF",
];

/// The bytes in the one armored public key block that `text` is. `None` when it is not one, or its checksum, which it may leave
/// out, is another.
pub(crate) fn public_key(text: &[u8]) -> Option<Vec<u8>> {
    let inside = trim(text).strip_prefix(BEGIN)?.strip_suffix(END)?;
    let mut lines = inside.split(|byte| *byte == b'\n').map(trim_end);
    if !lines.next()?.is_empty() {
        return None;
    }
    let mut body: Vec<u8> = lines
        .skip_while(|line| is_header(line))
        .flatten()
        .copied()
        .filter(|byte| !is_space(*byte))
        .collect();
    drop_unseen(&mut body);
    let checksum = checksum(&body);
    if checksum.is_some() {
        body.truncate(body.len() - 5);
    }
    while body.last() == Some(&b'=') {
        body.pop();
    }
    if body.is_empty() {
        return None;
    }
    let block = STANDARD_NO_PAD.decode(&body).ok()?;
    let sound =
        checksum.is_none_or(|said| said == STANDARD_NO_PAD.encode(crc24(&block)).as_bytes());
    sound.then_some(block)
}

fn is_space(byte: u8) -> bool {
    matches!(byte, b' ' | b'\t'..=b'\r')
}

fn trim(text: &[u8]) -> &[u8] {
    let start = text.iter().position(|byte| !is_space(*byte));
    trim_end(&text[start.unwrap_or(text.len())..])
}

fn trim_end(text: &[u8]) -> &[u8] {
    let end = text.iter().rposition(|byte| !is_space(*byte));
    &text[..end.map_or(0, |last| last + 1)]
}

/// Whether a line is a header, as `Comment: made by hand`.
fn is_header(line: &[u8]) -> bool {
    let Some(colon) = line.iter().position(|byte| *byte == b':') else {
        return false;
    };
    let (name, value) = (&line[..colon], &line[colon + 1..]);
    let named = |byte: &u8| byte.is_ascii_alphanumeric() || *byte == b'-';
    !name.is_empty()
        && name.iter().all(named)
        && (value.is_empty() || value[0] == b' ' && !value.contains(&b'\r'))
}

fn drop_unseen(body: &mut Vec<u8>) {
    let mut kept = 0;
    let mut at = 0;
    while at < body.len() {
        if let Some(unseen) = UNSEEN.iter().find(|unseen| body[at..].starts_with(unseen)) {
            at += unseen.len();
        } else {
            body[kept] = body[at];
            kept += 1;
            at += 1;
        }
    }
    body.truncate(kept);
}

/// The four characters of the checksum after the `=` at the end of `body`, when there is one.
fn checksum(body: &[u8]) -> Option<[u8; 4]> {
    let (_, [equals, said @ ..]) = body.split_last_chunk::<5>()?;
    let of_base64 = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'/');
    (*equals == b'=' && said.iter().all(of_base64)).then_some(*said)
}

fn crc24(bytes: &[u8]) -> [u8; 3] {
    let mut crc: u32 = 0x00B7_04CE;
    for byte in bytes {
        crc ^= u32::from(*byte) << 16;
        for _ in 0..8 {
            crc <<= 1;
            if crc & 0x0100_0000 != 0 {
                crc ^= 0x0186_4CFB;
            }
        }
    }
    let [_, checksum @ ..] = crc.to_be_bytes();
    checksum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A block that holds `bytes`, as `gpg` writes it.
    fn armored(bytes: &[u8]) -> String {
        let body = base64::engine::general_purpose::STANDARD.encode(bytes);
        let sum = STANDARD_NO_PAD.encode(crc24(bytes));
        format!(
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n{body}\n={sum}\n-----END PGP PUBLIC KEY BLOCK-----\n"
        )
    }

    #[test]
    fn what_a_text_goes_through_does_not_matter() {
        let bytes = b"kept as it was made";
        let text = armored(bytes);
        let found = |text: &str| public_key(text.as_bytes());
        assert_eq!(found(&text).as_deref(), Some(&bytes[..]));
        assert_eq!(
            found(&text.replace('\n', "\r\n")).as_deref(),
            Some(&bytes[..])
        );
        assert_eq!(
            found(&format!(" \t\n{text}\n ")).as_deref(),
            Some(&bytes[..])
        );
        let headed = text.replacen("\n\n", "\nVersion: 1\nComment:\nX-Of: it: all\n\n", 1);
        assert_eq!(found(&headed).as_deref(), Some(&bytes[..]));
        assert_eq!(
            found(&text.replacen("\n\n", "\n", 1)).as_deref(),
            Some(&bytes[..])
        );
        let spaced = text.replacen("a2", "a\u{200B}\u{A0}2 ", 1);
        assert_ne!(spaced, text);
        assert_eq!(found(&spaced).as_deref(), Some(&bytes[..]));
        let unsummed: String = text
            .lines()
            .filter(|line| !line.starts_with('='))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(found(&unsummed).as_deref(), Some(&bytes[..]));
    }

    #[test]
    fn a_text_that_is_no_block_has_no_bytes() {
        let text = armored(b"kept as it was made");
        let found = |text: &str| public_key(text.as_bytes());
        for broken in [
            String::new(),
            text.replace("PUBLIC", "PRIVATE"),
            text.replace("-----END", "----END"),
            text.replacen("-----\n\n", "----- Kk\n\n", 1),
            text.replacen("a2", "a3", 1),
            text.replacen("a2", "a!", 1),
            text.replacen("\n=", "\n=A", 1),
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n-----END PGP PUBLIC KEY BLOCK-----".to_owned(),
            "-----BEGIN PGP PUBLIC KEY BLOCK-----\n\nQR==\n-----END PGP PUBLIC KEY BLOCK-----"
                .to_owned(),
        ] {
            assert_eq!(found(&broken), None, "{broken}");
        }
    }
}
