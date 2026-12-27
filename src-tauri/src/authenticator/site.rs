//! Whose page is it, and is that box asking for a code? The anti-phishing rule lives here: a code
//! goes only to the saved site or a subdomain of it, judged by the page's own https address as the
//! browser reports it, never by anything the page says about itself.

use tauri::Url;

/// A site as it's saved: just the host ("https://Dash.Acme.test/login" is "dash.acme.test").
/// `None` if it can't stand for one site.
pub fn clean(site: &str) -> Option<String> {
    let site = site.trim();
    let url = match site.split_once("://") {
        Some((scheme, _)) if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") => {
            return None
        }
        Some(_) => Url::parse(site),
        None => Url::parse(&format!("https://{site}")),
    };
    let host = host_of(&url.ok()?)?;
    let shared = SHARED.contains(&host.as_str()) || !host.contains('.');
    (!shared).then_some(host)
}

fn host_of(url: &Url) -> Option<String> {
    // A name, never an IP address. `Url` has lowercased it and turned other alphabets into `xn--`.
    let host = url.domain()?.trim_end_matches('.');
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    let named = host.chars().all(plain) && !host.split('.').any(str::is_empty);
    (named && url.username().is_empty() && url.password().is_none()).then(|| host.to_string())
}

/// Endings many different owners share: saving one would match all of them.
// ponytail: the common ones, by hand. The full public suffix list if people save odd sites.
const SHARED: &[&str] = &[
    "co.uk",
    "org.uk",
    "ac.uk",
    "gov.uk",
    "com.au",
    "net.au",
    "org.au",
    "co.nz",
    "co.jp",
    "co.in",
    "co.kr",
    "co.za",
    "com.br",
    "com.mx",
    "com.cn",
    "com.tr",
    "com.sg",
    "com.hk",
    "github.io",
    "gitlab.io",
    "pages.dev",
    "workers.dev",
    "vercel.app",
    "netlify.app",
    "web.app",
    "firebaseapp.com",
    "herokuapp.com",
    "azurewebsites.net",
    "cloudfront.net",
    "amazonaws.com",
    "blogspot.com",
    "ngrok.io",
    "ngrok-free.app",
    "onrender.com",
    "fly.dev",
    "trycloudflare.com",
];

/// `host` is the saved site or a subdomain of it.
pub fn matches(host: &str, site: &str) -> bool {
    host == site || host.strip_suffix(site).is_some_and(|front| front.ends_with('.'))
}

/// The browser's own mark for a real page or frame, in Chrome and Edge.
const PAGE: &str = "RootWebArea";

/// One Document around the box, from the box outwards.
#[derive(Debug, Clone, Default)]
pub struct Document {
    /// [`PAGE`] for a real page or frame.
    pub id: String,
    /// Its address. Empty for a frame's wrapper and for `role="document"` in a page.
    pub address: String,
}

/// A Document as Windows describes it. `address` is `None` when it has no such thing at all.
///
/// Firefox gives a page no mark, only the id its author wrote. But every page and frame there has an
/// address to ask for, empty or not, and a `role="document"` has none
/// (`uiaRawElmProvider::HasValuePattern`), so that's the mark.
pub fn document(firefox: bool, id: String, address: Option<String>) -> Document {
    Document {
        id: if firefox && address.is_some() { PAGE.into() } else { id },
        address: address.unwrap_or_default(),
    }
}

/// The hosts of the page the box is in and of every page around that one, or `None` if any of
/// them isn't plain https or won't say. All of them have to belong to the account: a good page
/// framed by a bad one is refused, and so is a bad frame in a good page.
///
/// The outermost Document is always the browser's own page, so nothing a page writes about itself
/// can stand in for its address.
pub fn hosts(documents: &[Document]) -> Option<Vec<String>> {
    if documents.last()?.address.is_empty() {
        return None;
    }
    let mut hosts = Vec::new();
    for d in documents {
        if d.address.is_empty() {
            if d.id == PAGE {
                return None;
            }
            continue;
        }
        hosts.push(host_in(&d.address)?);
    }
    Some(hosts)
}

