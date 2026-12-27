use std::sync::Mutex;

use tug_bridge::protocol::PhoneApp;

use super::*;
use crate::phone_link::engine::Picture;
use crate::phone_link::screen::{App, Frame};

const NOW: i64 = 1_798_135_200_000;

/// Messages with one conversation open, made up. Every touch but the ones a send needs panics.
struct Fake {
    header: &'static str,
    /// The header from this look on.
    then: Option<(usize, &'static str)>,
    held: Mutex<String>,
    cursor: Mutex<bool>,
    sent: Mutex<Vec<String>>,
    looks: Mutex<usize>,
    /// What the phone makes of what's typed.
    types: fn(&str) -> String,
    /// Pressing Send does nothing, or isn't confirmed.
    dead: bool,
    unsure: bool,
    call: bool,
    /// From this step on it gives only that.
    ends: Option<(usize, Trouble)>,
}

fn fake(header: &'static str) -> Fake {
    Fake {
        header,
        then: None,
        held: Mutex::default(),
        cursor: Mutex::default(),
        sent: Mutex::default(),
        looks: Mutex::default(),
        types: |t| t.into(),
        dead: false,
        unsure: false,
        call: false,
        ends: None,
    }
}

fn item(kind: &str, label: &str, (x, y, w, h): (f64, f64, f64, f64)) -> Item {
    Item {
        kind: kind.into(),
        label: label.into(),
        frame: Frame { x, y, w, h },
        enabled: true,
        ..Item::default()
    }
}

impl Fake {
    fn screen(&self, look: usize) -> Screen {
        let header = self
            .then
            .filter(|(from, _)| look >= *from)
            .map_or(self.header, |(_, h)| h);
        let held = self.held.lock().unwrap().clone();
        let mut items = vec![
            item("button", "Back", (8.0, 60.0, 44.0, 44.0)),
            Item {
                value: Some("Show Conversation Details".into()),
                ..item("button", header, (150.0, 70.0, 140.0, 40.0))
            },
            item("text", "Today 5:42 PM", (140.0, 200.0, 160.0, 16.0)),
            item("text", "Dana Cole", (30.0, 230.0, 90.0, 16.0)),
            item("text", "who brings bread", (16.0, 260.0, 220.0, 40.0)),
            Item {
                focused: *self.cursor.lock().unwrap(),
                value: Some(if held.is_empty() {
                    "iMessage".into()
                } else {
                    held.clone()
                }),
                ..item("text_field", "Message", (60.0, 890.0, 300.0, 40.0))
            },
        ];
        items.push(match held.is_empty() {
            true => item("button", "Dictate", (380.0, 890.0, 40.0, 40.0)),
            false => item("button", "Send", (380.0, 890.0, 40.0, 40.0)),
        });
        if self.call {
            items.push(item("button", "Decline", (20.0, 20.0, 60.0, 30.0)));
            items.push(item("button", "Accept", (120.0, 20.0, 60.0, 30.0)));
        }
        Screen {
            width: 440.0,
            height: 956.0,
            apps: vec![App {
                id: Some(messages::MESSAGES.into()),
                name: None,
            }],
            items,
            ..Screen::default()
        }
    }
}

impl Phone for Fake {
    async fn look(&self, _: bool) -> Result<(Screen, Option<Picture>), Trouble> {
        Ok((self.screen(0), None))
    }

    async fn step(
        &self,
        decide: impl FnOnce(&Screen) -> Result<Step, Trouble> + Send,
    ) -> Result<Option<Picture>, Trouble> {
        let look = {
            let mut looks = self.looks.lock().unwrap();
            *looks += 1;
            *looks
        };
        if let Some((_, t)) = self.ends.as_ref().filter(|(from, _)| look >= *from) {
            return Err(t.clone());
        }
        let s = self.screen(look);
        match decide(&s)?.act {
            None => {}
            Some(Act::Type(t)) => {
                assert!(*self.cursor.lock().unwrap(), "typed with no cursor");
                *self.held.lock().unwrap() = (self.types)(&t);
            }
            Some(Act::Tap(x, y)) => {
                let on = s.items.iter().find(|i| i.frame.has((x, y))).unwrap();
                match on.label.as_str() {
                    "Message" => *self.cursor.lock().unwrap() = true,
                    "Send" if self.dead => {}
                    "Send" => {
                        let said = std::mem::take(&mut *self.held.lock().unwrap());
                        self.sent.lock().unwrap().push(said);
                        if self.unsure {
                            return Err(Trouble::Unsure);
                        }
                    }
                    // To the list, to look for it there: that's `messages::read`'s, and tested there.
                    "Back" => return Err(Trouble::NoList),
                    other => panic!("it touched {other}"),
                }
            }
            Some(Act::Open(_) | Act::Drag(..) | Act::Page(..)) => {}
            Some(act) => panic!("it did {act:?}"),
        }
        Ok(None)
    }

    async fn apps(&self, _: Option<&str>) -> Result<Vec<PhoneApp>, Trouble> {
        Ok(Vec::new())
    }

