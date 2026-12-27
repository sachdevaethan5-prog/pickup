//! The iPhone's phone line on this PC. Windows plays a call's sound only through the one packaged app
//! that has registered for the phone (what Phone Link did), and Pickup itself isn't packaged.
//!
//!   pickup-line serve    become the phone's app and obey Pickup until stdin closes, then give the phone back
//!   pickup-line record   record a call when Pickup says so, see record.rs
//!   pickup-line look     what Windows says about the phone, changes nothing
//!   pickup-line undo     give the phone back
//!
//! JSON lines on stdin:  {"do":"here"|"phone"|"answer"|"decline"|"end","id":"..."}, {"do":"mute","id":"...","on":true},
//!                       {"do":"dial","number":"...","name":"..."}
//! JSON lines on stdout: {"ev":"line",...}, {"ev":"call",...} on every change, {"ev":"done",...} once per request.
//! Numbers and names go to Pickup through that pipe and nowhere else.
//! Windows also starts this by itself, without arguments, when a call comes in. Then it ends at once.
#![windows_subsystem = "windows"]
mod record;

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use windows::core::{Error, Result, HSTRING};
use windows::ApplicationModel::Calls::{
    PhoneCall, PhoneCallAudioDevice, PhoneCallDirection, PhoneCallInfo, PhoneCallManager, PhoneCallOperationStatus, PhoneCallStatus,
    PhoneLine, PhoneLineTransport, PhoneLineTransportDevice, PhoneLineWatcher, PhoneLineWatcherEventArgs,
    TransportDeviceAudioRoutingStatus,
};
use windows::Devices::Enumeration::{DeviceAccessStatus, DeviceInformation};
use windows::Foundation::TypedEventHandler;

fn say(line: Value) {
    use std::io::Write;
    // Pickup is gone when this fails. Its closed stdin ends the program in a moment.
    let _ = writeln!(std::io::stdout().lock(), "{line}");
}

fn why(e: &Error) -> String {
    format!("{:#010x} {}", e.code().0, e.message())
}

/// The iPhone among the paired phones: Apple's Bluetooth vendor number is in the id of its hands-free service.
/// ponytail: the first iPhone. Take the one Pickup is connected to if someone pairs two.
fn iphone() -> Result<Option<PhoneLineTransportDevice>> {
    let selector = PhoneLineTransportDevice::GetDeviceSelectorForPhoneLineTransport(PhoneLineTransport::Bluetooth)?;
    for found in DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()? {
        let id = found.Id()?;
        if is_iphone(&id.to_string()) {
            return PhoneLineTransportDevice::FromId(&id).map(Some);
        }
    }
    Ok(None)
}

fn is_iphone(id: &str) -> bool {
    id.to_ascii_uppercase().contains("VID&0001004C")
}

/// Windows' phone line that runs over this phone. It appears a moment after registering.
fn find_line(phone: &PhoneLineTransportDevice) -> Result<Option<PhoneLine>> {
    let watcher = PhoneCallManager::RequestStoreAsync()?.join()?.RequestLineWatcher()?;
    let (tx, rx) = channel();
    watcher.LineAdded(&TypedEventHandler::<PhoneLineWatcher, PhoneLineWatcherEventArgs>::new(move |_, e| {
        if let Some(e) = e.as_ref() {
            let _ = tx.send(e.LineId()?);
        }
        Ok(())
    }))?;
    watcher.Start()?;
    let mine = phone.DeviceId()?.to_string();
    let end = Instant::now() + Duration::from_secs(3);
    let mut found = None;
    while let Some(left) = end.checked_duration_since(Instant::now()) {
        let Ok(id) = rx.recv_timeout(left) else { break };
        let Ok(line) = PhoneLine::FromIdAsync(id).and_then(|l| l.join()) else { continue };
        if line.TransportDeviceId().is_ok_and(|d| d.to_string().eq_ignore_ascii_case(&mine)) {
            found = Some(line);
            break;
        }
    }
    let _ = watcher.Stop();
    Ok(found)
}

struct Held {
    phone: PhoneLineTransportDevice,
    line: Option<PhoneLine>,
}

impl Held {
    fn ready(&self) -> bool {
        self.line.as_ref().is_some_and(|l| l.CanDial().unwrap_or(false))
    }
    fn calls(&self) -> Vec<PhoneCall> {
        let list = self.line.as_ref().and_then(|l| l.GetAllActivePhoneCalls().ok()).and_then(|r| r.AllActivePhoneCalls().ok());
        list.map(|v| v.into_iter().collect()).unwrap_or_default()
    }
}