/// The host of an https address. A browser reports addresses already tidied up, so one with anything
/// but a plain name and port before the first slash isn't argued with, only refused.
fn host_in(address: &str) -> Option<String> {
    let server = address.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    let plain = |c: char| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':');
    server
        .chars()
        .all(plain)
        .then(|| Url::parse(address).ok())?
        .and_then(|u| host_of(&u))
}

/// Whether a page with these hosts belongs to an account with these sites.
pub fn belongs(hosts: &[String], sites: &[String]) -> bool {
    !hosts.is_empty() && hosts.iter().all(|h| sites.iter().any(|s| matches(h, s)))
}

/// What a text box says about itself.
#[derive(Debug, Clone, Default)]
pub struct TextBox {
    /// Its label.
    pub name: String,
    /// The hint in it or on it.
    pub help: String,
    /// Its id in the page.
    pub id: String,
    pub password: bool,
}

/// Words that mean an authenticator, whatever else the label says.
const SURELY: &[&str] = &["authenticator", "authentication app", "totp"];
/// A code, but not one the authenticator makes, or not a sign-in at all.
const NOT: &[&str] = &[
    "recovery",
    "backup",
    "email",
    "e mail",
    "emailed",
    "sms",
    "text message",
    "texted",
    "sent",
    "send",
    "last",
    "postal",
    "post",
    "postcode",
    "zip",
    "country",
    "area",
    "dialing",
    "calling",
    "promo",
    "promotion",
    "promotional",
    "coupon",
    "discount",
    "voucher",
    "gift",
    "referral",
    "invite",
    "invitation",
    "source",
    "qr",
    "bar",
    "barcode",
    "search",
    "find",
    "filter",
    "tax",
    "product",
    "order",
    "tracking",
    "item",
    "sort",
    "swift",
    "bank",
    "branch",
    "card",
    "cvv",
    "cvc",
    "csc",
    "security",
    "error",
    "color",
    "colour",
    "password",
    "editor",
    "snippet",
];
const LABEL: &[&str] = &[
    "code",
    "authentication code",
    "verification",
    "one time",
    "otp",
    "2fa",
    "mfa",
    "two factor",
    "2 factor",
    "two step verification",
    "2 step verification",
    "passcode",
    "6 digit",
    "7 digit",
    "8 digit",
    "6 digits",
    "8 digits",
    "digit 1",
    "digit 2",
    "digit 3",
    "digit 4",
    "digit 5",
    "digit 6",
    "digit 7",
    "digit 8",
];
const ID_WORDS: &[&str] = &["otp", "totp", "otc", "2fa", "mfa", "tfa", "passcode"];
/// In an id with its separators taken out.
const ID_PARTS: &[&str] = &[
    "totp",
    "otpcode",
    "twofactor",
    "2fa",
    "mfacode",
    "onetimecode",
    "verificationcode",
    "authenticationcode",
    "authcode",
    "authenticatorcode",
];

/// Lowercase words with one space around each: " two factor code ".
fn words(s: &str) -> String {
    let mut out = String::from(" ");
    let mut last_lower = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            // idTxtBx_verificationCode: a capital after a small letter starts a word.
            if c.is_uppercase() && last_lower {
                out.push(' ');
            }
            out.extend(c.to_lowercase());
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
        last_lower = c.is_lowercase();
    }
    if !out.ends_with(' ') {
        out.push(' ');
    }
    out
}

fn has(text: &str, any: &[&str]) -> bool {
    any.iter().any(|w| text.contains(&format!(" {w} ")))
}

/// Whether the box is asking for a code an authenticator makes. A password box never is.
///
/// Browsers tell other apps a box's label, hint and id, but not its `autocomplete` or its length
/// limit, so those can't be used.
pub fn is_code_box(b: &TextBox) -> bool {
    // A label that's a whole paragraph is a page's text, not a label.
    if b.password || b.name.len() + b.help.len() > 300 {
        return false;
    }
    let label = words(&format!("{} {}", b.name, b.help));
    let id = words(&b.id);
    if has(&label, &["recovery", "backup"]) {
        return false;
    }
    if has(&label, SURELY) {
        return true;
    }
    if has(&label, NOT) || has(&id, NOT) {
        return false;
    }
    let squashed = id.replace(' ', "");
    has(&label, LABEL) || has(&id, ID_WORDS) || ID_PARTS.iter().any(|p| squashed.contains(p))
}

