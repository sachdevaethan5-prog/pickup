//! The calls on the iPhone right now. iOS shows a ringing call as a notification of category 1 and,
//! since iOS 27, a call that's going on as one of category 12, which it takes away when the call ends
//! (seen on hardware, 2026-12-25). So this is known without any link of its own.
//!
//! `known` says whether the list can be trusted: not while Bluetooth is down or the phone is still
//! repeating what's on it. A call that vanished in that time may be over or not.

use serde::Serialize;

use crate::ancs::Category;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCall {
    /// The notification's id on the phone, good until the link drops.
    #[serde(skip)]
    pub uid: u32,
    /// Empty until the phone has said more about it.
    pub app_id: String,
    /// The other side's name or number, as the phone shows it.
    pub title: String,
    /// Going on, not just ringing. A call out counts from when it starts dialing.
    pub talking: bool,
    /// Unix ms when this PC heard of it.
    pub since: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhoneCalls {
    pub known: bool,
    pub calls: Vec<PhoneCall>,
}

/// Each says whether it changed anything.
impl PhoneCalls {
    pub fn added(&mut self, uid: u32, category: Category, now: i64) -> bool {
        let talking = match category {
            Category::ActiveCall => true,
            Category::IncomingCall => false,
            _ => return false,
        };
        if self.calls.iter().any(|c| c.uid == uid) {
            return false;
        }
        self.calls.push(PhoneCall {
            uid,
            app_id: String::new(),
            title: String::new(),
            talking,
            since: now,
        });
        true
    }

    pub fn details(&mut self, uid: u32, app_id: &str, title: &str) -> bool {
        let Some(c) = self.calls.iter_mut().find(|c| c.uid == uid) else {
            return false;
        };
        let changed = c.app_id != app_id || c.title != title;
        c.app_id = app_id.into();
        c.title = title.into();
        changed
    }

    pub fn removed(&mut self, uid: u32) -> bool {
        let before = self.calls.len();
        self.calls.retain(|c| c.uid != uid);
        self.calls.len() != before
    }

    /// The ones going on, to ask the phone about.
    pub fn talking(&self) -> impl Iterator<Item = u32> + '_ {
        self.calls.iter().filter(|c| c.talking).map(|c| c.uid)
    }

    pub fn trust(&mut self, known: bool) -> bool {
        std::mem::replace(&mut self.known, known) != known
    }

    /// The link is gone, and the ids with it.
    pub fn lost(&mut self) -> bool {
        std::mem::take(self) != Self::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_ringing_and_going_calls_and_nothing_else() {
        let mut p = PhoneCalls::default();
        assert!(p.trust(true));
        assert!(!p.added(1, Category::MissedCall, 5));
        assert!(!p.added(2, Category::Other, 5));
        assert!(p.added(3, Category::IncomingCall, 10));
        assert!(!p.added(3, Category::IncomingCall, 11), "said again");
        assert!(p.details(3, "com.apple.mobilephone", "Dana Miller"));
        assert!(!p.details(3, "com.apple.mobilephone", "Dana Miller"));
        // Answered: one goes, the other comes.
        assert!(p.removed(3));
        assert!(p.added(4, Category::ActiveCall, 20));
        assert_eq!((p.calls.len(), p.calls[0].talking, p.calls[0].since), (1, true, 20));
        assert_eq!(p.talking().collect::<Vec<_>>(), [4]);
        assert!(p.removed(4));
        assert!(!p.removed(4));
        assert_eq!(
            p,
            PhoneCalls {
                known: true,
                calls: vec![]
            }
        );
    }

    #[test]
    fn a_dropped_link_forgets_the_calls_and_is_not_to_be_trusted() {
        let mut p = PhoneCalls::default();
        assert!(!p.lost());
        p.trust(true);
        p.added(4, Category::ActiveCall, 20);
        assert!(p.lost());
        assert_eq!(p, PhoneCalls::default());
        assert!(!p.known);
    }
}
