//! What was typed after `tug`. Pure, so every verb and mistake is tested.

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// `tug code [--copy]`
    Code {
        copy: bool,
    },
    /// `pickup drop <file...>`, `pickup drop - --name <name>`, with `--wait <secs>` or `--no-wait`.
    Drop {
        files: Vec<String>,
        /// `-` was given: send stdin, under this name.
        stdin_name: Option<String>,
        wait: Wait,
    },
    /// `tug text <name> "<message>"`
    Text {
        to: String,
        message: String,
    },
    /// `tug status`
    Status,
    /// `tug play`, `pause`, `next`, `previous`, `toggle` (or `tug music <that>`): the phone's music.
    Music(Music),
    /// `tug now`: what's playing on the phone.
    Now,
    /// `tug mcp`: the MCP server AI tools start (stdio).
    Mcp,
    Help,
    Version,
}

/// What `tug play` and friends ask the phone's music player to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Music {
    Play,
    Pause,
    Toggle,
    Next,
    Previous,
}

impl Music {
    /// The word `media_control` takes.
    pub fn action(self) -> &'static str {
        match self {
            Music::Play => "play",
            Music::Pause => "pause",
            Music::Toggle => "toggle",
            Music::Next => "next",
            Music::Previous => "previous",
        }
    }

    /// The verb as typed, aliases included (`skip`, `prev`, `back`, `playpause`).
    fn from_word(w: &str) -> Option<Music> {
        Some(match w {
            "play" | "resume" => Music::Play,
            "pause" | "stop" => Music::Pause,
            "toggle" | "playpause" => Music::Toggle,
            "next" | "skip" => Music::Next,
            "previous" | "prev" | "back" => Music::Previous,
            _ => return None,
        })
    }
}

/// How long `pickup drop` waits for the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// Two minutes.
    Default,
    /// `--wait <secs>`.
    Secs(u32),
    /// `--no-wait`: done once the files are on offer (tug still holds them for two minutes).
    No,
}

impl Wait {
    /// As the bridge takes it (`Call::OfferFiles::wait_secs`).
    pub fn wire(self) -> Option<u32> {
        match self {
            Wait::Default => None,
            Wait::Secs(s) => Some(s),
            Wait::No => Some(0),
        }
    }
}

pub const USAGE: &str = "\
Pickup: your iPhone, from the terminal (Pickup must be running)

  pickup code [--copy]          print the newest verification code (--copy: also put it on the clipboard)
  pickup drop <file>...         send files to your iPhone with Wi-Fi Drop; Pickup asks you to confirm first
                             --wait <secs> (default 120, at most 600) or --no-wait
  pickup drop - --name <name>   send what's piped in, as a file called <name>
  pickup text <name> \"<msg>\"    text someone; Pickup asks you to confirm first
  pickup next / previous        skip the song on your iPhone (also: play, pause, toggle)
  pickup now                    what's playing on your iPhone
  pickup status                 is Pickup running, and how's the phone
  pickup mcp                    the MCP server for AI tools (they start it; see Settings › AI tools)

AI tools need Settings › AI tools › Let AI tools use Pickup switched on, and so does this command.";

/// The command line as text, never panicking: `std::env::args()` panics on an argument that isn't
/// valid Unicode (a lone UTF-16 surrogate another program passed), and the release build aborts on
/// a panic. Such an argument is read lossily (U+FFFD for what can't be decoded), so it's simply an
/// unknown argument and gets the usage.
pub fn lossy(args: impl IntoIterator<Item = std::ffi::OsString>) -> Vec<String> {
    args.into_iter().map(|a| a.to_string_lossy().into_owned()).collect()
}

