//! `pickup-line record`: records a phone call that plays on this PC. Pickup starts it, and it records only when told to.
//!
//! JSON lines on stdin:  {"do":"record","id":1,"path":"C:/.../x.flac","append":false}   start, or go on with "append"
//!                       {"do":"stop_record","id":1}                                    pause
//!                       {"do":"mute","id":1,"on":true}                                 muted: silence on your side
//!                       {"do":"finish","id":1,"path":"C:/.../x.flac"}                  close the file
//! JSON lines on stdout: ready, levels (every 2 s while recording), recorded, error.
//! It ends when stdin closes. Until "finish" the sound is plain samples in <path>.part, so a crash loses nothing.
//!
//! Two channels at 16 kHz. Left is you: the microphone in Windows' call mode, which takes the other person's voice out
//! again. Right is the other person: what the speakers play, because Windows plays a call there and shows no device for
//! it. So anything else the PC plays during a call is on the right too.
use crate::say;
use flac_codec::encode::{FlacSampleWriter, Options};
use serde_json::{json, Value};
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::Result as Win;
use windows::Win32::Media::Audio::{
    eCapture, eMultimedia, eRender, AudioCategory_Communications, AudioClientProperties, IAudioCaptureClient, IAudioClient2,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM,
    AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, WAVEFORMATEX,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED};

const RATE: usize = 16_000;
/// How long a sound may take from the PC's sound system to here.
const LATE: usize = RATE * 3 / 10;
/// dB. Louder than this for a tenth of a second counts as talking. Both sides are near silence otherwise.
const VOICE: f64 = -50.0;
/// More would turn the bit of echo at the start of a call into a voice.
const MAX_GAIN: f64 = 8.0;

/// One moment of the call: you, the other person.
type Both = [i16; 2];

fn db(sound: &[Both], side: usize) -> f64 {
    let power: f64 = sound.iter().map(|b| (f64::from(b[side]) / 32768.0).powi(2)).sum::<f64>() / sound.len().max(1) as f64;
    20.0 * (power.sqrt() + 1e-6).log10()
}

/// 0 to 1 for the meter: -60 dB is 0, -20 dB is 1.
fn level(sound: &[Both], side: usize) -> f64 {
    ((db(sound, side) + 60.0) / 40.0).clamp(0.0, 1.0)
}

fn round(x: f64, places: i32) -> f64 {
    (x * 10f64.powi(places)).round() / 10f64.powi(places)
}

struct Open {
    id: String,
    client: IAudioClient2,
    capture: IAudioCaptureClient,
}

impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}

/// One side of the call. Follows Windows when earphones go in or come out during a call.
struct Device {
    speakers: bool,
    open: Option<Open>,
    look_again: Instant,
}

impl Device {
    fn new(speakers: bool) -> Win<Self> {
        let (_, device) = Self::default_one(speakers)?;
        Ok(Self { speakers, open: Some(Self::start(speakers, device)?), look_again: Instant::now() + Duration::from_secs(2) })
    }

    fn default_one(speakers: bool) -> Win<(String, IMMDevice)> {
        unsafe {
            let all: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            // The normal device. Windows plays a call there, even with another one set as the device for calls.
            let device = all.GetDefaultAudioEndpoint(if speakers { eRender } else { eCapture }, eMultimedia)?;
            Ok((Self::name(&device)?, device))
        }
    }

    fn start(speakers: bool, device: IMMDevice) -> Win<Open> {
        unsafe {
            let client: IAudioClient2 = device.Activate(CLSCTX_ALL, None)?;
            if !speakers {
                // Tells Windows this is a call, so it takes the echo out.
                client.SetClientProperties(&AudioClientProperties {
                    cbSize: size_of::<AudioClientProperties>() as u32,
                    eCategory: AudioCategory_Communications,
                    ..Default::default()
                })?;
            }
            let format = WAVEFORMATEX {
                wFormatTag: 1,
                nChannels: 1,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            let convert = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
            let flags = if speakers { convert | AUDCLNT_STREAMFLAGS_LOOPBACK } else { convert };
            client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, &format, None)?;
            let capture = client.GetService()?;
            client.Start()?;
            Ok(Open { id: Self::name(&device)?, client, capture })
        }
    }

    fn name(device: &IMMDevice) -> Win<String> {
        unsafe {
            let id = device.GetId()?;
            let name = id.to_string().unwrap_or_default();
            CoTaskMemFree(Some(id.0 as _));
            Ok(name)
        }
    }