/// Access, register and connect must happen on one and the same object.
fn take(held: &mut Option<Held>) -> std::result::Result<bool, String> {
    if held.is_none() {
        let Some(phone) = iphone().map_err(|e| why(&e))? else { return Ok(false) };
        let access = phone.RequestAccessAsync().and_then(|a| a.join()).map_err(|e| why(&e))?;
        if access != DeviceAccessStatus::Allowed {
            // 2: off in Settings > Privacy > Phone calls. 3: another app has this phone, or no package.
            return Err(format!("access {}", access.0));
        }
        if !phone.IsRegistered().unwrap_or(false) {
            phone.RegisterApp().map_err(|e| why(&e))?;
        }
        if !phone.IsRegistered().unwrap_or(false) {
            return Err("not registered".into());
        }
        *held = Some(Held { phone, line: None });
    }
    let h = held.as_mut().expect("set above");
    let _ = h.phone.ConnectAsync().and_then(|c| c.join());
    if h.line.is_none() {
        h.line = find_line(&h.phone).map_err(|e| why(&e))?;
    }
    Ok(true)
}

fn state_name(s: PhoneCallStatus) -> &'static str {
    match s {
        PhoneCallStatus::Incoming => "ringing",
        PhoneCallStatus::Dialing => "dialing",
        PhoneCallStatus::Talking => "talking",
        PhoneCallStatus::Held => "held",
        _ => "ended",
    }
}

fn text(s: Result<HSTRING>) -> Value {
    s.ok().map(|s| s.to_string()).filter(|s| !s.is_empty()).map_or(Value::Null, Value::String)
}

fn describe(call: &PhoneCall, id: &str) -> Value {
    let info: Option<PhoneCallInfo> = call.GetPhoneCallInfo().ok();
    let info = info.as_ref();
    json!({
        "ev": "call", "id": id,
        "state": state_name(call.Status().unwrap_or(PhoneCallStatus::Lost)),
        "direction": match info.and_then(|i| i.CallDirection().ok()) {
            Some(PhoneCallDirection::Incoming) => json!("in"),
            Some(PhoneCallDirection::Outgoing) => json!("out"),
            _ => Value::Null,
        },
        "number": info.map_or(Value::Null, |i| text(i.PhoneNumber())),
        "name": info.map_or(Value::Null, |i| text(i.DisplayName())),
        "here": call.AudioDevice().is_ok_and(|a| a == PhoneCallAudioDevice::LocalDevice),
        "muted": call.IsMuted().unwrap_or(false),
    })
}

/// What Pickup has to hear: each call that changed, and "ended" once for each that is over or gone from Windows' list.
/// Windows keeps an ended call in the list for a while. One that was over before it was ever told is not news.
fn news(told: &mut HashMap<String, Value>, now: Vec<(String, Value)>) -> Vec<Value> {
    let mut out = Vec::new();
    let gone: Vec<String> = told.keys().filter(|id| !now.iter().any(|(n, _)| n == *id)).cloned().collect();
    for id in gone {
        let mut last = told.remove(&id).expect("just listed");
        if last["state"] != "ended" {
            last["state"] = json!("ended");
            last["here"] = json!(false);
            out.push(last);
        }
    }
    for (id, call) in now {
        let known = told.get(&id);
        if known == Some(&call) || (call["state"] == "ended" && known.is_none_or(|k| k["state"] == "ended")) {
            continue;
        }
        out.push(call.clone());
        told.insert(id, call);
    }
    out
}

fn obey(ask: &Value, held: Option<&Held>) -> std::result::Result<(), String> {
    let held = held.filter(|h| h.ready()).ok_or("no line")?;
    let word = |k: &str| ask[k].as_str().unwrap_or_default();
    let status = if word("do") == "dial" {
        let number = word("number");
        if !dialable(number) {
            return Err("not a number".into());
        }
        let line = held.line.as_ref().ok_or("no line")?;
        line.DialWithResult(&number.into(), &word("name").into()).and_then(|r| r.DialCallStatus())
    } else {
        let call = held.calls().into_iter().find(|c| c.CallId().is_ok_and(|i| i == word("id"))).ok_or("no such call")?;
        match word("do") {
            "here" => call.ChangeAudioDevice(PhoneCallAudioDevice::LocalDevice),
            "phone" => call.ChangeAudioDevice(PhoneCallAudioDevice::RemoteDevice),
            "answer" => call.AcceptIncoming(),
            "decline" => call.RejectIncoming(),
            "end" => call.End(),
            "mute" if ask["on"] == true => call.Mute(),
            "mute" => call.Unmute(),
            _ => return Err("unknown request".into()),
        }
    };
    match status {
        Ok(PhoneCallOperationStatus::Succeeded) => Ok(()),
        Ok(s) => Err(format!("Windows answered {}", s.0)),
        Err(e) => Err(why(&e)),
    }
}

/// A plain phone number. No * or #, so nothing sent here can run one of the carrier's codes.
fn dialable(number: &str) -> bool {
    let digits = number.strip_prefix('+').unwrap_or(number);
    (3..=15).contains(&digits.len()) && digits.bytes().all(|b| b.is_ascii_digit())
}

