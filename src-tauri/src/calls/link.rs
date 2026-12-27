//! `pickup:call?number=...&name=...&place=...`: a click on a number in the CRM brings Pickup up with the
//! question whether to call it. Only a click on Call dials.
//!
//! `pickup:call?request=<uuid>`: the CRM asked that question already. The link says nothing about whom to
//! call. Pickup asks the CRM it's connected to what this id stands for, and dials what that one says.
//!
//! Any web page can open one too. So a number is taken only if it's a plain one, its name and place are short
//! plain text, shown until Pickup knows better itself, and an id the CRM doesn't know calls nobody. The
//! installer has Windows open these links here (windows/hooks.nsh).

use serde_json::Value;
use windows::core::HSTRING;
use windows::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};

use crate::autostart::{points_at, Hive, Registry, WinRegistry};
use crate::map::address::normalize;
use crate::phone_link::is_plain_number;
use crate::text::is_invisible;

/// Windows starts `pickup.exe --link "<the link>"`. With this in front, nothing inside the link can be
/// taken for one of Pickup's own switches.
pub const ARG: &str = "--link";
const LONGEST: usize = 1_000;
const LONGEST_NAME: usize = 60;
/// Nobody's CRM has these, and a web page shouldn't bring them up.
const EMERGENCY: [&str; 4] = ["911", "112", "999", "000"];
/// Written by the installer, for this user.
const KEY: &str = r"Software\Classes\pickup";
const COMMAND_KEY: &str = r"Software\Classes\pickup\shell\open\command";

/// The call a link asks for.
#[derive(Debug, Clone, PartialEq)]
pub struct Wanted {
    /// As it's dialed.
    pub number: String,
    pub name: Option<String>,
    pub place: Option<String>,
}

/// What a link is for.
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    /// Show the card with this number.
    Card(Wanted),
    /// Ask the CRM what this id stands for, and call that.
    Request(String),
    /// It was meant to be a request, and isn't one.
    BadRequest,
}

/// The call the CRM has for an id.
#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub number: String,
    pub name: Option<String>,
    pub place: Option<String>,
    /// Its sound goes to this PC, or stays on the iPhone.
    pub laptop: bool,
}

/// The CRM's answer about an id. `None` for one that isn't a call to make.
pub fn asked_for(answer: &Value) -> Option<Asked> {
    let text = |key: &str| answer.get(key).and_then(Value::as_str);
    Some(Asked {
        number: dialable(text("number")?)?,
        name: text("name").and_then(plain),
        place: text("place").and_then(plain),
        laptop: match text("where")? {
            "laptop" => true,
            "phone" => false,
            _ => return None,
        },
    })
}

/// Whether a launch was for a link, and what that asks for. `Some(None)`: a link that isn't one
/// Pickup takes.
pub fn asked<S: AsRef<str>>(args: &[S]) -> Option<Option<Link>> {
    let args: Vec<&str> = args.iter().map(AsRef::as_ref).collect();
    match args[..] {
        [_, ARG, link] => Some(read(link)),
        // More than the one argument Windows gives: somebody got a quote into it.
        [_, ARG, ..] => Some(None),
        _ => None,
    }
}

fn read(link: &str) -> Option<Link> {
    if link.len() > LONGEST {
        return None;
    }
    let url = tauri::Url::parse(link).ok()?;
    // "pickup:call" and "pickup://call" are the same to whoever writes a link.
    let what = url.host_str().unwrap_or_else(|| url.path());
    if url.scheme() != "pickup" || what != "call" {
        return None;
    }
    // One id and nothing beside it. Never a card instead: that would be another call than the one asked for.
    if url.query_pairs().any(|(key, _)| key == "request") {
        let mut all = url.query_pairs();
        return match (all.next(), all.next()) {
            (Some((_, id)), None) if is_uuid(&id) => Some(Link::Request(id.to_ascii_lowercase())),
            _ => Some(Link::BadRequest),
        };
    }
    let mut numbers = url.query_pairs().filter(|(key, _)| key == "number");
    let (_, raw) = numbers.next()?;
    if numbers.next().is_some() {
        return None;
    }
    let text = |key: &str| {
        let (_, text) = url.query_pairs().find(|(k, _)| k == key)?;
        plain(&text)
    };
    Some(Link::Card(Wanted {
        number: dialable(&raw)?,
        name: text("name"),
        place: text("place"),
    }))
}