    async fn picture(&self) -> Result<Picture, Trouble> {
        Err(Trouble::NoList)
    }
}

fn crew() -> Group {
    Group {
        name: "Bakery crew".into(),
        said: vec!["who brings bread".into(), "see you at 9".into()],
        people: ["Dana Cole", "Robin Park"].map(String::from).to_vec(),
        now: NOW,
        zone: Resolver::Fixed(0),
    }
}

fn sent(phone: &Fake) -> Vec<String> {
    phone.sent.lock().unwrap().clone()
}

#[tokio::test]
async fn it_goes_to_the_group_once() {
    for header in ["Bakery crew", "Bakery crew, 5 people"] {
        let phone = fake(header);
        assert_eq!(send(&phone, &crew(), "I'll bring some").await, Went::Sent);
        assert_eq!(sent(&phone), ["I'll bring some"]);
    }
    // Other quotes and a capital letter are the phone's own doing.
    let phone = Fake {
        types: |t| t.replace('\'', "\u{2019}"),
        ..fake("Bakery crew")
    };
    assert_eq!(send(&phone, &crew(), "I'll bring some").await, Went::Sent);
}

#[tokio::test]
async fn it_goes_nowhere_when_it_may_be_somebody_else() {
    let not = |w: Went| matches!(w, Went::Not(_));
    // Another conversation, one of its members, one with a name that only starts like it.
    for header in ["Dana Cole", "Bakery", "Bakery crew, old"] {
        let phone = fake(header);
        assert!(not(send(&phone, &crew(), "hi").await), "{header}");
        assert!(sent(&phone).is_empty());
    }
    // One with the very same name and other texts.
    let phone = fake("Bakery crew");
    let other = Group {
        said: vec!["see you at 9".into()],
        ..crew()
    };
    assert!(not(send(&phone, &other, "hi").await));
    // A person with that name.
    let mut like_a_person = crew();
    like_a_person.people.push("Bakery Crew".into());
    assert!(not(send(&phone, &like_a_person, "hi").await));
    assert!(sent(&phone).is_empty() && phone.held.lock().unwrap().is_empty());
}

#[tokio::test]
async fn it_stops_when_another_conversation_comes_in_front() {
    // Whichever look that is, nothing goes to them.
    for from in 1..12 {
        let phone = Fake {
            then: Some((from, "Dana Cole")),
            ..fake("Bakery crew")
        };
        let went = send(&phone, &crew(), "hi").await;
        let said = sent(&phone);
        match said.len() {
            0 => assert!(matches!(went, Went::Not(_)), "{from}: {went:?}"),
            // Pressed while it was the group, and then it couldn't be seen to have gone.
            _ => assert!(matches!(went, Went::Unsure(_) | Went::Sent), "{from}: {went:?}"),
        }
    }
}

#[tokio::test]
async fn a_text_is_only_taken_back_while_nothing_of_it_is_on_the_phone() {
    for (why, clean) in [
        (Trouble::CalledOff, Went::TakenBack),
        (Trouble::Locked, Went::Locked),
        (Trouble::AppLocked("Messages".into()), Went::Locked),
    ] {
        let mut cleanly = 0;
        for from in 1..12 {
            let phone = Fake {
                ends: Some((from, why.clone())),
                ..fake("Bakery crew")
            };
            let went = send(&phone, &crew(), "hi").await;
            let there = !phone.held.lock().unwrap().is_empty();
            match went {
                w if w == clean => {
                    assert!(!there && sent(&phone).is_empty(), "{from}");
                    cleanly += 1;
                }
                Went::Not(said) => assert!(there && said.contains("may still be"), "{from}: {said}"),
                Went::Unsure(_) | Went::Sent => assert_eq!(sent(&phone).len(), 1, "{from}"),
                w => panic!("{from}: {w:?}"),
            }
        }
        assert!(cleanly > 0);
    }
}

#[tokio::test]
async fn a_draft_a_call_and_a_changed_text_stop_it() {
    let phone = fake("Bakery crew");
    *phone.held.lock().unwrap() = "half a thought".into();
    assert!(matches!(send(&phone, &crew(), "hi").await, Went::Not(_)));
    assert_eq!(*phone.held.lock().unwrap(), "half a thought");

    let phone = Fake {
        call: true,
        ..fake("Bakery crew")
    };
    assert!(matches!(send(&phone, &crew(), "hi").await, Went::Not(_)));

    let phone = Fake {
        types: |_| "ho".into(),
        ..fake("Bakery crew")
    };
    let Went::Not(why) = send(&phone, &crew(), "hi").await else {
        panic!("it sent something else")
    };
    assert!(why.contains("not sent") && sent(&phone).is_empty());
}

#[tokio::test]
async fn once_send_was_pressed_it_never_says_not_sent() {
    let phone = Fake {
        dead: true,
        ..fake("Bakery crew")
    };
    assert!(matches!(send(&phone, &crew(), "hi").await, Went::Unsure(_)));
    let phone = Fake {
        unsure: true,
        ..fake("Bakery crew")
    };
    assert!(matches!(send(&phone, &crew(), "hi").await, Went::Unsure(_)));
    assert_eq!(sent(&phone).len(), 1);
}

#[tokio::test]
async fn what_a_try_before_left_in_the_box_is_sent_and_not_typed_again() {
    let phone = fake("Bakery crew");
    *phone.held.lock().unwrap() = "hi".into();
    assert_eq!(send(&phone, &crew(), "hi").await, Went::Sent);
    assert_eq!(sent(&phone), ["hi"]);
}
