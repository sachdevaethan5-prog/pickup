//! Time-based codes (RFC 6238), and reading what a site hands out to set one up: a setup key, or
//! an `otpauth://totp/...` link. Errors say what's wrong and never repeat what was pasted.

use hmac::{Hmac, KeyInit, Mac};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha1::Sha1;
use sha2::{Sha256, Sha512};
use zeroize::Zeroizing;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Algorithm {
    Sha1,
    Sha256,
    Sha512,
}

/// An account's key and how its site makes codes from it. Not `Debug`: a key is never printed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    #[serde(serialize_with = "secret_out", deserialize_with = "secret_in")]
    secret: Zeroizing<Vec<u8>>,
    algorithm: Algorithm,
    digits: u32,
    /// Seconds one code lasts.
    pub period: u64,
}

fn secret_out<S: Serializer>(secret: &Zeroizing<Vec<u8>>, s: S) -> Result<S::Ok, S::Error> {
    secret.as_slice().serialize(s)
}

fn secret_in<'de, D: Deserializer<'de>>(d: D) -> Result<Zeroizing<Vec<u8>>, D::Error> {
    Vec::deserialize(d).map(Zeroizing::new)
}

fn mac<M: Mac + KeyInit>(key: &[u8], message: &[u8]) -> Vec<u8> {
    let mut m = <M as KeyInit>::new_from_slice(key).expect("HMAC takes any key length");
    m.update(message);
    m.finalize().into_bytes().to_vec()
}

impl Key {
    /// Whether the numbers are ones a code can be made with. Checked for a saved key too.
    pub fn is_usable(&self) -> bool {
        !self.secret.is_empty() && (6..=8).contains(&self.digits) && (1..=86_400).contains(&self.period)
    }

    /// Which code it is at `secs` (Unix time): the next number is the next code.
    pub fn step(&self, secs: u64) -> u64 {
        secs / self.period
    }

    /// Seconds until the next code.
    pub fn left(&self, secs: u64) -> u64 {
        self.period - secs % self.period
    }

    pub fn code(&self, secs: u64) -> String {
        let counter = self.step(secs).to_be_bytes();
        let h = match self.algorithm {
            Algorithm::Sha1 => mac::<Hmac<Sha1>>(&self.secret, &counter),
            Algorithm::Sha256 => mac::<Hmac<Sha256>>(&self.secret, &counter),
            Algorithm::Sha512 => mac::<Hmac<Sha512>>(&self.secret, &counter),
        };
        let at = usize::from(h[h.len() - 1] & 0xf);
        let n = u32::from_be_bytes([h[at], h[at + 1], h[at + 2], h[at + 3]]) & 0x7fff_ffff;
        let width = self.digits as usize;
        format!("{:0width$}", n % 10u32.pow(self.digits))
    }
}

/// The digits in two halves, the way a phone shows them ("482 913").
pub fn spaced(code: &str) -> String {
    let (a, b) = code.split_at(code.len() / 2);
    format!("{a} {b}")
}

/// What was pasted: the key, and what a link says it's for.
#[derive(Clone)]
pub struct Setup {
    pub key: Key,
    pub issuer: Option<String>,
    pub account: Option<String>,
}

pub const NOT_A_KEY: &str = "That isn't a setup key. Copy it again from the site.";
const TOO_SHORT: &str = "That key is too short. Copy all of it from the site.";

/// Base32 (RFC 4648), as sites write it: any case, with spaces, dashes or padding, or none.
fn base32(s: &str) -> Option<Zeroizing<Vec<u8>>> {
    let mut out = Zeroizing::new(Vec::with_capacity(s.len()));
    let (mut held, mut bits) = (0u32, 0);
    let text = s.trim_end_matches(|c: char| c == '=' || c.is_whitespace());
    for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let v = match c.to_ascii_uppercase() {
            c @ 'A'..='Z' => c as u32 - 'A' as u32,
            c @ '2'..='7' => c as u32 - '2' as u32 + 26,
            _ => return None,
        };
        held = (held << 5 | v) & 0xfff;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
        }
    }
    Some(out)
}

fn secret(s: &str) -> Result<Zeroizing<Vec<u8>>, &'static str> {
    let secret = base32(s).ok_or(NOT_A_KEY)?;
    // Sites hand out 10 bytes or more. Much less is half a key, or a code typed by mistake.
    if secret.len() < 8 {
        return Err(TOO_SHORT);
    }
    Ok(secret)
}