fn is_uuid(id: &str) -> bool {
    let parts: Vec<&str> = id.split('-').collect();
    parts.iter().map(|p| p.len()).eq([8, 4, 4, 4, 12]) && parts.concat().bytes().all(|b| b.is_ascii_hexdigit())
}

/// One short line without anything that could make it look like something else.
fn plain(text: &str) -> Option<String> {
    let seen: String = text.chars().filter(|c| !is_invisible(*c)).collect();
    let words: Vec<&str> = seen.split(|c: char| c.is_whitespace() || c.is_control()).collect();
    let line = words
        .into_iter()
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    Some(line.chars().take(LONGEST_NAME).collect()).filter(|l: &String| !l.is_empty())
}

/// A plain number of 3 to 15 digits. Nothing the phone takes as a command (`*21*`).
fn dialable(raw: &str) -> Option<String> {
    let raw = raw.trim();
    let shape = raw.char_indices().all(|(i, c)| match c {
        '0'..='9' | ' ' | '-' | '.' | '(' | ')' => true,
        '+' => i == 0,
        _ => false,
    });
    let number = normalize(raw);
    (shape && is_plain_number(&number) && !EMERGENCY.contains(&&*number)).then_some(number)
}

/// The uninstaller's part: take it away again, if it's this Pickup's.
pub fn unregister() {
    let mine = std::env::current_exe().is_ok_and(|exe| {
        let now = WinRegistry.read_string(Hive::CurrentUser, COMMAND_KEY, "");
        matches!(now, Ok(Some(now)) if points_at(&now, &exe.to_string_lossy()))
    });
    if mine {
        // SAFETY: a plain call with a string that lives through it.
        let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(KEY)) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(link: &str) -> Option<Link> {
        asked(&["pickup.exe", ARG, link]).expect("a link")
    }

    fn opened(text: &str) -> Option<Wanted> {
        link(text).map(|l| match l {
            Link::Card(wanted) => wanted,
            other => panic!("{other:?}"),
        })
    }

    const ID: &str = "7d3f1c52-8a5e-4a37-9d0c-2f6f4b1f9a10";

    #[test]
    fn a_request_is_one_id_and_nothing_else() {
        for good in [
            format!("pickup:call?request={ID}"),
            format!("pickup://call?request={}", ID.to_uppercase()),
        ] {
            assert_eq!(link(&good), Some(Link::Request(ID.into())), "{good}");
        }
        for bad in [
            format!("pickup:call?request={ID}&number=2015550142"),
            format!("pickup:call?number=2015550142&request={ID}"),
            format!("pickup:call?request={ID}&name=Dana"),
            format!("pickup:call?request={ID}&place=Bar"),
            format!("pickup:call?request={ID}&request={ID}"),
            format!("pickup:call?request={ID}/../../lookup"),
            format!("pickup:call?request={}", &ID[1..]),
            format!("pickup:call?request={}", ID.replace('7', "g")),
            format!("pickup:call?request={}", ID.replace('-', "")),
            "pickup:call?request=".into(),
            "pickup:call?request=1".into(),
        ] {
            assert_eq!(link(&bad), Some(Link::BadRequest), "{bad}");
        }
        assert_eq!(link(&format!("pickup:dial?request={ID}")), None);
    }

    #[test]
    fn the_crms_answer_has_to_be_a_call() {
        let call = |number: &str, to: &str| {
            asked_for(&serde_json::json!({"number": number, "name": " Dana\nReyes ", "place": 7, "where": to}))
        };
        let dana = Asked {
            number: "+12015550142".into(),
            name: Some("Dana Reyes".into()),
            place: None,
            laptop: true,
        };
        assert_eq!(call("+1 (201) 555-0142", "laptop"), Some(dana.clone()));
        assert_eq!(call("+12015550142", "phone"), Some(Asked { laptop: false, ..dana }));
        for (number, to) in [
            ("+12015550142", "Laptop"),
            ("+12015550142", ""),
            ("911", "phone"),
            ("112", "laptop"),
            ("*21*2015550142#", "phone"),
            ("", "phone"),
        ] {
            assert_eq!(call(number, to), None, "{number} {to}");
        }
        for not_one in [
            serde_json::json!({"number": "+12015550142"}),
            serde_json::json!({"number": 12015550142_i64, "where": "phone"}),
            serde_json::json!({"where": "phone"}),
            Value::Null,
        ] {
            assert_eq!(asked_for(&not_one), None, "{not_one}");
        }
    }

    #[test]
    fn takes_a_number_with_a_name_and_a_place() {
        let whole = opened("pickup:call?number=%2B12015550142&name=Dana%20Whitlock&place=Riverside%20Bar").unwrap();
        assert_eq!(
            (whole.number.as_str(), whole.name.as_deref(), whole.place.as_deref()),
            ("+12015550142", Some("Dana Whitlock"), Some("Riverside Bar"))
        );
        for (link, number) in [
            ("pickup:call?number=%2B1%202015550142", "+12015550142"),
            ("pickup://call?number=%2B1%20(201)%20555-0142", "+12015550142"),
            ("PICKUP:call?name=x&number=%2B1-201-555-0142", "+12015550142"),
            ("pickup:call?number=%2B447700900123", "+447700900123"),
            ("pickup:call?number=611", "611"),
        ] {
            assert_eq!(opened(link).unwrap().number, number, "{link}");
        }
        let bare = opened("pickup:call?number=2015550142").unwrap();
        assert_eq!(
            (bare.number, bare.name, bare.place),
            (normalize("2015550142"), None, None)
        );
    }

    #[test]
    fn its_words_are_one_short_plain_line() {
        let name = |text: &str| {
            let link = format!("pickup:call?number=%2B12015550142&name={text}");
            opened(&link).unwrap().name
        };
        assert_eq!(name("Dana%0D%0A%09%20Whitlock%00").as_deref(), Some("Dana Whitlock"));
        assert_eq!(
            name("%E2%80%AEanaD%E2%80%AC").as_deref(),
            Some("anaD"),
            "never turned around"
        );
        assert_eq!(
            name("%3Cb%3EDana%3C/b%3E").as_deref(),
            Some("<b>Dana</b>"),
            "text, not a page"
        );
        assert_eq!(name(&"x".repeat(500)).unwrap().len(), LONGEST_NAME);
        assert_eq!(name("%20%E2%80%8B%20"), None);
    }

    #[test]
    fn a_web_page_gets_nothing_past_it() {
        let long = format!("pickup:call?number=2015550142&name={}", "x".repeat(2_000));
        for link in [
            "pickup:call",
            "pickup:call?number=",
            "pickup:call?number=12",
            "pickup:call?number=911",
            "pickup:call?number=1-1.2",
            "pickup:call?number=*21*2015550142%23",
            "pickup:call?number=2015550142%3B911",
            "pickup:call?number=2015550142,,1",
            "pickup:call?number=2015550142&number=2125550142",
            "pickup:call?number=0112015550142000",
            "pickup:call?number=%D9%A2%D9%A0%D9%A1",
            "pickup:call?number=dana@example.com",
            "pickup:dial?number=2015550142",
            "pickup:answer",
            "pickup:end?id=1",
            "https://call?number=2015550142",
            "--action=settings",
            "",
            &long,
        ] {
            assert_eq!(super::tests::link(link), None, "{link}");
        }
        // A quote that broke out of the link: more arguments than Windows ever gives.
        assert_eq!(
            asked(&[
                "pickup.exe",
                ARG,
                "pickup:call?number=2015550142",
                "--action",
                "settings"
            ]),
            Some(None)
        );
        // Other starts aren't links, wherever one stands.
        for args in [
            &["pickup.exe"][..],
            &["pickup.exe", "--minimized"],
            &["pickup.exe", "pickup:call?number=2015550142"],
        ] {
            assert_eq!(asked(args), None);
        }
    }

    #[test]
    fn the_installer_has_windows_open_them_here_for_this_user() {
        let hooks = include_str!("../../windows/hooks.nsh");
        let command = format!(r#"WriteRegStr HKCU "{COMMAND_KEY}" "" '"$INSTDIR\pickup.exe" {ARG} "%1"'"#);
        assert!(hooks.contains(&command), "{command}");
        assert!(hooks.contains(&format!(r#"WriteRegStr HKCU "{KEY}" "URL Protocol" """#)));
        assert!(points_at(
            &format!(r#""C:\Pickup\pickup.exe" {ARG} "%1""#),
            r"C:\Pickup\pickup.exe"
        ));
    }
}
