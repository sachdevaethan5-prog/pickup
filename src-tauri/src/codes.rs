//! One-time codes, for the bridge's `get_latest_code` and `tug code`: a port of `findCode` in
//! `src/lib/codes.ts`. Both are tested against the same cases (`src/lib/codes.cases.json`), so
//! the Feed's Copy code and the `tug` command always agree on what a code is.
//!
//! Anchored on wording ("code", "verification", "OTP", …) so phone numbers, prices, times and
//! order numbers aren't mistaken for codes.

use std::sync::LazyLock;

use fancy_regex::Regex;

/// Words that mean "this message carries a code", in English and the iPhone's other major
/// languages, as whole words (Unicode-aware edges). Mirrors `CUE_WORDS` in `src/lib/codes.ts`.
const CUE_WORDS: &[&str] = &[
    // en
    "code",
    "codes",
    "passcode",
    "passcodes",
    "pass code",
    "verification",
    "verify",
    "otp",
    "one[- ]time",
    "one[- ]time password",
    "2fa",
    "two[- ]factor",
    "security",
    "login",
    "log in",
    "sign[- ]in",
    "pin",
    r"authenticat\p{L}*",
    r"confirm\p{L}*",
    // es, pt
    "código",
    "codigo",
    "verificación",
    "verificação",
    "clave",
    "senha", // fr
    "vérification",
    "vérifier", // de
    "bestätigungscode",
    "sicherheitscode",
    "anmeldecode",
    "verifizierungscode",
    "aktivierungscode",
    "freischaltcode",
    // it
    "codice",
    "verifica", // nl
    "verificatiecode",
    "beveiligingscode",
    "inlogcode",
    "bevestigingscode", // sv, no, da, pl, tr, ru
    "kod",
    "koden",
    "kode",
    "kodu",
    "kodunuz",
    "engångskod",
    "doğrulama",
    "код",
    "кода", // cs, sk, hu, fi, el
    "kód",
    "koodi",
    "koodisi",
    "κωδικός",
    "κωδικό",
];

fn whole_word(words: &[&str]) -> Regex {
    let w = r"[\p{L}\p{N}_]";
    Regex::new(&format!("(?i)(?<!{w})(?:{})(?!{w})", words.join("|"))).expect("the cue words compile")
}

static CUE: LazyLock<Regex> = LazyLock::new(|| whole_word(CUE_WORDS));

/// Cues that are just as common in a mail without a code ("Confirm your booking", "Security
/// update"): enough beside the number itself, not enough in the subject above it. Mirrors `LOOSE` in
/// `src/lib/codes.ts`.
const LOOSE: &[&str] = &[
    "verification",
    "verify",
    "one[- ]time",
    "security",
    "login",
    "log in",
    "sign[- ]in",
    r"authenticat\p{L}*",
    r"confirm\p{L}*",
    "verificación",
    "verificação",
    "vérification",
    "vérifier",
    "verifica",
    "doğrulama",
];

static NAMES_A_CODE: LazyLock<Regex> = LazyLock::new(|| {
    let words: Vec<&str> = CUE_WORDS.iter().copied().filter(|w| !LOOSE.contains(w)).collect();
    whole_word(&words)
});

/// Scripts without spaces between words: matched anywhere (ja, zh, ko).
static CUE_ANYWHERE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"コード|確認コード|認証番号|验证码|驗證碼|校验码|认证码|인증\s?번호|인증\s?코드").expect("compiles")
});

/// Arabic and Hebrew join short words to the front of the next ("الرمز" the code, "בקוד" with the
/// code) and Arabic adds "your" at the end ("رمزك"): the cue word with those, still as a whole word,
/// so "רמזי" (a name) or "קודם" ("before") aren't cues. Mirrors `CUE_AFFIXED` in `src/lib/codes.ts`.
static CUE_AFFIXED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?<!\p{L})(?:(?:وال|بال|فال|لل|ال|و|ب|ل|ف)?(?:رمز|رموز)(?:ك|كم|ه)?|[הבלמו]?קוד(?:ים)?)(?!\p{L})")
        .expect("CUE_AFFIXED compiles")
});

/// 4–8 digits, optionally split once by a dash or space (482-913), or a provider prefix like
/// G-482913. Not part of a longer number, a price, a time or a phone number. (Chinese texts write
/// "127734,5分钟": the comma there ends the code.)
static CANDIDATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?<![A-Za-z0-9_$£€#.:/-])(?:[A-Z]{1,3}-)?([0-9]{3,4}[- ][0-9]{3,4}|[0-9]{4,8})(?![A-Za-z0-9_/]|[.:,-][0-9](?![0-9]?分))",
    )
    .expect("CANDIDATE compiles")
});