/// Where well known names sign in, for filling in the site when an account is added. The person
/// sees it and can change it before it's saved.
const KNOWN: &[(&str, &[&str])] = &[
    ("amazon web services", &["signin.aws.amazon.com"]),
    ("aws", &["signin.aws.amazon.com"]),
    ("amazon", &["amazon.com"]),
    ("anthropic", &["claude.ai", "claude.com"]),
    ("atlassian", &["id.atlassian.com"]),
    ("bitwarden", &["vault.bitwarden.com"]),
    ("cloudflare", &["cloudflare.com"]),
    ("coinbase", &["coinbase.com"]),
    ("digitalocean", &["digitalocean.com"]),
    ("discord", &["discord.com"]),
    ("dropbox", &["dropbox.com"]),
    ("facebook", &["facebook.com"]),
    ("figma", &["figma.com"]),
    ("github", &["github.com"]),
    ("gitlab", &["gitlab.com"]),
    ("godaddy", &["godaddy.com"]),
    ("google", &["accounts.google.com"]),
    ("instagram", &["instagram.com"]),
    ("linkedin", &["linkedin.com"]),
    (
        "microsoft",
        &["login.microsoftonline.com", "login.live.com", "mysignins.microsoft.com"],
    ),
    ("namecheap", &["namecheap.com"]),
    ("netlify", &["netlify.com"]),
    ("nintendo", &["accounts.nintendo.com"]),
    ("notion", &["notion.so", "notion.com"]),
    ("npm", &["npmjs.com"]),
    ("npmjs", &["npmjs.com"]),
    ("openai", &["openai.com", "chatgpt.com"]),
    ("paypal", &["paypal.com"]),
    ("proton", &["account.proton.me"]),
    ("reddit", &["reddit.com"]),
    ("shopify", &["accounts.shopify.com"]),
    ("slack", &["slack.com"]),
    ("stripe", &["dashboard.stripe.com"]),
    ("supabase", &["supabase.com"]),
    ("twitch", &["twitch.tv"]),
    ("twitter", &["x.com", "twitter.com"]),
    ("vercel", &["vercel.com"]),
];