/// Parse the arguments after the program name. `Err` is a sentence to print with the usage.
pub fn parse(args: &[String]) -> Result<Command, String> {
    let mut it = args.iter().map(String::as_str);
    let Some(verb) = it.next() else {
        return Ok(Command::Help);
    };
    let rest: Vec<&str> = it.collect();
    let no_more = |cmd: Command| {
        if rest.is_empty() {
            Ok(cmd)
        } else {
            Err(format!("`pickup {verb}` doesn't take {:?}.", rest[0]))
        }
    };
    match verb {
        "help" | "--help" | "-h" | "/?" => Ok(Command::Help),
        "version" | "--version" | "-V" => no_more(Command::Version),
        "status" => no_more(Command::Status),
        "now" | "playing" | "np" => no_more(Command::Now),
        "music" | "song" => match rest.as_slice() {
            [] => Ok(Command::Now),
            [w] => Music::from_word(&w.to_ascii_lowercase())
                .map(Command::Music)
                .ok_or_else(|| format!("`pickup music` doesn't know {w:?}. Try play, pause, next or previous.")),
            [_, extra, ..] => Err(format!("`pickup music` takes one word, not {extra:?}.")),
        },
        w if Music::from_word(w).is_some() => no_more(Command::Music(Music::from_word(w).expect("checked"))),
        "mcp" => no_more(Command::Mcp),
        "code" => match rest.as_slice() {
            [] => Ok(Command::Code { copy: false }),
            ["--copy" | "-c"] => Ok(Command::Code { copy: true }),
            [other, ..] => Err(format!(
                "`pickup code` doesn't take {other:?}. Did you mean `pickup code --copy`?"
            )),
        },
        "drop" => parse_drop(&rest),
        "text" => match rest.as_slice() {
            [] | [_] => Err("Say who and what: `pickup text Sam \"On my way\"`.".into()),
            [to, message @ ..] => {
                let message = message.join(" ");
                if to.trim().is_empty() || message.trim().is_empty() {
                    return Err("Say who and what: `pickup text Sam \"On my way\"`.".into());
                }
                Ok(Command::Text {
                    to: to.to_string(),
                    message,
                })
            }
        },
        other => Err(format!("Pickup doesn't know {other:?}.")),
    }
}

const WAIT_HELP: &str = "`--wait` takes seconds from 1 to 600, e.g. `--wait 300`.";