    /// Everything since the last time. The speakers give nothing at all while nothing plays.
    fn read(&mut self) -> Vec<i16> {
        if Instant::now() >= self.look_again {
            self.look_again = Instant::now() + Duration::from_secs(2);
            match Self::default_one(self.speakers) {
                Ok((id, _)) if self.open.as_ref().is_some_and(|o| o.id == id) => {}
                Ok((_, device)) => {
                    self.open = None;
                    self.open = Self::start(self.speakers, device).ok();
                }
                Err(_) => self.open = None,
            }
        }
        let mut out = Vec::new();
        if let Some(open) = &self.open {
            if unsafe { Self::drain(&open.capture, &mut out) }.is_err() {
                self.open = None; // Unplugged. The next look finds the new one.
            }
        }
        out
    }

    unsafe fn drain(capture: &IAudioCaptureClient, out: &mut Vec<i16>) -> Win<()> {
        while capture.GetNextPacketSize()? > 0 {
            let (mut data, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            capture.GetBuffer(&mut data, &mut n, &mut flags, None, None)?;
            if flags & 2 != 0 || data.is_null() {
                out.resize(out.len() + n as usize, 0); // 2: silent, the buffer means nothing
            } else {
                out.extend_from_slice(std::slice::from_raw_parts(data as *const i16, n as usize));
            }
            capture.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}

/// Puts one side's sound where it belongs in time, with silence wherever its device gave nothing.
#[derive(Default)]
struct Side {
    wait: Vec<i16>,
    written: usize,
}

impl Side {
    /// `now`: samples since the start of the recording, by the clock.
    fn take(&mut self, sound: &[i16], now: usize) -> Vec<i16> {
        if !sound.is_empty() {
            let gap = now.saturating_sub(sound.len() + self.written + self.wait.len());
            if gap > RATE / 10 {
                self.wait.resize(self.wait.len() + gap, 0);
            }
            self.wait.extend_from_slice(sound);
        }
        let n = now.saturating_sub(LATE + self.written);
        // ponytail: a sound card's clock that runs fast is cut back once it is half a second ahead, one tiny skip an hour at worst
        if self.wait.len() > n + LATE + RATE / 2 {
            self.wait.drain(..self.wait.len() - n - LATE);
        }
        let mut out: Vec<i16> = self.wait.drain(..n.min(self.wait.len())).collect();
        out.resize(n, 0);
        self.written += n;
        out
    }
}

type Heard<'a> = &'a mut dyn FnMut(Vec<Both>) -> std::io::Result<()>;
type Source = fn(&AtomicBool, Heard) -> Result<(), String>;

fn both_sides(stop: &AtomicBool, heard: Heard) -> Result<(), String> {
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let mut you = Device::new(false).map_err(|e| format!("microphone: {}", crate::why(&e)))?;
    let mut them = Device::new(true).map_err(|e| format!("speakers: {}", crate::why(&e)))?;
    let (mut left, mut right, start) = (Side::default(), Side::default(), Instant::now());
    while !stop.load(Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
        let (a, b) = (you.read(), them.read());
        let now = (start.elapsed().as_secs_f64() * RATE as f64) as usize;
        let both = left.take(&a, now).into_iter().zip(right.take(&b, now)).map(|(a, b)| [a, b]).collect();
        heard(both).map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn part(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".part");
    p.into()
}

struct Running {
    id: Value,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<[f64; 2]>>,
}

pub struct Recorder {
    source: Source,
    current: Option<Running>,
    muted: Arc<AtomicBool>,
    /// Seconds each side has talked in this call.
    talked: [f64; 2],
}

impl Recorder {
    fn new(source: Source) -> Self {
        Self { source, current: None, muted: Arc::default(), talked: [0.0; 2] }
    }

    fn record(&mut self, id: Value, path: &Path, append: bool) {
        self.pause();
        if !append {
            self.talked = [0.0; 2];
            self.muted.store(false, Relaxed);
            let _ = std::fs::remove_file(part(path));
        }
        let stop = Arc::new(AtomicBool::new(false));
        let (source, muted, file, talked) = (self.source, self.muted.clone(), part(path), self.talked);
        let (its_id, its_stop) = (id.clone(), stop.clone());
        let thread = std::thread::spawn(move || run(source, &its_stop, &muted, &file, &its_id, talked));
        self.current = Some(Running { id, stop, thread: Some(thread) });
    }

    fn pause(&mut self) {
        if let Some(Running { stop, thread, .. }) = &mut self.current {
            stop.store(true, Relaxed);
            if let Some(Ok(talked)) = thread.take().map(JoinHandle::join) {
                self.talked = talked;
            }
        }
    }

    fn finish(&mut self, id: Value, path: &Path) {
        if self.current.as_ref().is_some_and(|c| c.id == id) {
            self.pause();
            self.current = None;
        }
        match close(path) {
            Ok(frames) => {
                let seconds = round(frames as f64 / RATE as f64, 1);
                say(json!({"ev": "recorded", "id": id, "path": path, "seconds": seconds, "channels": 2}));
            }
            Err(e) => say(json!({"ev": "error", "id": id, "what": e})),
        }
    }
}

fn run(source: Source, stop: &AtomicBool, muted: &AtomicBool, file: &Path, id: &Value, mut talked: [f64; 2]) -> [f64; 2] {
    let (mut told, mut recent) = (Instant::now(), Vec::new());
    let done = OpenOptions::new().create(true).append(true).open(file).map_err(|e| e.to_string()).and_then(|mut out| {
        source(stop, &mut |mut sound| {
            if muted.load(Relaxed) {
                sound.iter_mut().for_each(|b| b[0] = 0);
            }
            out.write_all(&sound.iter().flatten().flat_map(|s| s.to_le_bytes()).collect::<Vec<u8>>())?;
            recent.append(&mut sound);
            if told.elapsed() >= Duration::from_secs(2) {
                for tenth in recent.chunks_exact(RATE / 10) {
                    for (side, seconds) in talked.iter_mut().enumerate() {
                        *seconds += f64::from(u8::from(db(tenth, side) > VOICE)) / 10.0;
                    }
                }
                say(json!({"ev": "levels", "id": id, "me": round(level(&recent, 0), 2), "them": round(level(&recent, 1), 2),
                    "me_seconds": round(talked[0], 1), "them_seconds": round(talked[1], 1)}));
                (told, recent) = (Instant::now(), Vec::new());
            }
            Ok(())
        })
    });
    if let Err(e) = done {
        // No microphone, blocked in Windows' settings, disk full.
        say(json!({"ev": "error", "id": id, "what": e}));
    }
    talked
}

/// Hands every second of a .part file to `each`.
fn seconds_of(file: &Path, each: &mut dyn FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
    let mut file = std::io::BufReader::new(File::open(file).map_err(|e| e.to_string())?);
    let mut second = Vec::with_capacity(RATE * 4);
    loop {
        second.clear();
        (&mut file).take(RATE as u64 * 4).read_to_end(&mut second).map_err(|e| e.to_string())?;
        // A crash can leave half a moment at the very end.
        second.truncate(second.len() / 4 * 4);
        if second.is_empty() {
            return Ok(());
        }
        each(&second)?;
    }
}

fn samples(bytes: &[u8]) -> impl Iterator<Item = i16> + '_ {
    bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]))
}