pub fn suggest(name: &str) -> &'static [&'static str] {
    // Not split at capitals: GitHub is one word.
    let name = words(&name.to_lowercase());
    KNOWN
        .iter()
        .find(|(known, _)| has(&name, &[known]))
        .map_or(&[], |(_, sites)| sites)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(address: &str) -> Document {
        Document {
            id: PAGE.into(),
            address: address.into(),
        }
    }

    fn goes_to(address: &str, site: &str) -> bool {
        hosts(&[page(address)]).is_some_and(|h| belongs(&h, &[site.to_string()]))
    }

    #[test]
    fn a_code_goes_to_the_site_and_its_subdomains() {
        for ok in [
            "https://cloudflare.com",
            "https://cloudflare.com/",
            "https://dash.cloudflare.com/login?x=1#two-factor",
            "https://a.b.cloudflare.com:8443/",
            "https://CloudFlare.com./login",
        ] {
            assert!(goes_to(ok, "cloudflare.com"), "{ok}");
        }
        assert!(
            !goes_to("https://cloudflare.com/", "dash.cloudflare.com"),
            "not the other way up"
        );
    }

    #[test]
    fn a_code_never_goes_to_a_lookalike() {
        for bad in [
            "https://cloudflare.com.evil.io/",
            "https://notcloudflare.com/",
            "https://cloudflare-com.evil.io/",
            "https://cloudflare.co/",
            "https://cloudflare.comm/",
            "https://evil.io/cloudflare.com",
            "https://evil.io/?u=https://cloudflare.com/",
            "https://evil.io/#https://cloudflare.com/",
            "https://cloudflare.com@evil.io/",
            "https://cloudflare.com:pw@evil.io/",
            "https://evil.io@cloudflare.com/",
            "https://cloudflare.com%2eevil.io/",
            "https://cloudflare.com%00.evil.io/",
            "https://cloudflare.com\\.evil.io/",
            "https://evil.io\\@cloudflare.com/",
            "https://cloudflare.com\n.evil.io/",
            "https://сloudflare.com/", // a Cyrillic с
            "https://cloudflare。com.evil.io/",
            "http://cloudflare.com/",
            "http://dash.cloudflare.com/",
            "ftp://cloudflare.com/",
            "file:///C:/cloudflare.com",
            "data:text/html,https://cloudflare.com/",
            "blob:https://cloudflare.com/1",
            "javascript:cloudflare.com",
            "view-source:https://cloudflare.com/",
            "chrome-extension://cloudflare.com/x.html",
            "about:blank",
            "cloudflare.com",
            "https://104.16.132.229/",
            "https://[::1]/",
            "https://",
            "",
        ] {
            assert!(!goes_to(bad, "cloudflare.com"), "{bad:?}");
        }
    }

    #[test]
    fn every_page_around_the_box_has_to_belong() {
        let sites = ["acme.test".to_string(), "acme-login.test".to_string()];
        let ok = |docs: &[Document]| hosts(docs).is_some_and(|h| belongs(&h, &sites));
        let frame = Document::default;
        // As Edge and Chrome report them, from the box outwards.
        assert!(ok(&[page("https://acme.test/login")]));
        assert!(ok(&[
            page("https://acme-login.test/f"),
            frame(),
            page("https://www.acme.test/")
        ]));
        assert!(
            !ok(&[page("https://evil.test/login"), frame(), page("https://acme.test/")]),
            "a bad frame"
        );
        assert!(
            !ok(&[page("https://acme.test/login"), frame(), page("https://evil.test/")]),
            "a bad page around it"
        );
        assert!(!ok(&[
            page("http://acme.test/login"),
            frame(),
            page("https://acme.test/")
        ]));
        assert!(!ok(&[page("about:srcdoc"), frame(), page("https://acme.test/")]));
        assert!(
            !ok(&[page(""), frame(), page("https://acme.test/")]),
            "a frame that won't say"
        );
        // role="document" in a page: Bootstrap's dialogs have it, and so can a page that lies.
        assert!(ok(&[frame(), page("https://acme.test/")]));
        let lie = Document {
            id: String::new(),
            address: "https://acme.test/".into(),
        };
        assert!(!ok(&[lie.clone(), page("https://evil.test/")]));
        assert!(!ok(&[lie, frame()]), "the page itself won't say");
        assert!(!ok(&[frame()]) && !ok(&[]));
        assert!(!belongs(&[], &sites) && !belongs(&["acme.test".into()], &[]));
    }

    #[test]
    fn a_dialog_isnt_a_page_and_a_page_that_wont_say_is_a_no() {
        let ours = Some("https://acme.test/login".to_string());
        let ok = |docs: &[Document]| hosts(docs).is_some_and(|h| belongs(&h, &["acme.test".into()]));
        for firefox in [true, false] {
            let id = || if firefox { String::new() } else { PAGE.to_string() };
            let page = |address| document(firefox, id(), address);
            let dialog = document(firefox, "dialog".into(), None);
            assert!(ok(&[dialog.clone(), page(ours.clone())]), "firefox {firefox}");
            assert!(ok(&[page(ours.clone())]));
            // Every real page around the box is as strict as ever.
            assert!(!ok(&[page(Some(String::new())), page(ours.clone())]));
            assert!(!ok(&[dialog.clone(), page(Some(String::new()))]));
            assert!(!ok(&[dialog.clone(), page(Some("https://evil.test/".into()))]));
            assert!(!ok(&[
                page(Some("https://evil.test/".into())),
                dialog.clone(),
                page(ours.clone())
            ]));
            assert!(!ok(&[dialog]), "nothing says whose page it is");
        }
        // Chrome's own mark counts without an address to ask for.
        assert!(!ok(&[
            document(false, PAGE.into(), None),
            document(false, PAGE.into(), ours)
        ]));
    }

    #[test]
    fn a_saved_site_is_just_its_host() {
        for (typed, saved) in [
            ("cloudflare.com", "cloudflare.com"),
            (" https://Dash.Cloudflare.com/login?a=b ", "dash.cloudflare.com"),
            ("http://acme.test:8080/", "acme.test"),
            ("acme.test.", "acme.test"),
            ("bücher.test", "xn--bcher-kva.test"),
        ] {
            assert_eq!(clean(typed).as_deref(), Some(saved), "{typed}");
        }
        for bad in [
            "",
            "com",
            "localhost",
            "co.uk",
            "github.io",
            "*.com",
            ".com",
            "a..test",
            "10.0.0.1",
            "ftp://acme.test",
            "sam@acme.test",
            "acme test",
        ] {
            assert_eq!(clean(bad), None, "{bad}");
        }
    }

    fn named(name: &str) -> bool {
        is_code_box(&TextBox {
            name: name.into(),
            ..Default::default()
        })
    }

    fn with_id(id: &str) -> bool {
        is_code_box(&TextBox {
            id: id.into(),
            ..Default::default()
        })
    }

    #[test]
    fn knows_a_code_box_by_its_label() {
        for yes in [
            "Code",
            "Enter code",
            "Authentication code",
            "Verification code",
            "6-digit code",
            "Enter the 6-digit code from your authenticator app",
            "Two-factor authentication code",
            "2FA code",
            "One-time password code from your authenticator",
            "One-time code",
            "Enter OTP",
            "Passcode",
            "Digit 1 of 6",
            "Authenticator app on your phone, not a text message",
        ] {
            assert!(named(yes), "{yes}");
        }
        for no in [
            "",
            "Email",
            "Password",
            "Username",
            "Search",
            "Postal code",
            "ZIP code",
            "Post code",
            "Country code",
            "Promo code",
            "Gift card or discount code",
            "Referral code",
            "Recovery code",
            "Backup code from your authenticator",
            "Enter the code we sent to your phone",
            "Email verification code",
            "SMS code",
            "Security code (CVV)",
            "Last 6 digits of your card",
            "Source code",
            "Search code",
            "Barcode",
            "Address and search bar",
            "Decode",
            "Encoded text",
        ] {
            assert!(!named(no), "{no}");
        }
        assert!(!named(&"the code of conduct says ".repeat(20)));
    }

    #[test]
    fn knows_a_code_box_by_its_id_or_hint() {
        for yes in [
            "app_totp",
            "idTxtBx_SAOTCC_OTC",
            "twoFactorToken",
            "verificationCode",
            "otp-input",
            "mfa_code",
            "user_2fa",
        ] {
            assert!(with_id(yes), "{yes}");
        }
        for no in [
            "q",
            "email",
            "password",
            "hotpink",
            "sms_totp",
            "recovery-otp",
            "zipcode",
            "codeMirror",
            "desktop",
        ] {
            assert!(!with_id(no), "{no}");
        }
        assert!(is_code_box(&TextBox {
            help: "Verification code".into(),
            ..Default::default()
        }));
    }

    #[test]
    fn a_password_box_never_counts() {
        assert!(!is_code_box(&TextBox {
            name: "Authenticator verification code".into(),
            id: "totp".into(),
            password: true,
            ..Default::default()
        }));
    }

    #[test]
    fn suggests_sites_that_can_be_saved() {
        assert_eq!(suggest("Cloudflare"), ["cloudflare.com"]);
        assert_eq!(suggest("Microsoft").len(), 3);
        assert_eq!(suggest("GitHub (sam)"), ["github.com"]);
        assert_eq!(suggest("Amazon Web Services"), ["signin.aws.amazon.com"]);
        assert_eq!(suggest("Amazon"), ["amazon.com"]);
        assert!(suggest("Acme").is_empty() && suggest("Googleplex").is_empty());
        for site in KNOWN.iter().flat_map(|(_, s)| s.iter()) {
            assert_eq!(clean(site).as_deref(), Some(*site));
        }
    }
}
