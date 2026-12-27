//! Why calls don't come to this PC although the iPhone is connected, for Settings › Calls.

use serde::Serialize;
use windows::core::h;
use windows::Devices::Bluetooth::{
    BluetoothConnectionStatus, BluetoothDevice, BluetoothMajorClass, BluetoothMinorClass,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Management::Deployment::PackageManager;

use super::engine::Status;
use super::line::LineState;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "is")]
pub enum Trouble {
    /// While one is connected to this PC, Windows keeps calls on the iPhone.
    Headset { name: Option<String> },
    /// Windows' own app is there and takes the line first.
    PhoneLink,
    /// Nothing explains it but Windows' update KB5135566 of December 2026, which broke this for every app.
    /// KB5143899 fixes it (Windows build 26300.10253).
    WindowsUpdate,
}

/// Every reason that's true now. Asks Windows, so never on the main thread.
pub fn look(status: &Status) -> Vec<Trouble> {
    let keeps = status.line == LineState::Ready && !status.can_play_here;
    if !status.on || !(status.line_stuck || keeps) {
        return Vec::new();
    }
    decide(status.line_stuck, headset(), phone_link())
}

/// `stuck`: there's no line at all. Else there is one, and calls stay on the iPhone.
fn decide(stuck: bool, headset: Option<Option<String>>, phone_link: bool) -> Vec<Trouble> {
    let mut all = Vec::new();
    all.extend(headset.map(|name| Trouble::Headset { name }));
    all.extend((stuck && phone_link).then_some(Trouble::PhoneLink));
    if stuck && all.is_empty() {
        all.push(Trouble::WindowsUpdate);
    }
    all
}

/// The first Bluetooth headset that's connected to this PC, and its name if it has one.
pub fn headset() -> Option<Option<String>> {
    let connected =
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected).ok()?;
    let found = DeviceInformation::FindAllAsyncAqsFilter(&connected).ok()?.join().ok()?;
    found.into_iter().find_map(|d| {
        let device = BluetoothDevice::FromIdAsync(&d.Id().ok()?).ok()?.join().ok()?;
        let class = device.ClassOfDevice().ok()?;
        let worn = [
            BluetoothMinorClass::AudioVideoWearableHeadset,
            BluetoothMinorClass::AudioVideoHandsFree,
            BluetoothMinorClass::AudioVideoHeadphones,
        ];
        let is =
            class.MajorClass().ok()? == BluetoothMajorClass::AudioVideo && worn.contains(&class.MinorClass().ok()?);
        is.then(|| {
            let name = device.Name().ok()?.to_string();
            Some(name.trim().to_string()).filter(|n| !n.is_empty())
        })
    })
}

fn phone_link() -> bool {
    let found = PackageManager::new()
        .and_then(|m| m.FindPackagesByUserSecurityIdPackageFamilyName(h!(""), h!("Microsoft.YourPhone_8wekyb3d8bbwe")))
        .and_then(|found| found.First());
    found.is_ok_and(|mut f| f.next().is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_every_reason_and_windows_update_only_when_nothing_else_explains_it() {
        let buds = || Some(Some("Kestrel Buds".to_string()));
        let headset = || Trouble::Headset {
            name: Some("Kestrel Buds".into()),
        };
        assert_eq!(decide(true, None, false), [Trouble::WindowsUpdate]);
        assert_eq!(decide(true, None, true), [Trouble::PhoneLink]);
        assert_eq!(decide(true, buds(), true), [headset(), Trouble::PhoneLink]);
        assert_eq!(decide(false, buds(), true), [headset()], "the line is Pickup's");
        assert_eq!(decide(false, None, true), []);
    }

    #[test]
    fn nothing_is_said_while_calls_come_here_or_are_off() {
        let status = |on, line, can_play_here, line_stuck| Status {
            on,
            line,
            can_play_here,
            line_stuck,
            ..Status::default()
        };
        for fine in [
            status(true, LineState::Ready, true, false),
            status(true, LineState::Connecting, false, false),
            status(true, LineState::NoPhone, false, false),
            status(false, LineState::Off, false, false),
        ] {
            assert_eq!(look(&fine), []);
        }
    }

    /// By hand: what's true on this PC. Only reads, and prints no name.
    #[test]
    #[ignore]
    fn read_this_pc() {
        println!("headset {}, Phone Link {}", headset().is_some(), phone_link());
    }
}
