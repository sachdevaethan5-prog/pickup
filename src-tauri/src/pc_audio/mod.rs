//! "Play iPhone audio on this PC": the PC becomes a Bluetooth speaker (A2DP sink) for the paired
//! iPhone, through Windows' AudioPlaybackConnection (Windows 10 version 2004 and later).
//!
//! Turning it on finds the iPhone among the devices Windows can play audio from, creates the
//! connection, starts it and opens it. While it's open the iPhone lists this PC as an audio output
//! and its sound comes out of the PC's default speakers, so tug keeps the connection object alive
//! exactly as long as it's on, and lets it go on Stop, Forget, a phone switch and quitting.
//! Windows closing it (the phone went away, or picked another speaker) shows as off with Reconnect.
//!
//! Off means off. Once started, Windows goes on letting the iPhone in after the connection is closed:
//! it was back by itself 2.6 s later, and again whenever it played something. So letting go also
//! switches Windows' "audio source" service for this iPhone off and straight on again
//! (`policy::cycle`, 7 to 10 s, no administrator needed), which ends that and leaves nothing
//! switched off. A note on disk (`Note`) from before the opening until that's done lets the next
//! start, or the uninstaller, finish it after a crash or a shutdown. An iPhone whose sound is already
//! here without anyone having asked is sent away the same way, at the start and when it connects.
//!
//! Off by default. "Turn on automatically when my iPhone connects" is remembered for one phone (by
//! its device id) and only when the owner switches it on.
//!
//! The decisions live in `policy` (pure, tested); this file is the bookkeeping, and `io` the thin
//! Windows side. Every Windows call runs on a helper thread with a time limit
//! (`ble::winrt::off_thread`), so a stuck Bluetooth stack can't hold a command or the runtime.
//! Opening, closing and switching the service happen strictly one after the other, on one thread
//! (`tug-pc-audio`): asking Windows for the connection while its service is off fails, and crashed a
//! test program.

pub mod policy;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use crate::state::{keys, take_newer, ConnectionState, DeviceStatus, Shared};
pub use policy::PcAudioStatus;
use policy::{Action, Cycled, Input, Machine, PcAudioProblem, PcAudioState, PhoneIds};

/// The event carrying `PcAudioStatus` to the UI.
pub const EVENT: &str = "pc-audio";

/// After the iPhone connects, how long to wait before turning on by itself: the link's own setup
/// (notifications, texts) goes first, and a phone that only blipped in range is left alone.
const AUTO_DELAY: Duration = Duration::from_secs(5);

/// After an attempt that failed, when to look whether the iPhone came in all the same.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// How long Windows gets to close the connection before the iPhone's audio service is switched off
/// all the same. Without music it takes about 0.3 s. While music streams it hangs for more than 5 s
/// and the sound stays on the PC; switching the service off is what ends both (seen 2026-12-25).
const CLOSE_HEAD_START: Duration = Duration::from_millis(300);

/// How long to wait for a close that's still hanging after that, before anything else is opened.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// How long Forget waits for the iPhone's audio to be let go, before its pairing is removed.
const FORGET_WAIT: Duration = Duration::from_secs(15);

pub struct PcAudio {
    shared: Arc<Shared>,
    me: Weak<PcAudio>,
    inner: Mutex<Inner>,
    note: Note,
    jobs: Sender<Job>,
}

/// What the `tug-pc-audio` thread does, one at a time and in order.
enum Job {
    /// Open the connection for this attempt, if it's still wanted.
    Open(u64),
    /// Close this connection and keep the iPhone out.
    LetGo(Option<io::Live>),
    /// Is the iPhone's sound here without anyone having asked? Then keep it out.
    Look,
    /// Everything before this is done.
    Tell(Sender<()>),
}

/// Windows closing a connection on a thread of its own, and still at it.
struct Closing(Receiver<()>);

impl Closing {
    /// Run `close` on a helper thread. `None` when it was done within `wait`.
    fn start(close: impl FnOnce() + Send + 'static, wait: Duration) -> Option<Self> {
        let (tx, rx) = channel();
        let spawned = std::thread::Builder::new()
            .name("tug-pc-audio-close".into())
            .spawn(move || {
                close();
                let _ = tx.send(());
            });
        if let Err(e) = spawned {
            // The closure, and with it the last reference to the connection, is dropped.
            log::warn!("PC audio: couldn't start closing the connection: {e}");
            return None;
        }
        rx.recv_timeout(wait).is_err().then_some(Self(rx))
    }

    /// Wait for the rest of it. Whether it finished.
    fn finish(self, wait: Duration) -> bool {
        let done = self.0.recv_timeout(wait).is_ok();
        if !done {
            log::warn!("PC audio: Windows is still closing the connection");
        }
        done
    }
}

/// The note that this PC's audio connection to an iPhone was opened and not yet fully let go: a
/// small file with the iPhone's Bluetooth address, in Pickup's own local folder. A file and not a
/// setting, so the uninstaller's step can read it without opening the database.
struct Note(PathBuf);