/// What's right before or after a number that says it's something else: an order, a zip code, the end
/// of a card, an amount. No "payment is" or "order is": "The code for your payment is 482913".
/// Mirrors `OTHER_BEFORE` and `OTHER_AFTER` in `src/lib/codes.ts`.
static OTHER_BEFORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?<![\p{L}\p{N}_])(?:(?:order|booking|reservation|invoice|ticket|tracking|parcel|case)(?: (?:number|no\.?|nr\.?)(?: is)?)?|(?:zip|postal)(?: code)?(?: is)?|ending(?: in| with)?|(?:deposit|payment|purchase|balance|amount|total|refund)(?: of)?|over)\s$",
    )
    .expect("OTHER_BEFORE compiles")
});
static OTHER_AFTER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)^\s?(?:kr|sek|nok|dkk|usd|eur|gbp|inr|pln|czk|zł|kč|dollars?|euros?|pounds?|[$€£₹])(?![\p{L}\p{N}_])",
    )
    .expect("OTHER_AFTER compiles")
});

/// A number and nothing else, like the text under a "Verification code" title.
static ALONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[A-Z]{1,3}-)?(?:[0-9]{3,4}[- ][0-9]{3,4}|[0-9]{4,8})\.?\s*$").expect("ALONE compiles")
});

/// Phone-number shapes to rule out ("302-555-0173", "(302) 555-0173", "+1 302…").
static PHONE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(\+?[0-9]{1,2}[\s.-]?)?\(?[0-9]{3}\)?[\s.-][0-9]{3}[\s.-][0-9]{4}").expect("PHONE compiles")
});

static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(19|20)[0-9][0-9]$").expect("YEAR compiles"));
static CODE_OR_PIN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)code|pin").expect("compiles"));

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundCode {
    /// What to paste: digits only.
    pub code: String,
    /// As written in the text, and where.
    pub shown: String,
    at: usize,
}

/// The one code in `text`, or `None` (no cue word, no candidate, or several different numbers).
/// Always needs a cue word: a bare number is as likely an order number, a price or a time.
pub fn find_code(text: &str) -> Option<FoundCode> {
    let found = candidates(text);
    // Several numbers and nothing to tell them apart: don't guess.
    let first = found.first()?;
    found.iter().all(|f| f.code == first.code).then(|| first.clone())
}

/// The one code in a notification. A mailed code is often only in the subject, which is the subtitle
/// in Mail, Gmail and Outlook. Each part is read on its own first, so the numbers in a mail's text
/// don't hide the code in its subject, and two parts with different codes are no answer. After that
/// the number and its word may be in different parts, but only when it's clear they belong together.
/// A port of `codeIn` in `src/lib/codes.ts`.
pub fn code_in(title: &str, subtitle: &str, message: &str) -> Option<FoundCode> {
    let mut own: Vec<FoundCode> = [subtitle, title].into_iter().filter_map(find_code).collect();
    if let Some(f) = find_code(message) {
        // Beside a code in the subject, a number in a sentence without the word is an address or the like.
        let mut sentences = message.split(['.', '!', '?', '\n']);
        if own.is_empty() || sentences.any(|s| s.contains(&f.shown) && is_cued(s)) {
            own.insert(0, f);
        }
    }
    if let Some(first) = own.first() {
        return own.iter().all(|f| f.code == first.code).then(|| first.clone());
    }
    let alone = |text| ALONE.is_match(text).unwrap_or(false);
    if alone(message) || alone(subtitle) {
        return find_code(&[title, subtitle, message].join("\n"));
    }
    let heading = if subtitle.is_empty() { title } else { subtitle };
    if !cued_by(&NAMES_A_CODE, heading) {
        return None;
    }
    find_code(&format!("{heading}\n{message}")).filter(|f| f.code.len() >= 6)
}

/// Whether `text` has a word that goes with a code, with or without one.
pub fn is_cued(text: &str) -> bool {
    cued_by(&CUE, text)
}

fn cued_by(words: &Regex, text: &str) -> bool {
    words.is_match(text).unwrap_or(false)
        || CUE_ANYWHERE.is_match(text).unwrap_or(false)
        || CUE_AFFIXED.is_match(text).unwrap_or(false)
}

pub const HIDDEN: &str = "[code hidden]";
/// How far from a number the word may be, so one "code" in a long transcript doesn't hide them all.
const NEAR: usize = 150;