/// Turns the plain samples into the FLAC file and removes them. How many moments it has.
fn close(path: &Path) -> Result<u64, String> {
    let (raw, new) = (part(path), path.with_extension("tmp"));
    // Each side is made louder on its own, so a quiet voice is as easy to hear as a loud one. One sample in a thousand may
    // be louder than the mark, so a single click doesn't decide.
    let mut loud = [vec![0u64; 32769], vec![0u64; 32769]];
    let mut frames = 0;
    if raw.exists() {
        seconds_of(&raw, &mut |bytes| {
            frames += bytes.len() as u64 / 4;
            samples(bytes).enumerate().for_each(|(i, s)| loud[i % 2][usize::from(s.unsigned_abs())] += 1);
            Ok(())
        })?;
    }
    if frames == 0 {
        return Err("nothing was recorded".into());
    }
    let gain = loud.map(|counts| {
        let mut above = 0;
        let peak = counts.iter().enumerate().rev().find(|(_, n)| {
            above += **n;
            above > frames / 1000
        });
        (0.7 * 32767.0 / peak.map_or(1, |(p, _)| p.max(1)) as f64).clamp(1.0, MAX_GAIN)
    });
    let failed = |e: flac_codec::Error| e.to_string();
    let mut out = FlacSampleWriter::create(&new, Options::default().overwrite(), RATE as u32, 16, 2, None).map_err(failed)?;
    seconds_of(&raw, &mut |bytes| {
        let louder: Vec<i32> =
            samples(bytes).enumerate().map(|(i, s)| (f64::from(s) * gain[i % 2]).clamp(-32768.0, 32767.0) as i32).collect();
        out.write(&louder).map_err(failed)
    })?;
    out.finalize().map_err(failed)?;
    std::fs::rename(&new, path).map_err(|e| e.to_string())?;
    // A CRM that writes the call down as it goes may be reading it at this very moment.
    for _ in 0..40 {
        if std::fs::remove_file(&raw).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(frames)
}

pub fn serve() {
    let mut recorder = Recorder::new(both_sides);
    say(json!({"ev": "ready"}));
    for line in std::io::stdin().lines().map_while(Result::ok) {
        let Ok(ask) = serde_json::from_str::<Value>(&line) else { continue };
        let (id, path) = (ask["id"].clone(), PathBuf::from(ask["path"].as_str().unwrap_or_default()));
        match ask["do"].as_str() {
            Some("record") => recorder.record(id, &path, ask["append"] == true),
            Some("stop_record") => recorder.pause(),
            Some("mute") => recorder.muted.store(ask["on"] == true, Relaxed),
            Some("finish") => recorder.finish(id, &path),
            _ => say(json!({"ev": "error", "what": "unknown request"})),
        }
    }
    recorder.pause(); // Pickup is gone: stop at once, the .part file stays for its next start
}

#[cfg(test)]
mod tests {
    use super::*;
    use flac_codec::decode::FlacSampleReader;

    #[test]
    fn a_side_that_paused_comes_back_at_its_own_time() {
        let (mut side, mut out) = (Side::default(), Vec::new());
        for i in 1..=60 {
            // 3 s in steps of 50 ms, nothing from 1 to 2 s
            let quiet = 20 < i && i <= 40;
            out.extend(side.take(if quiet { &[] } else { &[100; 800] }, i * 800));
        }
        assert_eq!(out.len(), 3 * RATE - LATE);
        assert!(out[..RATE].iter().all(|s| *s == 100) && out[RATE..2 * RATE].iter().all(|s| *s == 0));
        assert!(out[2 * RATE..].iter().all(|s| *s == 100));
    }

    #[test]
    fn a_fast_clock_does_not_run_away() {
        let mut side = Side::default();
        (1..=400).for_each(|i| drop(side.take(&[100; 960], i * 800)));
        assert!(side.wait.len() <= LATE + RATE / 2 + 960);
    }

    /// A made-up call, ten times faster than real: you quieter than the other person.
    fn tone(stop: &AtomicBool, heard: Heard) -> Result<(), String> {
        while !stop.load(Relaxed) {
            std::thread::sleep(Duration::from_millis(10));
            let wave = |i: usize, loud: f64| ((i as f64 * 0.2).sin() * loud) as i16;
            heard((0..1600).map(|i| [wave(i, 100.0), wave(i, 1500.0)]).collect()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[test]
    fn a_call_with_a_pause_a_mute_and_a_crash_becomes_one_file() {
        let dir = std::env::temp_dir().join(format!("pickup-record-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("call.flac");
        let size = || std::fs::metadata(part(&path)).map(|m| m.len()).unwrap_or(0);

        let mut r = Recorder::new(tone);
        r.record(json!(1), &path, false);
        std::thread::sleep(Duration::from_millis(2200));
        r.pause();
        let first = size();
        assert!(r.talked[0] == 0.0 && r.talked[1] > 5.0, "{:?}", r.talked);
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(size(), first, "a pause stops the recording");

        r.muted.store(true, Relaxed);
        r.record(json!(1), &path, true);
        std::thread::sleep(Duration::from_millis(200));
        drop(r.current.take().map(|c| (c.stop.store(true, Relaxed), c.thread.map(JoinHandle::join))));
        let all = size();
        assert!(all > first, "append goes on");

        // As after a crash: a new start closes what the last one left, with half a moment at the end.
        OpenOptions::new().append(true).open(part(&path)).unwrap().write_all(&[1, 2]).unwrap();
        Recorder::new(tone).finish(json!(1), &path);
        assert!(path.exists() && !part(&path).exists() && !path.with_extension("tmp").exists());
        let mut sound = Vec::new();
        FlacSampleReader::open(&path).unwrap().read_to_end(&mut sound).unwrap();
        assert_eq!(sound.len() as u64, all / 2);
        let loudest = |s: &[i32], side: usize| s.iter().skip(side).step_by(2).map(|x| x.abs()).max().unwrap();
        let (before, after) = sound.split_at(first as usize / 2);
        assert!((700..=800).contains(&loudest(before, 0)), "your side louder, but no more than 8 times");
        assert!((9000..32767).contains(&loudest(before, 1)));
        assert!(loudest(after, 0) == 0 && loudest(after, 1) > 9000, "muted: your side silent, the other not");

        r.record(json!(2), &path, false);
        assert!(!r.muted.load(Relaxed), "a new call starts unmuted");
        r.pause();
        assert!(size() < first, "and doesn't go on with the old one");
        assert_eq!(close(&dir.join("none.flac")), Err("nothing was recorded".into()));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