impl Note {
    fn new(local_dir: &Path) -> Self {
        Self(local_dir.join("pc-audio-open"))
    }

    fn read(&self) -> Option<String> {
        policy::address_from_device_id(std::fs::read_to_string(&self.0).ok()?.trim())
    }

    fn write(&self, address: &str) {
        if let Err(e) = std::fs::write(&self.0, address) {
            log::warn!("PC audio: couldn't save the note that it's open: {e}");
        }
    }

    fn clear(&self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// The uninstaller's part: if Pickup was closed while the iPhone's sound was on (or in the middle of
/// letting go), finish that now, so nothing stays open or switched off after Pickup is gone.
pub fn finish_leftover(local_dir: &Path) {
    let note = Note::new(local_dir);
    if let Some(address) = note.read() {
        if matches!(io::keep_out(&address), Ok(Cycled::Done)) {
            note.clear();
        }
    }
}

#[derive(Default)]
struct Inner {
    machine: Machine,
    /// The open connection while it's on. Dropping it closes it.
    live: Option<io::Live>,
    supported: bool,
    /// The phone and whether it was connected at the last status update.
    last_device: Option<String>,
    last_connected: bool,
    /// What the UI was last sent (with its `rev`), so it only hears about changes.
    sent: Option<PcAudioStatus>,
    /// The newest device status the hook has seen (`DeviceStatus::rev`): a late hook carrying an
    /// older status is ignored, so the automatic switch follows the real connection.
    status_rev: u64,
    /// When an iPhone that came in unasked was last sent away (`policy::may_send_away`).
    sent_away: Vec<Instant>,
}

impl PcAudio {
    pub fn new(shared: Arc<Shared>, local_dir: &Path) -> Arc<Self> {
        let (jobs, todo) = channel();
        let pc_audio = Arc::new_cyclic(|me| Self {
            shared,
            me: me.clone(),
            inner: Mutex::default(),
            note: Note::new(local_dir),
            jobs,
        });
        let me = pc_audio.me.clone();
        let spawned = std::thread::Builder::new()
            .name("tug-pc-audio".into())
            .spawn(move || Self::work(me, todo));
        if let Err(e) = spawned {
            log::warn!("PC audio: couldn't start its thread: {e}");
        }
        pc_audio
    }

    /// The `tug-pc-audio` thread.
    fn work(me: Weak<Self>, todo: Receiver<Job>) {
        for job in todo {
            let Some(me) = me.upgrade() else { return };
            match job {
                Job::Open(attempt) => me.open(attempt),
                Job::LetGo(live) => me.let_go(live),
                Job::Look => me.look(),
                Job::Tell(tx) => drop(tx.send(())),
            }
        }
    }

    fn todo(&self, job: Job) {
        let _ = self.jobs.send(job);
    }

    fn look_in(&self, wait: Duration) {
        let me = self.me.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(wait).await;
            if let Some(me) = me.upgrade() {
                me.todo(Job::Look);
            }
        });
    }

    fn open(&self, attempt: u64) {
        // Stopped again while it waited its turn.
        if !self.lock().machine.waiting_for(attempt) {
            return;
        }
        // A note from before: the service may still be off.
        if let Some(address) = self.note.read() {
            if let Err(e) = io::switch_on(&address) {
                log::warn!("PC audio: the iPhone's audio service doesn't go back on (0x{e:X})");
                let problem = Some(PcAudioProblem::Blocked);
                self.step(Input::Opened { attempt, problem }, None);
                return;
            }
        }
        let phone = self.phone_ids();
        let (me, closed) = (self.me.clone(), self.me.clone());
        let before_start = move |id: &str| {
            if let (Some(me), Some(address)) = (me.upgrade(), policy::address_from_audio_id(id)) {
                me.note.write(&address);
            }
        };
        let on_closed = move || {
            if let Some(me) = closed.upgrade() {
                log::info!("PC audio: Windows closed the connection");
                me.step(Input::Closed { attempt }, None);
            }
        };
        let (live, problem) = tauri::async_runtime::block_on(io::open(&phone, before_start, on_closed));
        let left = self.step(Input::Opened { attempt, problem }, live);
        if problem.is_none() {
            match left {
                // It opened, but nobody wants it any more.
                Some(live) => self.let_go(Some(live)),
                None => io::log_where_it_plays(),
            }
            return;
        }
        // Nothing opened, so there's nothing to switch off, unless the iPhone comes in after all.
        self.note.clear();
        if let Some(live) = left {
            if let Some(closing) = live.close(CLOSE_HEAD_START) {
                closing.finish(CLOSE_WAIT);
            }
            self.look_in(LOOK_AGAIN);
        }
    }