/// `text` with everything that may be a code taken out, or `None` if there's nothing. `around` is
/// what's shown with it. Unlike [`find_code`] it doesn't have to know which number is the code, and 6
/// to 8 digits on their own count without any word, and 4 or 5 when `around` has one.
pub fn hide_codes(text: &str, around: &str) -> Option<String> {
    let digits: String = text.trim().split([' ', '-']).collect();
    let least = if is_cued(around) { 4 } else { 6 };
    if (least..=8).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit()) {
        return Some(HIDDEN.into());
    }
    let mut out = String::new();
    let mut done = 0;
    for f in numbers(text) {
        let edge = |i: usize| (0..=i).rev().find(|i| text.is_char_boundary(*i)).unwrap_or(0);
        let near = &text[edge(f.at.saturating_sub(NEAR))..edge((f.at + f.shown.len() + NEAR).min(text.len()))];
        // A short one can be the number under "Your code".
        let beside = text.chars().count() <= 16 && is_cued(around);
        if beside || is_cued(near) {
            out += &text[done..f.at];
            out += HIDDEN;
            done = f.at + f.shown.len();
        }
    }
    (done > 0).then(|| out + &text[done..])
}

/// Every number that could be the code in `text`, if a word in it says there's one and the words
/// beside the number don't say it's something else.
fn candidates(text: &str) -> Vec<FoundCode> {
    match is_cued(text) {
        true => {
            let mut found = numbers(text);
            found.retain(|f| {
                !OTHER_BEFORE.is_match(&text[..f.at]).unwrap_or(false)
                    && !OTHER_AFTER.is_match(&text[f.at + f.shown.len()..]).unwrap_or(false)
            });
            found
        }
        false => Vec::new(),
    }
}

/// Every number in `text` that looks like a code.
fn numbers(text: &str) -> Vec<FoundCode> {
    let phones: Vec<(usize, usize)> = PHONE.find_iter(text).flatten().map(|m| (m.start(), m.end())).collect();
    let in_phone = |i: usize| phones.iter().any(|&(a, b)| i >= a && i < b);
    let mut found: Vec<FoundCode> = Vec::new();
    for caps in CANDIDATE.captures_iter(text).flatten() {
        let (Some(whole), Some(num)) = (caps.get(0), caps.get(1)) else {
            continue;
        };
        if in_phone(whole.start()) {
            continue;
        }
        let digits: String = num.as_str().chars().filter(char::is_ascii_digit).collect();
        if digits.len() < 4 || digits.len() > 8 {
            continue;
        }
        // A bare year in prose ("since 2019") isn't a code.
        if digits.len() == 4 && YEAR.is_match(&digits).unwrap_or(false) && !CODE_OR_PIN.is_match(text).unwrap_or(false)
        {
            continue;
        }
        found.push(FoundCode {
            code: digits,
            shown: whole.as_str().to_string(),
            at: whole.start(),
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_code_is_left_when_they_are_hidden() {
        for (text, around, left) in [
            ("482 193", "", Some("[code hidden]")),
            ("48219377", "", Some("[code hidden]")),
            ("4821", "Your Acme code", Some("[code hidden]")),
            ("4821", "Your score", None),
            // Not a year here.
            ("2025", "Your code is:", Some("[code hidden]")),
            ("Code: 482 193", "", Some("Code: [code hidden]")),
            (
                "Acme code G-482193, order 77120.",
                "",
                Some("Acme code [code hidden], order [code hidden]."),
            ),
            ("Dinner at 7:30, table 4821", "", None),
            ("+1 (555) 010-0199", "Verify your number", None),
            ("", "code", None),
        ] {
            assert_eq!(hide_codes(text, around).as_deref(), left, "{text}");
        }
        // Only what's near the word goes in a long text.
        let long = format!(
            "The code is 482193. {} We sold 2500 of them.",
            "Nothing at all. ".repeat(40)
        );
        let hidden = hide_codes(&long, "").unwrap();
        assert!(!hidden.contains("482193") && hidden.contains("2500"));
    }

    #[test]
    fn agrees_with_the_shared_cases() {
        let raw = include_str!("../../src/lib/codes.cases.json");
        let v: serde_json::Value = serde_json::from_str(raw).unwrap();
        let cases = v["cases"].as_array().unwrap();
        assert!(cases.len() >= 20);
        for c in cases {
            let text = c["text"].as_str().unwrap();
            let found = find_code(text);
            assert_eq!(found.as_ref().map(|f| f.code.as_str()), c["code"].as_str(), "{text}");
            if let Some(shown) = c.get("shown").and_then(|s| s.as_str()) {
                assert_eq!(found.unwrap().shown, shown, "{text}");
            }
        }
        let notes = v["notifications"].as_array().unwrap();
        assert!(notes.len() >= 15);
        for n in notes {
            let part = |k: &str| n[k].as_str().unwrap();
            let found = code_in(part("title"), part("subtitle"), part("message"));
            assert_eq!(found.as_ref().map(|f| f.code.as_str()), n["code"].as_str(), "{n}");
        }
    }
}
