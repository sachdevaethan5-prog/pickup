//! The iPhone's phone line on this PC: a small packaged program of its own, "Pickup Calls" (`call-line/`), because
//! Windows gives a phone's calls and their sound only to an app with an identity. It says exactly
//! where each call is (dialing, talking, held, ended), carries its sound, and answers, ends and dials.
//! It gives the phone back and ends when its stdin closes.
//!
//! Without it Pickup goes by what the iPhone itself says (`phone_calls`).

use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

/// From the program.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum LineEvent {
    Line {
        state: LineState,
        #[serde(default)]
        can_play_here: bool,
    },
    Call(LineCall),
    /// What became of an order, one for each.
    Done {
        #[serde(rename = "do")]
        order: String,
        ok: bool,
        why: Option<String>,
    },
    /// Not from the program: it ended.
    #[serde(skip)]
    Gone,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineState {
    /// It isn't running: switched off, not installed, or the iPhone isn't connected.
    #[default]
    #[serde(skip_deserializing)]
    Off,
    NoPhone,
    Connecting,
    Ready,
    /// The iPhone or Windows won't have it.
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineCallState {
    Ringing,
    Dialing,
    Talking,
    Held,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LineCall {
    /// Windows' own, another one for every call.
    pub id: String,
    pub state: LineCallState,
    pub direction: Option<Way>,
    pub number: Option<String>,
    pub name: Option<String>,
    /// Its sound is on this PC.
    #[serde(default)]
    pub here: bool,
    #[serde(default)]
    pub muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    In,
    Out,
}

/// To the program.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum LineOrder {
    /// The call's sound to this PC.
    Here {
        id: String,
    },
    /// And back to the iPhone.
    Phone {
        id: String,
    },
    Answer {
        id: String,
    },
    Decline {
        id: String,
    },
    End {
        id: String,
    },
    Mute {
        id: String,
        on: bool,
    },
    Dial {
        number: String,
        name: Option<String>,
    },
}

impl LineOrder {
    /// As its answer names it.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Here { .. } => "here",
            Self::Phone { .. } => "phone",
            Self::Answer { .. } => "answer",
            Self::Decline { .. } => "decline",
            Self::End { .. } => "end",
            Self::Mute { .. } => "mute",
            Self::Dial { .. } => "dial",
        }
    }
}

/// How to start it, if it's installed. Always through Windows' own entry for the package: started from
/// anywhere else it has no identity, and Windows refuses it the calls.
pub fn command() -> Option<Command> {
    let entry = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\pickup-line.exe");
    // It's a special kind of link that can't be followed, only looked at.
    std::fs::symlink_metadata(&entry).ok()?;
    let mut command = super::program::hidden(&entry);
    command.arg("serve");
    Some(command)
}

#[cfg(test)]
pub mod tests {
    use std::io::{BufRead, Write};

    use super::*;

    /// The stand-in for the real program: this test, run as a child of `calls::tests`. A call is dialed
    /// and answered at once, on the iPhone. The first "end" fails.
    #[test]
    #[ignore = "the made-up phone line another test starts"]
    fn made_up_line() {
        let say = |line: serde_json::Value| {
            let mut out = std::io::stdout().lock();
            writeln!(out, "\n{line}").and_then(|()| out.flush()).unwrap();
        };
        let (mut number, mut here, mut refused) = (String::new(), false, false);
        say(serde_json::json!({"ev": "line", "state": "connecting", "why": null, "can_play_here": false}));
        say(serde_json::json!({"ev": "line", "state": "ready", "why": null, "can_play_here": true}));
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let ask: serde_json::Value = serde_json::from_str(&line).unwrap();
            let call = |state: &str, here: bool, number: &str| {
                say(
                    serde_json::json!({"ev": "call", "id": "win-1", "state": state, "direction": "out",
                    "number": number, "name": null, "here": here, "muted": false}),
                );
            };
            let order = ask["do"].as_str().unwrap();
            let ok = order != "end" || std::mem::replace(&mut refused, true);
            say(
                serde_json::json!({"ev": "done", "do": order, "id": ask["id"], "ok": ok, "why": (!ok).then_some("Windows answered 1")}),
            );
            match order {
                "dial" => {
                    number = ask["number"].as_str().unwrap().into();
                    call("dialing", false, &number);
                    call("talking", false, &number);
                }
                "here" | "phone" => {
                    here = order == "here";
                    call("talking", here, &number);
                }
                "end" if ok => call("ended", false, &number),
                _ => {}
            }
        }
        assert!(here, "it was here until the end");
    }

    pub fn made_up() -> Command {
        crate::calls::program::tests::this_test("calls::line::tests::made_up_line")
    }

    #[test]
    fn reads_what_the_line_says() {
        let read = |s: &str| serde_json::from_str::<LineEvent>(s).ok();
        assert_eq!(
            read(r#"{"ev":"line","state":"ready","can_play_here":true}"#),
            Some(LineEvent::Line {
                state: LineState::Ready,
                can_play_here: true
            })
        );
        for state in ["no_phone", "connecting", "refused"] {
            assert!(
                read(&format!(r#"{{"ev":"line","state":"{state}"}}"#)).is_some(),
                "{state}"
            );
        }
        assert_eq!(
            read(
                r#"{"ev":"call","id":"a","state":"dialing","direction":"out","number":"+12015550142","name":null,"here":true,"muted":false}"#
            ),
            Some(LineEvent::Call(LineCall {
                id: "a".into(),
                state: LineCallState::Dialing,
                direction: Some(Way::Out),
                number: Some("+12015550142".into()),
                name: None,
                here: true,
                muted: false,
            }))
        );
        assert!(read(r#"{"ev":"call","id":"a","state":"ended","direction":null,"number":null,"name":null,"here":false,"muted":false}"#).is_some());
        assert_eq!(
            read(r#"{"ev":"done","do":"dial","ok":false,"why":"no line"}"#),
            Some(LineEvent::Done {
                order: "dial".into(),
                ok: false,
                why: Some("no line".into())
            })
        );
        for other in [
            r#"{"ev":"line","state":"off"}"#,
            r#"{"ev":"gone"}"#,
            r#"{"ev":"levels","id":1}"#,
            "x",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn writes_the_orders_as_agreed() {
        let line = |o: LineOrder| {
            let written = serde_json::to_string(&o).unwrap();
            assert!(written.starts_with(&format!(r#"{{"do":"{}""#, o.name())), "{written}");
            written
        };
        let id = || "a".to_string();
        assert_eq!(line(LineOrder::Here { id: id() }), r#"{"do":"here","id":"a"}"#);
        line(LineOrder::Phone { id: id() });
        line(LineOrder::Answer { id: id() });
        line(LineOrder::Decline { id: id() });
        line(LineOrder::End { id: id() });
        assert_eq!(
            line(LineOrder::Mute { id: id(), on: true }),
            r#"{"do":"mute","id":"a","on":true}"#
        );
        assert_eq!(
            line(LineOrder::Dial {
                number: "+12015550142".into(),
                name: Some("Dana Whitlock".into())
            }),
            r#"{"do":"dial","number":"+12015550142","name":"Dana Whitlock"}"#
        );
    }
}