    fn let_go(&self, live: Option<io::Live>) {
        let closing = live.and_then(|live| live.close(CLOSE_HEAD_START));
        let started = Instant::now();
        let done = self.note.read().map(|address| io::keep_out(&address));
        let ms = started.elapsed().as_millis();
        // Before the next job may open anything.
        if let Some(closing) = closing {
            closing.finish(CLOSE_WAIT);
        }
        let Some(done) = done else { return };
        match done {
            Ok(Cycled::Done) => {
                log::info!("PC audio: the iPhone's sound stays on the iPhone now ({ms} ms)");
                self.note.clear();
            }
            // The note stays: the next time the iPhone connects this is tried again.
            Ok(Cycled::NotOff(e)) => {
                log::warn!("PC audio: Windows wouldn't switch the iPhone's audio service off (0x{e:X})")
            }
            Ok(Cycled::NotOn(e)) => log::warn!("PC audio: the iPhone's audio service doesn't go back on (0x{e:X})"),
            Err(e) => log::warn!("PC audio: couldn't ask Windows about the iPhone's audio service (0x{e:X})"),
        }
        self.step(Input::Back(!matches!(done, Ok(Cycled::NotOn(_)))), None);
    }

    fn look(&self) {
        // With the automatic switch on, the iPhone is welcome.
        if self.lock().machine.state() != PcAudioState::Off || self.auto_now() {
            return;
        }
        let came_in = if self.note.read().is_some() {
            None
        } else {
            let phone = self.phone_ids();
            let Some(address) = tauri::async_runtime::block_on(io::came_in(&phone)) else {
                return;
            };
            Some(address)
        };
        if !policy::may_send_away(&mut self.lock().sent_away, Instant::now()) {
            log::warn!(
                "PC audio: the iPhone keeps sending its sound here by itself; not sending it away again for now"
            );
            return;
        }
        match came_in {
            Some(address) => {
                log::info!("PC audio: the iPhone's sound is here without being asked for");
                self.note.write(&address);
            }
            None => log::info!("PC audio: finishing what the last run left open"),
        }
        self.let_go(None);
    }

