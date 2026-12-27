//! Puts one service on the network through Windows' own mDNS (DnsServiceRegister) and takes it away
//! again when dropped. Windows' DNS service does the talking, so this needs no crate and no opening in
//! the firewall. It announces on every network the PC is on, so whoever publishes looks at those first
//! (`tugboat::net::home`).

use std::ffi::c_void;
use std::net::Ipv4Addr;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::DNS_REQUEST_PENDING;
use windows::Win32::NetworkManagement::Dns::{
    DnsServiceConstructInstance, DnsServiceDeRegister, DnsServiceFreeInstance, DnsServiceRegister,
    DNS_QUERY_REQUEST_VERSION1, DNS_SERVICE_INSTANCE, DNS_SERVICE_REGISTER_REQUEST,
};

/// Windows tries the name out on the network first, which takes it about a second.
const ANSWER: Duration = Duration::from_secs(10);

pub struct Advert(Option<Registered>);

struct Registered {
    request: Box<DNS_SERVICE_REGISTER_REQUEST>,
    answers: Receiver<u32>,
    /// Windows calls back with a pointer to this, so it stays put until the service is gone.
    sender: *mut Sender<u32>,
}

// SAFETY: the pointers in it are its own, and Windows takes these calls from any thread.
unsafe impl Send for Registered {}

unsafe extern "system" fn answered(status: u32, sender: *const c_void, instance: *const DNS_SERVICE_INSTANCE) {
    // SAFETY: `sender` lives until Windows has answered for the last time (see `take_down`), and the
    // instance handed over here is ours to free.
    unsafe {
        let _ = (*(sender as *const Sender<u32>)).send(status);
        if !instance.is_null() {
            DnsServiceFreeInstance(instance);
        }
    }
}

impl Advert {
    /// Announce `service`, a full name like `abc._http._tcp.local`, at `host`, `ip` and `port`. Waits
    /// until Windows says it's out.
    pub fn publish(
        service: &str,
        host: &str,
        (ip, adapter): (Ipv4Addr, u32),
        port: u16,
        txt: &[(String, String)],
    ) -> Result<Advert, String> {
        let wide = |s: &String| HSTRING::from(s.as_str());
        let (keys, values): (Vec<HSTRING>, Vec<HSTRING>) = txt.iter().map(|(k, v)| (wide(k), wide(v))).unzip();
        let pointers = |of: &[HSTRING]| of.iter().map(|s| PCWSTR(s.as_ptr())).collect::<Vec<_>>();
        let (keys, values) = (&keys, &values);
        let (key_list, value_list) = (pointers(keys), pointers(values));
        // SAFETY: Windows copies everything it's given here before it returns.
        let instance = unsafe {
            DnsServiceConstructInstance(
                &HSTRING::from(service),
                &HSTRING::from(host),
                Some(&u32::from(ip)),
                None,
                port,
                0,
                0,
                txt.len() as u32,
                key_list.as_ptr(),
                value_list.as_ptr(),
            )
        };
        if instance.is_null() {
            return Err("Windows couldn't build it".into());
        }
        let (tx, answers) = channel();
        let sender = Box::into_raw(Box::new(tx));
        let request = Box::new(DNS_SERVICE_REGISTER_REQUEST {
            Version: DNS_QUERY_REQUEST_VERSION1.0,
            InterfaceIndex: adapter,
            pServiceInstance: instance,
            pRegisterCompletionCallback: Some(answered),
            pQueryContext: sender as *mut c_void,
            ..Default::default()
        });
        // SAFETY: the request, the instance and the sender all outlive the registration.
        let began = unsafe { DnsServiceRegister(&*request, None) };
        if began != DNS_REQUEST_PENDING as u32 {
            // SAFETY: it never started, so nothing calls back.
            unsafe {
                DnsServiceFreeInstance(instance);
                drop(Box::from_raw(sender));
            }
            return Err(format!("Windows error {began}"));
        }
        let advert = Registered {
            request,
            answers,
            sender,
        };
        let answer = advert.answers.recv_timeout(ANSWER);
        let advert = Advert(Some(advert));
        match answer {
            Ok(0) => Ok(advert),
            Ok(code) => Err(format!("Windows error {code}")),
            Err(_) => Err("Windows didn't answer".into()),
        }
    }
}

impl Registered {
    fn take_down(self) {
        // SAFETY: the same request it was registered with. What Windows may still use is only freed
        // after its answer. Without one, that little is left alone.
        unsafe {
            let began = DnsServiceDeRegister(&*self.request, None);
            if began != DNS_REQUEST_PENDING as u32 || self.answers.recv_timeout(ANSWER).is_ok() {
                DnsServiceFreeInstance(self.request.pServiceInstance);
                drop(Box::from_raw(self.sender));
            } else {
                std::mem::forget(self.request);
            }
        }
    }
}

impl Drop for Advert {
    fn drop(&mut self) {
        // Windows takes a moment to say goodbye, which whoever drops this shouldn't wait for.
        if let Some(it) = self.0.take() {
            std::thread::spawn(move || it.take_down());
        }
    }
}
