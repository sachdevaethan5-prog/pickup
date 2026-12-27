//! The signal bars the iPhone says over the hands-free link that Windows holds for calls. Windows has the
//! last value of each of the link's indicators and gives it to any program that asks its Bluetooth service,
//! but has no documented way to ask. This is the way its own calls API (PhoneOm.dll) does it, seen on
//! Windows 11 build 26300: the class [`CLASS`], a device by its id, and a value by its number.
//!
//! It only reads. Nothing here dials, answers, moves sound or sets anything. The interfaces are asked for
//! by the numbers they had then, so after an update that changed one of them the signal isn't known.

use std::ffi::c_void;
use std::sync::mpsc;
use std::time::Duration;

use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver};
use windows::core::{h, IUnknown, Interface, Result, GUID, HRESULT, HSTRING};
use windows::ApplicationModel::Calls::{PhoneLineTransport, PhoneLineTransportDevice};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Win32::Foundation::E_POINTER;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::WinRT::RoActivateInstance;

use crate::phone_link::status::{Radio, Signal};

/// How long an answer may take. Usually it's there in a tenth of a millisecond.
const ANSWERS_WITHIN: Duration = Duration::from_secs(3);

const CLASS: &HSTRING = h!("Microsoft.Bluetooth.Profiles.Hfp.Internal.HfpTransportDevice");
/// What each of the three objects is, and where in it the one method is that's called here.
const DEVICES: (GUID, usize) = (GUID::from_u128(0x6410e692_41b6_458c_9a0c_894a373ff3a3), 6);
const DEVICE: (GUID, usize) = (GUID::from_u128(0x3514e650_c277_435d_b5ba_eb76f36ec370), 16);
const LINK: (GUID, usize) = (GUID::from_u128(0xc7975e09_f9fc_4361_b2d8_d495fc2da743), 11);

#[derive(Clone, Copy)]
#[repr(i32)]
enum Indicator {
    Service = 0,
    Signal = 1,
    Connected = 7,
}

/// The bars in the status bar for each signal the link can say, 0 to 5. 1 and 2 were measured against iOS's own
/// bars at the same time. The rest wasn't.
const BARS: [u8; 6] = [0, 1, 2, 3, 4, 4];

fn signal(connected: u8, service: u8, signal: u8) -> Option<Signal> {
    let bars = BARS.get(usize::from(signal)).copied();
    match (connected, service) {
        (1, 0) => Some(Signal {
            bars: 0,
            radio: Radio::None,
        }),
        (1, 1) => bars.map(|bars| Signal {
            bars,
            radio: Radio::Unknown,
        }),
        // Before the link is up all of them are 0.
        _ => None,
    }
}

/// `from` as the interface `what`, or an error if it isn't that any more.
fn is(from: &IUnknown, what: GUID) -> Result<IUnknown> {
    let mut to = std::ptr::null_mut();
    // SAFETY: on success `to` is an interface that's ours to release.
    unsafe {
        from.query(&what, &mut to).ok()?;
        Ok(IUnknown::from_raw(to))
    }
}

fn method(of: &IUnknown, at: usize) -> *const c_void {
    // SAFETY: only for an interface that `is` has checked, whose table is at least that long.
    unsafe { *(*of.as_raw().cast::<*const *const c_void>()).add(at) }
}

/// The hands-free link of one phone, as Windows' Bluetooth service has it.
struct Link(IUnknown);

impl Link {
    /// ponytail: the first iPhone, as the calls helper takes it. Take the one Pickup is connected to if
    /// someone pairs two.
    fn open() -> Result<Option<Link>> {
        let phones = PhoneLineTransportDevice::GetDeviceSelectorForPhoneLineTransport(PhoneLineTransport::Bluetooth)?;
        for phone in DeviceInformation::FindAllAsyncAqsFilter(&phones)?.join()? {
            let id = phone.Id()?;
            // Apple's Bluetooth vendor number.
            if id.to_string().to_ascii_uppercase().contains("VID&0001004C") {
                return Link::of(&id).map(Some);
            }
        }
        Ok(None)
    }