    /// Check this Windows can do it, and follow the phone's connection (for the automatic switch,
    /// and to stop when tug moves to another phone).
    pub fn start(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.shared.set_status_hook(Box::new(move |s| {
            if let Some(me) = weak.upgrade() {
                me.on_device_status(s);
            }
        }));
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            let supported = io::supported().await;
            if !supported {
                log::info!("PC audio: this version of Windows can't play a phone's audio");
            }
            me.lock().supported = supported;
            me.publish();
            if supported {
                me.todo(Job::Look);
            }
        });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The status as the UI should hold it, with its `rev`. Anything not yet sent is sent first,
    /// so a command's answer never carries a state the events haven't (see `publish`).
    pub fn status(&self) -> PcAudioStatus {
        self.publish()
    }

    fn compose(inner: &Inner, auto: bool) -> PcAudioStatus {
        PcAudioStatus {
            rev: 0,
            supported: inner.supported,
            state: inner.machine.state(),
            problem: inner.machine.problem(),
            auto,
        }
    }

    /// Send the status to the UI if it changed, with the next `rev`, and return it. Composed and
    /// emitted under the lock, so two updates racing can't reach the window in the wrong order, and
    /// a command's answer that arrives after a newer event is recognisably older.
    fn publish(&self) -> PcAudioStatus {
        let mut inner = self.lock();
        // Read under the lock too, so a stale reading can't be sent after a fresh one. (Lock
        // order: this lock, then the status's; nothing takes them the other way round.)
        let auto = self.auto_now();
        let next = Self::compose(&inner, auto);
        let (status, changed) = policy::stamp(&mut inner.sent, next);
        if changed {
            self.shared.emit(EVENT, status);
        }
        status
    }

    /// The phone the automatic switch was turned on for, if any.
    fn auto_device(&self) -> Option<String> {
        self.shared.store.setting(keys::PC_AUDIO_AUTO_DEVICE).ok().flatten()
    }

    /// Whether the automatic switch is on for the phone tug uses now.
    fn auto_now(&self) -> bool {
        let device = self.shared.status().device.map(|d| d.id);
        matches!((self.auto_device(), device), (Some(a), Some(d)) if a == d)
    }

    /// Feed the state machine and carry out what it decides. `result` is the connection an attempt
    /// produced (with `Input::Opened`); it comes back if it isn't kept, for the caller to let go.
    fn step(&self, input: Input, mut result: Option<io::Live>) -> Option<io::Live> {
        {
            let mut inner = self.lock();
            // Handed over under the lock, so a Stop and the click after it stay in that order.
            match inner.machine.step(input) {
                Action::Nothing | Action::Discard => {}
                Action::Open(attempt) => self.todo(Job::Open(attempt)),
                Action::Keep => inner.live = result.take(),
                Action::Release => {
                    let live = inner.live.take();
                    if live.is_some() {
                        log::info!("PC audio: off");
                    }
                    self.todo(Job::LetGo(live));
                }
            }
        }
        self.publish();
        result
    }

    /// What tug knows about its iPhone: the addresses inside its Windows device ids (the
    /// notifications side and the texts side) and its names.
    fn phone_ids(&self) -> PhoneIds {
        let status = self.shared.status();
        let texts_id = self.shared.store.setting(keys::TEXTS_DEVICE_ID).ok().flatten();
        let addresses = status
            .device
            .iter()
            .map(|d| d.id.as_str())
            .chain(texts_id.as_deref())
            .filter_map(policy::address_from_device_id)
            .collect();
        let names = status
            .device
            .iter()
            .map(|d| d.name.clone())
            .chain(status.texts_device.clone())
            .collect();
        PhoneIds { addresses, names }
    }

    /// "Play on this PC" (`true`), "Stop" (`false`). Turning on answers at once with Connecting;
    /// how it went arrives as a `pc-audio` event.
    pub fn set(&self, on: bool) -> PcAudioStatus {
        if on {
            if !self.lock().supported {
                return self.status();
            }
            log::info!("PC audio: turning on");
            self.step(Input::TurnOn, None);
        } else {
            self.step(Input::TurnOff, None);
        }
        self.status()
    }

    /// "Turn on automatically when my iPhone connects", for the phone tug uses now.
    pub fn set_auto(&self, on: bool) -> Result<PcAudioStatus, String> {
        let store = &self.shared.store;
        if on {
            let Some(device) = self.shared.status().device.map(|d| d.id) else {
                return Err("Connect your iPhone first.".into());
            };
            store.set_setting(keys::PC_AUDIO_AUTO_DEVICE, &device)
        } else {
            store.delete_setting(keys::PC_AUDIO_AUTO_DEVICE)
        }
        .map_err(|e| e.to_string())?;
        self.publish();
        Ok(self.status())
    }

    /// Forget: stop, and drop the automatic switch with the phone. Waits until the iPhone's audio
    /// is let go, so its pairing isn't removed halfway through.
    pub async fn forget(&self) {
        let _ = self.shared.store.delete_setting(keys::PC_AUDIO_AUTO_DEVICE);
        self.step(Input::TurnOff, None);
        let (tx, rx) = channel();
        self.todo(Job::Tell(tx));
        let _ = tauri::async_runtime::spawn_blocking(move || rx.recv_timeout(FORGET_WAIT)).await;
    }

    /// Whether quitting has something to finish here first (`shutdown_now` can take seconds).
    pub fn busy(&self) -> bool {
        self.lock().machine.state() != PcAudioState::Off || self.note.read().is_some()
    }

    /// tug is quitting: let the connection go and wait up to `wait` for that, so the phone isn't
    /// left sending its audio to a PC that stopped listening. When Windows is shutting down `wait`
    /// is zero: the close is started, shutdown isn't held up, and the note has the next start do
    /// the rest.
    pub fn shutdown_now(&self, wait: Duration) {
        let live = {
            let mut inner = self.lock();
            inner.machine.step(Input::TurnOff);
            inner.live.take()
        };
        if live.is_some() {
            log::info!("PC audio: off (Pickup is quitting)");
        }
        if wait.is_zero() {
            return drop(live);
        }
        let (tx, rx) = channel();
        self.todo(Job::LetGo(live));
        self.todo(Job::Tell(tx));
        if rx.recv_timeout(wait).is_err() {
            log::warn!("PC audio: Windows is still letting the iPhone go; the next start finishes it");
        }
    }

    /// Every status change (`Shared::update_status`): stop when tug moves to another phone (or
    /// forgets this one), and turn on by itself when the opted-in phone connects.
    fn on_device_status(&self, s: &DeviceStatus) {
        let device = s.device.as_ref().map(|d| d.id.clone());
        let connected = s.connection == ConnectionState::Connected;
        let (switched, was_connected, state, supported) = {
            let mut inner = self.lock();
            // The hook runs outside the status lock, so an older status can arrive last.
            if !take_newer(&mut inner.status_rev, s.rev) {
                return;
            }
            if inner.last_device == device && inner.last_connected == connected {
                return;
            }
            let switched = inner.last_device.is_some() && inner.last_device != device;
            let was = inner.last_connected && !switched;
            inner.last_device = device.clone();
            inner.last_connected = connected;
            (switched, was, inner.machine.state(), inner.supported)
        };
        if switched {
            self.step(Input::TurnOff, None);
        }
        let state = if switched { PcAudioState::Off } else { state };
        let auto_device = self.auto_device();
        if supported
            && policy::should_auto_start(
                auto_device.as_deref(),
                device.as_deref(),
                was_connected,
                connected,
                state,
            )
        {
            self.schedule_auto(device);
        } else if supported && connected && !was_connected {
            self.look_in(AUTO_DELAY);
        }
        // The automatic switch is per phone, so a different phone can change it.
        self.publish();
    }

    fn schedule_auto(&self, device: Option<String>) {
        let me = self.me.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(AUTO_DELAY).await;
            let Some(me) = me.upgrade() else { return };
            let s = me.shared.status();
            let still = s.connection == ConnectionState::Connected
                && s.device.map(|d| d.id) == device
                && me.auto_device() == device;
            if still && me.lock().machine.state() == PcAudioState::Off {
                log::info!("PC audio: turning on (set to turn on when the iPhone connects)");
                me.step(Input::TurnOn, None);
            }
        });
    }
}