fn serve(asks: Receiver<Value>) {
    let mut held: Option<Held> = None;
    let (mut told_line, mut told) = (Value::Null, HashMap::new());
    let (mut try_again, mut pause) = (Instant::now(), 2);
    loop {
        let mut refused = None;
        if !held.as_ref().is_some_and(Held::ready) && Instant::now() >= try_again {
            match take(&mut held) {
                Ok(_) => {}
                Err(e) => (held, refused) = (None, Some(e)),
            }
            // The phone out of reach is normal, so it's asked less and less often, once a minute at most.
            pause = if held.as_ref().is_some_and(Held::ready) { 2 } else { (pause * 2).min(60) };
            try_again = Instant::now() + Duration::from_secs(pause);
        }
        let state = match &held {
            Some(h) if h.ready() => "ready",
            Some(_) => "connecting",
            None if refused.is_some() => "refused",
            None if told_line["state"] == "refused" => "refused",
            None => "no_phone",
        };
        // Windows keeps calls on the phone while a Bluetooth headset is connected to this PC.
        let here = held.as_ref().and_then(|h| h.phone.AudioRoutingStatus().ok());
        let line = json!({"ev": "line", "state": state, "why": refused, "can_play_here": here == Some(TransportDeviceAudioRoutingStatus::CanRouteToLocalDevice)});
        if line["state"] != told_line["state"] || line["can_play_here"] != told_line["can_play_here"] {
            say(line.clone());
            told_line = line;
        }
        let calls = held.as_ref().map(Held::calls).unwrap_or_default();
        let now = calls.iter().filter_map(|c| c.CallId().ok().map(|i| i.to_string()).map(|i| (i.clone(), describe(c, &i)))).collect();
        news(&mut told, now).into_iter().for_each(say);
        // ponytail: looks 4 times a second (a cheap question to Windows). Its change events if that ever shows in the battery.
        match asks.recv_timeout(Duration::from_millis(250)) {
            Ok(ask) => {
                let done = obey(&ask, held.as_ref());
                say(json!({"ev": "done", "do": ask["do"], "id": ask["id"], "ok": done.is_ok(), "why": done.err()}));
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    if let Some(h) = held {
        let _ = h.phone.UnregisterApp();
    }
}

fn main() {
    let what = std::env::args().nth(1).unwrap_or_default();
    match what.as_str() {
        "serve" => {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                for line in std::io::stdin().lines().map_while(std::result::Result::ok) {
                    if let Ok(ask) = serde_json::from_str(&line) {
                        if tx.send(ask).is_err() {
                            break;
                        }
                    }
                }
            });
            serve(rx);
        }
        "record" => record::serve(),
        "look" | "undo" => match iphone() {
            Ok(Some(phone)) => {
                let access = phone.RequestAccessAsync().and_then(|a| a.join()).map(|a| a.0).ok();
                if what == "undo" {
                    let _ = phone.UnregisterApp();
                }
                let line = find_line(&phone).ok().flatten();
                say(json!({"phone": true, "access": access, "registered": phone.IsRegistered().ok(), "line": line.is_some(),
                    // 1: no signal, 5: its own network, 6 and 7: roaming (Windows' PhoneNetworkState).
                    "network": line.as_ref().and_then(|l| l.NetworkState().ok()).map(|n| n.0),
                    "network_name": line.as_ref().map(|l| text(l.NetworkName())),
                    "can_dial": line.and_then(|l| l.CanDial().ok()), "sound": phone.AudioRoutingStatus().map(|s| s.0).ok()}));
            }
            Ok(None) => say(json!({"phone": false})),
            Err(e) => say(json!({"error": why(&e)})),
        },
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn call(state: &str) -> Vec<(String, Value)> {
        vec![("a".into(), json!({"id": "a", "state": state, "here": state == "talking"}))]
    }

    #[test]
    fn each_change_is_told_once_and_every_call_ends_once() {
        let mut told = HashMap::new();
        assert!(news(&mut told, call("ended")).is_empty(), "a call from before the start is not news");
        assert_eq!(news(&mut told, call("dialing")).len(), 1);
        assert!(news(&mut told, call("dialing")).is_empty());
        assert_eq!(news(&mut told, call("talking"))[0]["here"], true);
        assert_eq!(news(&mut told, call("ended"))[0]["state"], "ended");
        assert!(news(&mut told, call("ended")).is_empty(), "Windows lists it a while longer");
        assert!(news(&mut told, vec![]).is_empty(), "and then it's gone without a second end");
        news(&mut told, call("talking"));
        let end = news(&mut told, vec![]);
        assert_eq!((end.len(), &end[0]["state"], &end[0]["here"]), (1, &json!("ended"), &json!(false)), "the line dropped");
    }

    #[test]
    fn only_plain_numbers_are_dialed() {
        for yes in ["+15555550142", "5555550142", "911"] {
            assert!(dialable(yes), "{yes}");
        }
        for no in ["", "+", "*21*5555550142#", "555 555 0142", "tel:5555550142", "+1555555014200000", "55a5550142"] {
            assert!(!dialable(no), "{no}");
        }
    }

    #[test]
    fn only_an_iphone_is_taken() {
        assert!(is_iphone(r"\\?\BTHENUM#{0000111f}_HCIBYPASS_VID&0001004c_PID&7808#x"));
        assert!(!is_iphone(r"\\?\BTHENUM#{0000111f}_VID&00010075_PID&0100#x"));
    }
}