    fn of(id: &HSTRING) -> Result<Link> {
        // SAFETY: the two signatures are what PhoneOm.dll calls at these places of these interfaces. Each
        // gives back an object that's ours to release, or nothing.
        unsafe {
            let devices = is(&RoActivateInstance(CLASS)?.cast()?, DEVICES.0)?;
            let from_id: extern "system" fn(*mut c_void, *mut c_void, *mut *mut c_void) -> HRESULT =
                std::mem::transmute(method(&devices, DEVICES.1));
            let mut device = std::ptr::null_mut();
            from_id(devices.as_raw(), std::mem::transmute_copy(id), &mut device).ok()?;
            let device = is(&owned(device)?, DEVICE.0)?;
            let hands_free: extern "system" fn(*mut c_void, *mut *mut c_void) -> HRESULT =
                std::mem::transmute(method(&device, DEVICE.1));
            let mut link = std::ptr::null_mut();
            hands_free(device.as_raw(), &mut link).ok()?;
            Ok(Link(is(&owned(link)?, LINK.0)?))
        }
    }

    fn says(&self, which: Indicator) -> Result<u8> {
        let mut value = 0;
        // SAFETY: as above. It writes one byte.
        unsafe {
            let value_of: extern "system" fn(*mut c_void, i32, *mut u8) -> HRESULT =
                std::mem::transmute(method(&self.0, LINK.1));
            value_of(self.0.as_raw(), which as i32, &mut value).ok()?;
        }
        Ok(value)
    }

    fn signal(&self) -> Result<Option<Signal>> {
        Ok(signal(
            self.says(Indicator::Connected)?,
            self.says(Indicator::Service)?,
            self.says(Indicator::Signal)?,
        ))
    }
}

/// # Safety
/// `raw` is null, or an interface that's the caller's to release.
unsafe fn owned(raw: *mut c_void) -> Result<IUnknown> {
    match raw.is_null() {
        true => Err(E_POINTER.into()),
        false => Ok(unsafe { IUnknown::from_raw(raw) }),
    }
}

/// Asks on a thread of its own, which sleeps in between.
pub struct HandsFree {
    ask: mpsc::Sender<()>,
    said: UnboundedReceiver<Option<Signal>>,
    /// The last answer is still out.
    late: bool,
}

impl HandsFree {
    pub fn start() -> std::io::Result<HandsFree> {
        let ((ask, asked), (say, said)) = (mpsc::channel(), unbounded_channel());
        std::thread::Builder::new().name("hands-free".into()).spawn(move || {
            // SAFETY: this thread's own, for as long as it's there.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let (mut link, mut works) = (None, true);
            while asked.recv().is_ok() {
                if link.is_none() {
                    link = Link::open().unwrap_or_else(|e| {
                        // Once, and only the code.
                        if std::mem::replace(&mut works, false) {
                            log::info!("signal over Bluetooth: Windows doesn't say it ({:#010x})", e.code().0);
                        }
                        None
                    });
                }
                let signal = link.as_ref().and_then(|l| l.signal().ok()?);
                if signal.is_none() {
                    // It may be another one once the phone is back.
                    link = None;
                }
                if say.send(signal).is_err() {
                    return;
                }
            }
        })?;
        Ok(HandsFree { ask, said, late: false })
    }

    /// The signal now. `None`: not known.
    pub async fn signal(&mut self) -> Option<Signal> {
        if !self.late {
            self.ask.send(()).ok()?;
        }
        let said = tokio::time::timeout(ANSWERS_WITHIN, self.said.recv()).await;
        self.late = said.is_err();
        said.ok()??
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_link_says_as_bars() {
        let said = |bars, radio| Some(Signal { bars, radio });
        assert_eq!(signal(1, 1, 2), said(2, Radio::Unknown), "as measured");
        assert_eq!(signal(1, 1, 5), said(4, Radio::Unknown), "full");
        assert_eq!(signal(1, 0, 0), said(0, Radio::None), "no network");
        // Not connected yet, and numbers that aren't any of them.
        assert_eq!(
            [signal(0, 0, 0), signal(0, 1, 3), signal(1, 1, 9), signal(1, 7, 2)],
            [None; 4]
        );
    }

    /// `cargo test -- --ignored --nocapture the_iphones_own`, with the iPhone connected.
    #[tokio::test]
    #[ignore = "asks the iPhone's own link"]
    async fn the_iphones_own() {
        let mut link = HandsFree::start().unwrap();
        for _ in 0..3 {
            println!("signal: {:?}", link.signal().await);
        }
    }
}