#[cfg(windows)]
mod io {
    //! The Windows side: list, create, start, open, close. Each call that can hang runs on a helper
    //! thread with a time limit. Nothing about the phone (names, addresses) is logged.

    use std::time::{Duration, Instant};

    use windows::core::{IInspectable, Interface, GUID, HSTRING, PWSTR};
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Foundation::TypedEventHandler;
    use windows::Media::Audio::{AudioPlaybackConnection, AudioPlaybackConnectionState};
    use windows::Win32::Devices::Bluetooth::{BluetoothGetDeviceInfo, BluetoothSetServiceState, BLUETOOTH_DEVICE_INFO};
    use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
    use windows::Win32::Media::Audio::{
        eMultimedia, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
        IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
    };

    use super::policy::{self, Candidate, Cycled, OpenStatus, PcAudioProblem, PhoneIds};
    use super::Closing;
    use crate::ble::winrt::{off_thread, BleError};

    /// Checking the API exists.
    const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
    /// Listing the devices Windows can play audio from.
    const FIND_TIMEOUT: Duration = Duration::from_secs(15);
    /// Creating the connection and starting it.
    const START_TIMEOUT: Duration = Duration::from_secs(15);
    /// Opening it: Windows asks the phone and reports `RequestTimedOut` itself; this is the
    /// backstop past that.
    const OPEN_TIMEOUT: Duration = Duration::from_secs(40);

    /// After the service is switched back on, Windows needs a moment to list the iPhone again
    /// (0.3 s, measured).
    const LISTED_AGAIN: Duration = Duration::from_secs(1);
    /// Between tries to switch the service back on.
    const ON_PAUSE: Duration = Duration::from_secs(2);
    /// How long after opening to look where the sound comes out.
    const SOUND_CHECK: Duration = Duration::from_secs(2);

    /// Windows' service for a phone that plays its sound here (A2DP, "Audio source").
    const AUDIO_SOURCE: GUID = GUID::from_u128(0x0000110a_0000_1000_8000_00805f9b34fb);

    /// What `BluetoothSetServiceState` needs to know about the iPhone, or Windows' error.
    fn device_info(address: &str) -> Result<BLUETOOTH_DEVICE_INFO, u32> {
        // SAFETY: no pointers. The uninstaller's step gets here without any COM on its thread; a
        // thread that already has it just keeps what it has.
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut info = BLUETOOTH_DEVICE_INFO {
            dwSize: size_of::<BLUETOOTH_DEVICE_INFO>() as u32,
            ..Default::default()
        };
        info.Address.Anonymous.ullLong = u64::from_str_radix(address, 16).map_err(|_| 0x57u32)?;
        // SAFETY: a query into a struct whose size field is set, as the API requires.
        match unsafe { BluetoothGetDeviceInfo(None, &mut info) } {
            0 => Ok(info),
            e => Err(e),
        }
    }

    fn set_service(info: &BLUETOOTH_DEVICE_INFO, on: bool) -> u32 {
        // SAFETY: both pointers are to live values, and the struct was filled in by Windows.
        unsafe { BluetoothSetServiceState(None, info, &AUDIO_SOURCE, u32::from(on)) }
    }

    /// Switch the iPhone's audio service off and on again (`policy::cycle`). Takes 7 to 10 s, and the
    /// sound is gone at its start. A close of the connection may still be hanging (this ends it), but
    /// nothing may ask Windows for a connection meanwhile. `Err` is
    /// Windows' error when it couldn't even be asked (Bluetooth is off).
    pub fn keep_out(address: &str) -> Result<Cycled, u32> {
        let info = device_info(address)?;
        if !info.fAuthenticated.as_bool() {
            // No longer paired: it can't come in, and there's no service to switch.
            return Ok(Cycled::Done);
        }
        let done = policy::cycle(|on| set_service(&info, on), || std::thread::sleep(ON_PAUSE));
        std::thread::sleep(LISTED_AGAIN);
        Ok(done)
    }

    /// Make sure the iPhone's audio service is on. Quick when it already is. With Bluetooth off or
    /// the pairing gone it isn't the service that's in the way: opening says what is.
    pub fn switch_on(address: &str) -> Result<(), u32> {
        let info = match device_info(address) {
            Ok(info) if info.fAuthenticated.as_bool() => info,
            _ => return Ok(()),
        };
        let mut switched = false;
        policy::switch_on(
            |on| {
                let e = set_service(&info, on);
                switched |= e == 0;
                e
            },
            || std::thread::sleep(ON_PAUSE),
        )?;
        if switched {
            std::thread::sleep(LISTED_AGAIN);
        }
        Ok(())
    }