/// Read what was pasted. Without a link it's what nearly every site uses: SHA-1, 6 digits, 30 s.
pub fn read(pasted: &str) -> Result<Setup, &'static str> {
    let pasted = pasted.trim();
    let scheme = pasted.split(':').next().unwrap_or_default().to_ascii_lowercase();
    if scheme == "otpauth" {
        return read_link(pasted);
    }
    if scheme == "otpauth-migration" {
        return Err("That's an export from another app. Pickup needs the setup key from the site itself.");
    }
    Ok(Setup {
        key: Key {
            secret: secret(pasted)?,
            algorithm: Algorithm::Sha1,
            digits: 6,
            period: 30,
        },
        issuer: None,
        account: None,
    })
}

/// `otpauth://totp/Issuer:account?secret=...&issuer=...&algorithm=SHA1&digits=6&period=30`
fn read_link(link: &str) -> Result<Setup, &'static str> {
    const BAD: &str = "Pickup can't read that link. Try the setup key instead.";
    let url = tauri::Url::parse(link).map_err(|_| BAD)?;
    match url.host_str().map(str::to_ascii_lowercase).as_deref() {
        Some("totp") => {}
        Some("hotp") => return Err("That site counts its codes instead of timing them. Pickup can't make those."),
        _ => return Err(BAD),
    }
    let (mut key, mut issuer) = (None, None);
    let (mut algorithm, mut digits, mut period) = (Algorithm::Sha1, 6, 30);
    for (name, value) in url.query_pairs() {
        match name.to_ascii_lowercase().as_str() {
            "secret" if key.is_some() => return Err(BAD),
            "secret" => key = Some(secret(&value)?),
            "issuer" => issuer = tidy(&value),
            "algorithm" => {
                algorithm = match value.to_ascii_uppercase().replace('-', "").as_str() {
                    "SHA1" => Algorithm::Sha1,
                    "SHA256" => Algorithm::Sha256,
                    "SHA512" => Algorithm::Sha512,
                    _ => return Err("That site makes its codes in a way Pickup doesn't know."),
                }
            }
            "digits" => digits = value.parse().map_err(|_| BAD)?,
            "period" => period = value.parse().map_err(|_| BAD)?,
            _ => {}
        }
    }
    let key = Key {
        secret: key.ok_or(BAD)?,
        algorithm,
        digits,
        period,
    };
    if !key.is_usable() {
        return Err("That site makes its codes in a way Pickup doesn't know.");
    }
    let label = percent_decode(url.path().trim_start_matches('/'));
    let (before, account) = match label.split_once(':') {
        Some((i, a)) => (tidy(i), tidy(a)),
        None => (None, tidy(&label)),
    };
    Ok(Setup {
        key,
        issuer: issuer.or(before),
        account,
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let hex = |i: usize| b.get(i).and_then(|c| (*c as char).to_digit(16));
    let (mut out, mut i) = (Vec::with_capacity(b.len()), 0);
    while i < b.len() {
        match (b[i], hex(i + 1), hex(i + 2)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A name as it can be shown: one line, nothing invisible, not endless. `None` if that leaves nothing.
pub fn tidy(s: &str) -> Option<String> {
    let s: String = tug_bridge::protocol::printable(s).trim().chars().take(60).collect();
    (!s.is_empty()).then_some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(ascii: &str, algorithm: Algorithm, digits: u32) -> Key {
        Key {
            secret: Zeroizing::new(ascii.as_bytes().to_vec()),
            algorithm,
            digits,
            period: 30,
        }
    }

    const K20: &str = "12345678901234567890";
    const K32: &str = "12345678901234567890123456789012";
    const K64: &str = "1234567890123456789012345678901234567890123456789012345678901234";
    /// `K20` in base32.
    const B20: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    #[test]
    fn matches_every_vector_in_rfc_6238() {
        // Appendix B, all 18.
        for (at, sha1, sha256, sha512) in [
            (59, "94287082", "46119246", "90693936"),
            (1_111_111_109, "07081804", "68084774", "25091201"),
            (1_111_111_111, "14050471", "67062674", "99943326"),
            (1_234_567_890, "89005924", "91819424", "93441116"),
            (2_000_000_000, "69279037", "90698825", "38618901"),
            (20_000_000_000, "65353130", "77737706", "47863826"),
        ] {
            assert_eq!(key(K20, Algorithm::Sha1, 8).code(at), sha1);
            assert_eq!(key(K32, Algorithm::Sha256, 8).code(at), sha256);
            assert_eq!(key(K64, Algorithm::Sha512, 8).code(at), sha512);
            // Fewer digits are the last ones, leading zeros kept.
            assert_eq!(key(K20, Algorithm::Sha1, 6).code(at), sha1[2..]);
            assert_eq!(key(K20, Algorithm::Sha1, 7).code(at), sha1[1..]);
        }
    }

    #[test]
    fn a_code_lasts_its_period() {
        let k = key(K20, Algorithm::Sha1, 6);
        assert_eq!((k.left(0), k.left(29), k.left(30)), (30, 1, 30));
        assert_eq!(k.code(30), k.code(59));
        assert_ne!(k.code(59), k.code(60));
        let slow = Key { period: 60, ..k };
        assert_eq!((slow.step(59), slow.step(60), slow.left(61)), (0, 1, 59));
    }

    #[test]
    fn takes_a_setup_key_however_it_is_written() {
        for written in [
            B20,
            "gezdgnbvgy3tqojqgezdgnbvgy3tqojq",
            "GEZD GNBV GY3T QOJQ GEZD GNBV GY3T QOJQ",
            " gezd-gnbv-gy3t-qojq-gezd-gnbv-gy3t-qojq\r\n",
        ] {
            let s = read(written).ok().unwrap();
            assert_eq!(s.key.secret.as_slice(), K20.as_bytes());
            assert_eq!(s.key.code(59), "287082");
        }
        // Lengths that need padding, with it, without it, and with spaces around it.
        for (text, plain) in [
            ("GEZDGNBVGY3TQOI=", "123456789"),
            ("GEZDGNBVGY3TQOJQGE======", "12345678901"),
        ] {
            for t in [text.to_string(), text.replace('=', ""), text.replace('=', "= ")] {
                assert_eq!(base32(&t).unwrap().as_slice(), plain.as_bytes(), "{plain}");
            }
        }
    }

    #[test]
    fn refuses_what_is_not_a_key_without_repeating_it() {
        for bad in [
            "",
            "482913",
            "GEZDGN",
            "GEZD1NBVGY3TQOJQ",
            "GEZD=GNBVGY3TQOJQ",
            "https://acme.test/setup",
            "otpauth://totp/x",
        ] {
            let e = read(bad).err().unwrap();
            assert!(bad.is_empty() || !e.contains(bad), "{e}");
        }
        assert!(read("otpauth-migration://offline?data=AA")
            .err()
            .unwrap()
            .contains("export"));
    }

    #[test]
    fn reads_a_setup_link() {
        let s = read(&format!(
            "otpauth://totp/Acme%20Co:sam%40acme.test?secret={B20}&issuer=Acme%20Co&algorithm=SHA1&digits=8&period=30"
        ))
        .ok()
        .unwrap();
        assert_eq!(
            (s.issuer.as_deref(), s.account.as_deref()),
            (Some("Acme Co"), Some("sam@acme.test"))
        );
        assert_eq!(s.key.code(59), "94287082");

        // Only the key is required, and the name can come from the label alone.
        let s = read(&format!("OTPAUTH://TOTP/Acme:sam?secret={}", B20.to_lowercase()))
            .ok()
            .unwrap();
        assert_eq!((s.issuer.as_deref(), s.account.as_deref()), (Some("Acme"), Some("sam")));
        assert_eq!(s.key.code(59), "287082");
        let s = read(&format!("otpauth://totp/sam?secret={B20}&period=60&algorithm=sha-256"))
            .ok()
            .unwrap();
        assert_eq!((s.issuer, s.key.period), (None, 60));
        assert_eq!(s.key.algorithm, Algorithm::Sha256);
    }

    #[test]
    fn refuses_links_it_cannot_follow() {
        for bad in [
            format!("otpauth://hotp/Acme:sam?secret={B20}&counter=1"),
            format!("otpauth://totp/Acme:sam?secret={B20}&digits=5"),
            format!("otpauth://totp/Acme:sam?secret={B20}&digits=9"),
            format!("otpauth://totp/Acme:sam?secret={B20}&period=0"),
            format!("otpauth://totp/Acme:sam?secret={B20}&algorithm=MD5"),
            format!("otpauth://totp/Acme:sam?secret={B20}&secret={B20}"),
            "otpauth://totp/Acme:sam".to_string(),
        ] {
            let e = read(&bad)
                .err()
                .unwrap_or_else(|| panic!("took a link it can't follow"));
            assert!(!e.contains(B20));
        }
    }

    #[test]
    fn a_name_from_a_link_is_safe_to_show() {
        let s = read(&format!(
            "otpauth://totp/x?secret={B20}&issuer=Ac%E2%80%AEme%0A{}",
            "a".repeat(90)
        ))
        .ok()
        .unwrap();
        let name = s.issuer.unwrap();
        assert!(name.starts_with("Acmea") && name.chars().count() == 60, "{name}");
    }

    #[test]
    fn spaces_a_code_in_two() {
        assert_eq!(spaced("482913"), "482 913");
        assert_eq!(spaced("4829137"), "482 9137");
        assert_eq!(spaced("48291376"), "4829 1376");
    }
}