/// `pickup drop`'s files and options, in any order. `--` ends the options (for a file whose name
/// starts with `-`).
fn parse_drop(rest: &[&str]) -> Result<Command, String> {
    use tug_bridge::protocol::{MAX_OFFER_FILES, MAX_WAIT_SECS};
    let mut files = Vec::new();
    let mut stdin = false;
    let mut name: Option<String> = None;
    let mut wait: Option<u32> = None;
    let mut no_wait = false;
    let mut options = true;
    let mut it = rest.iter().copied();
    let seconds = |v: Option<&str>| -> Result<u32, String> {
        v.and_then(|v| v.trim().parse::<u32>().ok())
            .filter(|s| (1..=MAX_WAIT_SECS).contains(s))
            .ok_or_else(|| WAIT_HELP.to_string())
    };
    while let Some(a) = it.next() {
        if !options {
            files.push(a.to_string());
            continue;
        }
        match a {
            "--" => options = false,
            "-" if stdin => return Err("Give `-` (stdin) only once.".into()),
            "-" => stdin = true,
            "--name" => name = Some(it.next().unwrap_or_default().to_string()),
            "--wait" => wait = Some(seconds(it.next())?),
            "--no-wait" => no_wait = true,
            _ if a.starts_with("--name=") => name = Some(a["--name=".len()..].to_string()),
            _ if a.starts_with("--wait=") => wait = Some(seconds(Some(&a["--wait=".len()..]))?),
            _ if a.starts_with('-') => {
                return Err(format!(
                    "`pickup drop` doesn't know {a:?}. For a file whose name starts with -, put -- before it."
                ))
            }
            _ => files.push(a.to_string()),
        }
    }
    let name = name.map(|n| n.trim().to_string());
    match (stdin, &name) {
        (true, None) => return Err("Name what you pipe in: `pickup drop - --name notes.txt`.".into()),
        (true, Some(n)) if n.is_empty() => {
            return Err("Name what you pipe in: `pickup drop - --name notes.txt`.".into())
        }
        (false, Some(_)) => return Err("`--name` names what you pipe in: `pickup drop - --name notes.txt`.".into()),
        _ => {}
    }
    if files.is_empty() && !stdin {
        return Err("Name the files to send: `pickup drop photo.png notes.pdf`.".into());
    }
    if files.len() + usize::from(stdin) > MAX_OFFER_FILES {
        return Err(format!("Send at most {MAX_OFFER_FILES} files at a time."));
    }
    let wait = match (wait, no_wait) {
        (Some(_), true) => return Err("Use `--wait` or `--no-wait`, not both.".into()),
        (Some(s), false) => Wait::Secs(s),
        (None, true) => Wait::No,
        (None, false) => Wait::Default,
    };
    Ok(Command::Drop {
        files,
        stdin_name: name.filter(|_| stdin),
        wait,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Command, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn a_non_unicode_argument_is_read_lossily_not_a_panic() {
        use std::ffi::OsString;
        #[cfg(windows)]
        let odd = {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&[0x0041, 0xD800, 0x0042])
        };
        #[cfg(unix)]
        let odd = {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(vec![b'A', 0xFF, b'B'])
        };
        assert!(odd.to_str().is_none(), "the test argument really isn't Unicode");
        let argv = lossy([OsString::from("status"), odd]);
        assert_eq!(argv, vec!["status".to_string(), "A\u{FFFD}B".to_string()]);
        assert!(parse(&argv).is_err(), "an unknown argument, not a crash");
        assert_eq!(parse(&lossy([OsString::from("status")])), Ok(Command::Status));
    }

    #[test]
    fn music_verbs_and_their_aliases() {
        assert_eq!(p(&["next"]), Ok(Command::Music(Music::Next)));
        assert_eq!(p(&["skip"]), Ok(Command::Music(Music::Next)));
        assert_eq!(p(&["prev"]), Ok(Command::Music(Music::Previous)));
        assert_eq!(p(&["back"]), Ok(Command::Music(Music::Previous)));
        assert_eq!(p(&["play"]), Ok(Command::Music(Music::Play)));
        assert_eq!(p(&["pause"]), Ok(Command::Music(Music::Pause)));
        assert_eq!(p(&["toggle"]), Ok(Command::Music(Music::Toggle)));
        assert_eq!(p(&["music", "Next"]), Ok(Command::Music(Music::Next)));
        assert_eq!(p(&["music"]), Ok(Command::Now));
        assert_eq!(p(&["now"]), Ok(Command::Now));
        assert!(p(&["next", "please"]).is_err());
        assert!(p(&["music", "louder"]).unwrap_err().contains("doesn't know"));
        assert!(p(&["music", "next", "now"]).is_err());
        assert_eq!(Music::Previous.action(), "previous");
    }

    #[test]
    fn verbs() {
        assert_eq!(p(&[]), Ok(Command::Help));
        assert_eq!(p(&["--help"]), Ok(Command::Help));
        assert_eq!(p(&["code"]), Ok(Command::Code { copy: false }));
        assert_eq!(p(&["code", "--copy"]), Ok(Command::Code { copy: true }));
        assert_eq!(p(&["status"]), Ok(Command::Status));
        assert_eq!(p(&["mcp"]), Ok(Command::Mcp));
        assert_eq!(p(&["--version"]), Ok(Command::Version));
        assert_eq!(
            p(&["drop", "a.png", "b c.pdf"]),
            Ok(Command::Drop {
                files: vec!["a.png".into(), "b c.pdf".into()],
                stdin_name: None,
                wait: Wait::Default,
            })
        );
    }

    fn drop_args(args: &[&str]) -> Result<(Vec<String>, Option<String>, Wait), String> {
        let mut all = vec!["drop"];
        all.extend_from_slice(args);
        match p(&all)? {
            Command::Drop {
                files,
                stdin_name,
                wait,
            } => Ok((files, stdin_name, wait)),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn drop_takes_waits_in_any_order() {
        assert_eq!(
            drop_args(&["report.pdf", "--wait", "300"]),
            Ok((vec!["report.pdf".into()], None, Wait::Secs(300)))
        );
        assert_eq!(
            drop_args(&["--wait=45", "a.png", "b.png"]),
            Ok((vec!["a.png".into(), "b.png".into()], None, Wait::Secs(45)))
        );
        assert_eq!(drop_args(&["--no-wait", "a.png"]).unwrap().2, Wait::No);
        assert_eq!(Wait::Default.wire(), None);
        assert_eq!(Wait::Secs(30).wire(), Some(30));
        assert_eq!(Wait::No.wire(), Some(0));
        for bad in [
            &["a.png", "--wait"][..],
            &["a.png", "--wait", "0"],
            &["a.png", "--wait", "601"],
            &["a.png", "--wait", "soon"],
            &["a.png", "--wait=-5"],
        ] {
            assert!(drop_args(bad).unwrap_err().contains("--wait"), "{bad:?}");
        }
        assert!(drop_args(&["a.png", "--wait", "5", "--no-wait"])
            .unwrap_err()
            .contains("not both"));
    }

    #[test]
    fn drop_sends_stdin_under_a_name() {
        assert_eq!(
            drop_args(&["-", "--name", "notes.txt"]),
            Ok((vec![], Some("notes.txt".into()), Wait::Default))
        );
        assert_eq!(
            drop_args(&["--name=log.txt", "-", "a.png"]),
            Ok((vec!["a.png".into()], Some("log.txt".into()), Wait::Default))
        );
        assert!(drop_args(&["-"]).unwrap_err().contains("--name"));
        assert!(drop_args(&["-", "--name", "  "]).unwrap_err().contains("--name"));
        assert!(drop_args(&["a.png", "--name", "x.png"]).unwrap_err().contains("pipe"));
        assert!(drop_args(&["-", "-", "--name", "x"]).is_err());
    }

    #[test]
    fn drop_mistakes_get_a_sentence() {
        assert!(drop_args(&[]).unwrap_err().contains("Name the files"));
        assert!(drop_args(&["--no-wait"]).unwrap_err().contains("Name the files"));
        assert!(drop_args(&["--force", "a.png"]).unwrap_err().contains("--"));
        // A file whose name starts with a dash, after `--`.
        assert_eq!(drop_args(&["--", "--wait"]).unwrap().0, vec!["--wait".to_string()]);
        let many: Vec<String> = (0..21).map(|i| format!("f{i}.txt")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(drop_args(&many).unwrap_err().contains("at most 20"));
    }

    #[test]
    fn text_takes_a_name_and_the_rest_as_the_message() {
        assert_eq!(
            p(&["text", "Sam", "On my way"]),
            Ok(Command::Text {
                to: "Sam".into(),
                message: "On my way".into()
            })
        );
        // Unquoted words are joined, as people type them.
        assert_eq!(
            p(&["text", "Sam", "running", "late"]),
            Ok(Command::Text {
                to: "Sam".into(),
                message: "running late".into()
            })
        );
    }

    #[test]
    fn mistakes_get_a_sentence() {
        assert!(p(&["text", "Sam"]).is_err());
        assert!(p(&["text", "Sam", "  "]).is_err());
        assert!(p(&["drop"]).is_err());
        assert!(p(&["code", "--paste"]).unwrap_err().contains("--copy"));
        assert!(p(&["status", "now"]).is_err());
        assert!(p(&["boat", "x"]).unwrap_err().contains("boat"));
    }
}