    /// The iPhone's address if its sound is connected to this PC right now, whoever opened it.
    /// Only looks: a connection that's never started changes nothing.
    pub async fn came_in(phone: &PhoneIds) -> Option<String> {
        let candidates = find().await.ok()?;
        let id = &candidates[policy::pick(&candidates, phone)?].id;
        let address = policy::address_from_audio_id(id)?;
        let id = HSTRING::from(id.as_str());
        let open = off_thread(START_TIMEOUT, move || {
            let conn = AudioPlaybackConnection::TryCreateFromId(&id)?;
            let open = conn.State()? == AudioPlaybackConnectionState::Opened;
            let _ = conn.Close();
            Ok(open)
        })
        .await;
        matches!(open, Ok(true)).then_some(address)
    }

    /// Write to the log where the iPhone's sound comes out, in case it's on but not heard.
    pub fn log_where_it_plays() {
        let look = || {
            std::thread::sleep(SOUND_CHECK);
            match where_it_plays() {
                Ok(line) => log::info!("PC audio: {line}"),
                Err(e) => log::debug!("PC audio: couldn't look where the sound goes: {}", e.message()),
            }
        };
        let _ = std::thread::Builder::new().name("tug-pc-audio-out".into()).spawn(look);
    }

    /// Windows plays the iPhone's sound itself, as a stream on one of the PC's outputs
    /// (`policy::plays_an_input`).
    pub(super) fn where_it_plays() -> windows::core::Result<String> {
        // SAFETY: COM calls on a thread of our own with valid arguments; the strings Windows
        // hands out are freed with CoTaskMemFree, as their APIs require.
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            let take = |s: PWSTR| {
                let text = s.to_string().unwrap_or_default();
                CoTaskMemFree(Some(s.0 as *const _));
                text
            };
            let outputs: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let default = take(outputs.GetDefaultAudioEndpoint(eRender, eMultimedia)?.GetId()?);
            let all = outputs.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
            let mut found = Vec::new();
            for i in 0..all.GetCount()? {
                let output = all.Item(i)?;
                let is_default = take(output.GetId()?) == default;
                let sessions = output
                    .Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?
                    .GetSessionEnumerator()?;
                for j in 0..sessions.GetCount()? {
                    let session: IAudioSessionControl2 = sessions.GetSession(j)?.cast()?;
                    if session.GetState()? != AudioSessionStateActive
                        || !policy::plays_an_input(&take(session.GetSessionIdentifier()?))
                    {
                        continue;
                    }
                    let own: ISimpleAudioVolume = session.cast()?;
                    let speakers: IAudioEndpointVolume = output.Activate(CLSCTX_ALL, None)?;
                    let level = |volume: f32, muted: bool| {
                        format!("{:.0}%{}", volume * 100.0, if muted { ", muted" } else { "" })
                    };
                    found.push(format!(
                        "the sound goes to {} (in the mixer {}, the speakers {})",
                        if is_default {
                            "the default speakers"
                        } else {
                            "speakers that aren't the default"
                        },
                        level(own.GetMasterVolume()?, own.GetMute()?.as_bool()),
                        level(speakers.GetMasterVolumeLevelScalar()?, speakers.GetMute()?.as_bool()),
                    ));
                }
            }
            if found.is_empty() {
                found.push("it's on, but Windows shows no stream with its sound".into());
            }
            Ok(found.join("; "))
        }
    }

    /// An open (or opening) connection and its StateChanged handler. Dropping it removes the
    /// handler and closes the connection on a helper thread, so no path can leave one behind.
    pub struct Live {
        conn: Option<AudioPlaybackConnection>,
        token: i64,
    }

    impl Live {
        /// Close now, waiting up to `wait` for Windows. What comes back is still at it.
        pub fn close(mut self, wait: Duration) -> Option<Closing> {
            close_conn(self.conn.take()?, self.token, wait)
        }
    }

    impl Drop for Live {
        fn drop(&mut self) {
            if let Some(conn) = self.conn.take() {
                close_conn(conn, self.token, Duration::ZERO);
            }
        }
    }

    fn close_conn(conn: AudioPlaybackConnection, token: i64, wait: Duration) -> Option<Closing> {
        let close = move || {
            let started = Instant::now();
            let _ = conn.RemoveStateChanged(token);
            let handler = started.elapsed().as_millis();
            if let Err(e) = conn.Close() {
                log::debug!("PC audio: closing the connection failed: {}", e.message());
            }
            let all = started.elapsed().as_millis();
            log::debug!("PC audio: closed after {all} ms ({handler} ms of it for the handler)");
        };
        Closing::start(close, wait)
    }

    /// Whether this Windows has AudioPlaybackConnection (Windows 10 version 2004 and later).
    pub async fn supported() -> bool {
        off_thread(PROBE_TIMEOUT, || Ok(AudioPlaybackConnection::GetDeviceSelector()?))
            .await
            .is_ok()
    }

    fn problem(e: &BleError) -> PcAudioProblem {
        if e.is_timeout() {
            PcAudioProblem::TimedOut
        } else {
            PcAudioProblem::Failed
        }
    }

    /// The devices Windows can play audio from.
    pub(super) async fn find() -> Result<Vec<Candidate>, BleError> {
        off_thread(FIND_TIMEOUT, || {
            let selector = AudioPlaybackConnection::GetDeviceSelector()?;
            let infos = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.join()?;
            let mut out = Vec::new();
            for info in infos {
                out.push(Candidate {
                    id: info.Id()?.to_string(),
                    name: info.Name().map(|n| n.to_string()).unwrap_or_default(),
                });
            }
            Ok(out)
        })
        .await
    }

    /// Find the iPhone, create its connection, start it and open it. Returns why it didn't open, if
    /// it didn't, and the connection as soon as there is one, open or not. `before_start` runs with
    /// the device's id right before Windows starts letting the iPhone in, `on_closed` when Windows
    /// reports the connection closed.
    pub async fn open(
        phone: &PhoneIds,
        before_start: impl FnOnce(&str),
        on_closed: impl Fn() + Send + Sync + 'static,
    ) -> (Option<Live>, Option<PcAudioProblem>) {
        let candidates = match find().await {
            Ok(c) => c,
            Err(e) => {
                log::warn!("PC audio: couldn't list audio devices: {e}");
                return (None, Some(problem(&e)));
            }
        };
        let Some(i) = policy::pick(&candidates, phone) else {
            log::info!(
                "PC audio: the iPhone isn't among the {} device(s) Windows can play audio from",
                candidates.len()
            );
            return (None, Some(PcAudioProblem::NotFound));
        };
        before_start(&candidates[i].id);
        let id = HSTRING::from(candidates[i].id.as_str());
        let started = off_thread(START_TIMEOUT, move || {
            let conn = AudioPlaybackConnection::TryCreateFromId(&id)?;
            let handler = TypedEventHandler::<AudioPlaybackConnection, IInspectable>::new(move |sender, _| {
                if let Some(c) = sender.as_ref() {
                    if c.State()? == AudioPlaybackConnectionState::Closed {
                        on_closed();
                    }
                }
                Ok(())
            });
            let token = conn.StateChanged(&handler)?;
            // Owned from here on: if starting fails, dropping it closes the connection again.
            let live = Live {
                conn: Some(conn.clone()),
                token,
            };
            conn.StartAsync()?.join()?;
            Ok(live)
        })
        .await;
        let live = match started {
            Ok(l) => l,
            Err(e) => {
                log::warn!("PC audio: couldn't start the connection: {e}");
                return (None, Some(problem(&e)));
            }
        };
        let Some(conn) = live.conn.clone() else {
            return (None, Some(PcAudioProblem::Failed));
        };
        let opened = off_thread(OPEN_TIMEOUT, move || {
            let r = conn.OpenAsync()?.join()?;
            Ok((r.Status()?.0, r.ExtendedError().map(|h| h.0).unwrap_or(0)))
        })
        .await;
        match opened {
            Ok((raw, extended)) => {
                let status = OpenStatus::from_raw(raw);
                match status.problem() {
                    None => {
                        log::info!("PC audio: on");
                        (Some(live), None)
                    }
                    Some(p) => {
                        log::info!("PC audio: Windows didn't open it ({status:?}, 0x{extended:08X})");
                        (Some(live), Some(p))
                    }
                }
            }
            Err(e) => {
                log::warn!("PC audio: opening failed: {e}");
                (Some(live), Some(problem(&e)))
            }
        }
    }
}

#[cfg(not(windows))]
mod io {
    //! Not Windows: never supported.
    use std::time::Duration;

    use super::policy::{Cycled, PcAudioProblem, PhoneIds};
    use super::Closing;

    pub struct Live;

    impl Live {
        pub fn close(self, _wait: Duration) -> Option<Closing> {
            None
        }
    }

    pub async fn supported() -> bool {
        false
    }

    pub fn keep_out(_address: &str) -> Result<Cycled, u32> {
        Ok(Cycled::Done)
    }

    pub fn switch_on(_address: &str) -> Result<(), u32> {
        Ok(())
    }

    pub async fn came_in(_phone: &PhoneIds) -> Option<String> {
        None
    }

    pub fn log_where_it_plays() {}

    pub async fn open(
        _phone: &PhoneIds,
        _before_start: impl FnOnce(&str),
        _on_closed: impl Fn() + Send + Sync + 'static,
    ) -> (Option<Live>, Option<PcAudioProblem>) {
        (None, Some(PcAudioProblem::Failed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_note_holds_one_address_until_it_is_cleared() {
        let dir = temp_dir("note");
        let note = Note::new(&dir);
        assert_eq!(note.read(), None);
        note.write("c4b301aabbcc");
        assert_eq!(
            Note::new(&dir).read().as_deref(),
            Some("c4b301aabbcc"),
            "the next start finds it"
        );
        note.clear();
        assert_eq!(note.read(), None);
        // Anything else in that file is no phone.
        note.write("not an address");
        assert_eq!(note.read(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Music makes Windows hang while it closes: letting go goes on after the head start, and still
    /// knows when the close is through.
    #[test]
    fn a_close_that_hangs_holds_nothing_up() {
        let long = Duration::from_secs(20);
        assert!(
            Closing::start(|| {}, long).is_none(),
            "done at once, nothing left to wait for"
        );
        let (go, hanging) = channel::<()>();
        let started = Instant::now();
        let closing = Closing::start(move || hanging.recv().unwrap_or_default(), Duration::from_millis(20));
        assert!(started.elapsed() < long);
        let closing = closing.expect("it's still at it");
        go.send(()).unwrap();
        assert!(closing.finish(long), "it's waited for before anything else is opened");
        let (_go, hanging) = channel::<()>();
        let closing = Closing::start(move || hanging.recv().unwrap_or_default(), Duration::ZERO).unwrap();
        assert!(!closing.finish(Duration::from_millis(20)), "but not for ever");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pickup-pc-audio-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// By hand, with the real iPhone near: "Play on this PC", then Stop, how long the sound takes to
    /// leave the PC, and the iPhone stays away. No window, and nothing of the installed Pickup is
    /// touched. With `PICKUP_PLAY_SECONDS=15` there's time to start music on the phone first.
    /// `cargo test -p tug --lib by_hand_play_then_stop -- --ignored --nocapture`
    #[cfg(windows)]
    #[test]
    #[ignore = "opens the real iPhone's audio on this PC for a few seconds"]
    fn by_hand_play_then_stop() {
        struct Print;
        impl log::Log for Print {
            fn enabled(&self, _: &log::Metadata) -> bool {
                true
            }
            fn log(&self, r: &log::Record) {
                if r.target().contains("pc_audio") {
                    println!("  log: {}", r.args());
                }
            }
            fn flush(&self) {}
        }
        let _ = log::set_logger(&Print).map(|()| log::set_max_level(log::LevelFilter::Debug));

        let mut context = tauri::generate_context!();
        context.config_mut().app.windows.clear();
        let app = tauri::Builder::default().any_thread().build(context).unwrap();
        let store = Arc::new(crate::store::Store::in_memory().unwrap());
        let phone = tauri::async_runtime::block_on(io::find())
            .unwrap()
            .into_iter()
            .find(|c| c.name.contains("iPhone"))
            .expect("no iPhone paired");
        let address = policy::address_from_audio_id(&phone.id).expect("no address in the id");
        store
            .set_setting(keys::TEXTS_DEVICE_ID, &format!("x-{address}"))
            .unwrap();
        let dir = temp_dir("by-hand");
        let shared = Arc::new(Shared::new(app.handle().clone(), store));
        let pc_audio = PcAudio::new(shared, &dir);
        pc_audio.lock().supported = true;
        let came_in = || tauri::async_runtime::block_on(io::came_in(&pc_audio.phone_ids())).is_some();
        assert!(!came_in(), "its sound is already here");

        let t = Instant::now();
        assert_eq!(pc_audio.set(true).state, PcAudioState::Connecting);
        while pc_audio.status().state == PcAudioState::Connecting {
            std::thread::sleep(Duration::from_millis(50));
        }
        println!("{:?} after {} ms", pc_audio.status(), t.elapsed().as_millis());
        assert_eq!(pc_audio.status().state, PcAudioState::On);
        assert!(pc_audio.note.read().is_some());
        let seconds = std::env::var("PICKUP_PLAY_SECONDS").ok().and_then(|s| s.parse().ok());
        std::thread::sleep(Duration::from_secs(seconds.unwrap_or(3)));

        let t = Instant::now();
        assert_eq!(pc_audio.set(false).state, PcAudioState::Off);
        println!("the button said off after {} ms", t.elapsed().as_millis());
        while io::where_it_plays().unwrap().contains("the sound goes to") {
            assert!(t.elapsed() < Duration::from_secs(20), "the sound is still here");
            std::thread::sleep(Duration::from_millis(20));
        }
        println!("the sound left the PC after {} ms", t.elapsed().as_millis());
        let (tx, rx) = channel();
        pc_audio.todo(Job::Tell(tx));
        rx.recv_timeout(Duration::from_secs(40)).unwrap();
        println!("let go after {} ms: {:?}", t.elapsed().as_millis(), pc_audio.status());
        assert_eq!(pc_audio.status().problem, None);
        assert_eq!(pc_audio.note.read(), None);
        for _ in 0..12 {
            assert!(!came_in(), "it came back after {} ms", t.elapsed().as_millis());
            std::thread::sleep(Duration::from_secs(2));
        }
        println!("still away after {} ms", t.elapsed().as_millis());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
