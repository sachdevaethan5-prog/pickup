//! The helper program (`call-line/`), kept running and spoken to in lines of JSON (`Program`). It has two
//! jobs, each its own process: the phone line (`line`), and the recorder, which hears a call that plays
//! on this PC and writes it down. That one records only between a "record" and a "stop_record" or
//! "finish" from Pickup. Both run only while they're wanted, and end when their stdin closes, so they go
//! away with Pickup however Pickup ends.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// From the program.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "ev", rename_all = "snake_case")]
pub enum Event {
    Ready,
    /// While it records, every 2 s. Only `me` when both sides are on one channel.
    Levels {
        id: i64,
        me: f64,
        them: Option<f64>,
        me_seconds: Option<f64>,
        them_seconds: Option<f64>,
    },
    /// The file is closed and complete.
    Recorded {
        id: i64,
    },
    /// It can't record this call (no microphone), or had nothing to close.
    Error {
        id: Option<i64>,
    },
    /// Not from the program: it ended.
    #[serde(skip)]
    Gone,
}

/// To the program.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Order {
    /// With `append` it goes on where it stopped.
    Record {
        id: i64,
        path: PathBuf,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        append: bool,
    },
    /// Only a pause.
    StopRecord { id: i64 },
    /// They don't hear you, so your side stays silent.
    Mute { id: i64, on: bool },
    /// The call is over: close the file and answer with one "recorded". The path is there for a
    /// program that was started again since.
    Finish { id: i64, path: PathBuf },
}

/// A program without a window.
pub fn hidden(program: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut c = Command::new(program);
    c.creation_flags(CREATE_NO_WINDOW);
    c
}

/// The recorder, beside Pickup's own exe. `None` in a build that came without it.
pub fn recorder() -> Option<Command> {
    let exe = super::helper::shipped(std::env::current_exe().ok()?.with_file_name("pickup-line.exe"))?;
    let mut command = hidden(&exe);
    command.arg("record");
    Some(command)
}

/// How long to wait before starting it again, by how often it ended right away.
fn backoff(quick_ends: u32) -> Duration {
    Duration::from_secs([2, 5, 15, 30, 60][quick_ends.min(4) as usize])
}

/// It ran long enough that ending wasn't a failure to start.
const RAN_WELL: Duration = Duration::from_secs(60);
/// While it's wanted and isn't there: how often that's looked at. `want` looks at once.
const LOOK_AGAIN: Duration = Duration::from_secs(30);
/// After its stdin was closed, how long it may take to end by itself.
const MAY_TAKE: Duration = Duration::from_secs(10);

#[derive(Default)]
struct Running {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    wanted: bool,
}

/// A program that speaks lines of JSON. While it's wanted it's started again whenever it ends.
#[derive(Clone)]
pub struct Program {
    /// For the log.
    what: &'static str,
    running: Arc<(Mutex<Running>, Condvar)>,
}

impl Program {
    /// Nothing runs before `want`. `command` is asked before every start, and whenever there's none,
    /// again a little later. `tell` hears every line, and `None` when the program ended. It answers false
    /// when nobody listens any more.
    pub fn new(
        what: &'static str,
        command: impl Fn() -> Option<Command> + Send + 'static,
        tell: impl Fn(Option<&str>) -> bool + Send + 'static,
    ) -> Self {
        let me = Self {
            what,
            running: Arc::default(),
        };
        let program = me.clone();
        let run = move || {
            let mut quick_ends = 0;
            loop {
                program.until_wanted();
                let Some(command) = command() else {
                    quick_ends = 0;
                    if !tell(None) {
                        return;
                    }
                    let (running, changed) = &*program.running;
                    let running = running.lock().unwrap_or_else(|e| e.into_inner());
                    drop(changed.wait_timeout(running, LOOK_AGAIN));
                    continue;
                };
                let started = Instant::now();
                program.run(command, &tell);
                if !tell(None) {
                    return;
                }
                if started.elapsed() >= RAN_WELL {
                    quick_ends = 0;
                }
                if program.lock().wanted {
                    std::thread::sleep(backoff(quick_ends));
                    quick_ends += 1;
                }
            }
        };
        if let Err(e) = std::thread::Builder::new().name("tug-calls-program".into()).spawn(run) {
            log::warn!("calls: couldn't start the thread for {what}: {e}");
        }
        me
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Running> {
        self.running.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn until_wanted(&self) {
        let wait = self.running.1.wait_while(self.lock(), |r| !r.wanted);
        drop(wait.unwrap_or_else(|e| e.into_inner()));
    }

    /// Have it run, or let it end.
    pub fn want(&self, yes: bool) {
        let before = std::mem::replace(&mut self.lock().wanted, yes);
        match yes {
            true if !before => self.running.1.notify_all(),
            true => {}
            false => self.close(),
        }
    }

    /// It may be there now: look at once.
    pub fn look_again(&self) {
        self.running.1.notify_all();
    }

    /// Run it once, until it ends.
    fn run(&self, mut command: Command, tell: &impl Fn(Option<&str>) -> bool) {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => return log::warn!("calls: {} didn't start: {}", self.what, e.kind()),
        };
        let out = child.stdout.take().expect("piped");
        {
            let mut running = self.lock();
            // Not wanted any more by now: with its stdin closed it goes again.
            running.stdin = child.stdin.take().filter(|_| running.wanted);
            running.child = Some(child);
        }
        log::info!("calls: {} is running", self.what);
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            // Whatever isn't for Pickup isn't logged either: it could name someone.
            if !tell(Some(&line)) {
                break;
            }
        }
        let mut running = self.lock();
        running.stdin = None;
        if let Some(mut child) = running.child.take() {
            // It closed its output, so it's ending or stuck: either way it's done.
            let _ = child.kill();
            let _ = child.wait();
        }
        log::info!("calls: {} ended", self.what);
    }

    /// Whether the line went out. The program ending is told separately.
    pub fn send(&self, order: &impl Serialize) -> bool {
        let line = serde_json::to_string(order).expect("orders serialize");
        let mut running = self.lock();
        running
            .stdin
            .as_mut()
            .is_some_and(|stdin| writeln!(stdin, "{line}").and_then(|()| stdin.flush()).is_ok())
    }

    /// Let it end by itself, by closing its stdin. If it doesn't, it's ended a little later.
    fn close(&self) {
        let id = {
            let mut running = self.lock();
            if running.stdin.take().is_none() {
                return;
            }
            running.child.as_ref().map(Child::id)
        };
        let me = self.clone();
        std::thread::spawn(move || {
            std::thread::sleep(MAY_TAKE);
            let mut running = me.lock();
            if let Some(child) = running.child.as_mut().filter(|c| Some(c.id()) == id) {
                let _ = child.kill();
            }
        });
    }

    /// It's stuck: end it, and it's started again.
    pub fn restart(&self) {
        log::warn!("calls: {} stopped answering; starting it again", self.what);
        if let Some(child) = self.lock().child.as_mut() {
            let _ = child.kill();
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn reads_the_programs_lines() {
        let read = |s: &str| serde_json::from_str::<Event>(s).ok();
        assert_eq!(read(r#"{"ev":"ready"}"#), Some(Event::Ready));
        assert_eq!(
            read(r#"{"ev":"levels","id":7,"me":0.2,"them":null,"me_seconds":null,"them_seconds":null}"#),
            Some(Event::Levels {
                id: 7,
                me: 0.2,
                them: None,
                me_seconds: None,
                them_seconds: None
            })
        );
        assert_eq!(
            read(r#"{"ev":"recorded","id":7,"path":"C:\\a.flac","seconds":95.2,"channels":1}"#),
            Some(Event::Recorded { id: 7 })
        );
        let error = r#"{"ev":"error","id":7,"what":"OSError: no microphone"}"#;
        assert_eq!(read(error), Some(Event::Error { id: Some(7) }));
        assert_eq!(read(r#"{"ev":"error","what":"x"}"#), Some(Event::Error { id: None }));
        // The call's state and anything like an answer or a dial aren't the recorder's business.
        for other in [
            r#"{"ev":"call","id":1,"state":"talking"}"#,
            r#"{"ev":"gone"}"#,
            "",
            "hello",
            "[1]",
        ] {
            assert_eq!(read(other), None, "{other}");
        }
    }

    #[test]
    fn writes_the_orders_as_agreed() {
        let line = |o| serde_json::to_string(&o).unwrap();
        let path = PathBuf::from("a.flac");
        let record = |append| Order::Record {
            id: 1,
            path: path.clone(),
            append,
        };
        assert_eq!(line(record(false)), r#"{"do":"record","id":1,"path":"a.flac"}"#);
        assert_eq!(
            line(record(true)),
            r#"{"do":"record","id":1,"path":"a.flac","append":true}"#
        );
        assert_eq!(line(Order::StopRecord { id: 1 }), r#"{"do":"stop_record","id":1}"#);
        assert_eq!(
            line(Order::Mute { id: 1, on: true }),
            r#"{"do":"mute","id":1,"on":true}"#
        );
        assert_eq!(
            line(Order::Finish { id: 1, path }),
            r#"{"do":"finish","id":1,"path":"a.flac"}"#
        );
    }

    #[test]
    fn a_program_that_keeps_ending_is_started_less_and_less_often() {
        let waits: Vec<u64> = (0..7).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(waits, [2, 5, 15, 30, 60, 60, 60]);
    }

    /// The stand-in for the real program: this test, run as a child of the others. It writes what it's
    /// told to record, says levels while it does, and dies when told "stop_record" for id 13. The finished
    /// recording is a copy of the file in `PICKUP_TEST_FLAC`, if there's one.
    #[test]
    #[ignore = "the made-up recorder the other tests start"]
    fn made_up_recorder() {
        let say = |s: String| {
            let mut out = std::io::stdout().lock();
            writeln!(out, "\n{s}").and_then(|()| out.flush()).unwrap();
        };
        say(r#"{"ev":"ready"}"#.into());
        let recording = Arc::new(Mutex::new(None::<i64>));
        let now = recording.clone();
        std::thread::spawn(move || loop {
            if let Some(id) = *now.lock().unwrap() {
                let rest = r#""me":0.5,"them":0.25,"me_seconds":3.0,"them_seconds":1.0"#;
                say(format!(r#"{{"ev":"levels","id":{id},{rest}}}"#));
            }
            std::thread::sleep(Duration::from_secs(1));
        });
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let order: serde_json::Value = serde_json::from_str(&line).unwrap();
            let id = order["id"].as_i64().unwrap();
            let path = order["path"].as_str().map(PathBuf::from);
            let part = path.as_ref().map(|p| p.with_extension("flac.part"));
            match order["do"].as_str().unwrap() {
                "record" => {
                    let mut file = std::fs::OpenOptions::new();
                    if order["append"] == true {
                        file.append(true);
                    } else {
                        file.write(true).truncate(true);
                    }
                    writeln!(file.create(true).open(part.unwrap()).unwrap(), "sound").unwrap();
                    let rest = r#""me":0.5,"them":0.25,"me_seconds":3.0,"them_seconds":1.0"#;
                    say(format!(r#"{{"ev":"levels","id":{id},{rest}}}"#));
                    *recording.lock().unwrap() = Some(id).filter(|id| *id != 13);
                }
                "stop_record" if id == 13 => std::process::exit(1),
                "stop_record" => *recording.lock().unwrap() = None,
                "mute" => {}
                "finish" => {
                    let (part, path) = (part.unwrap(), path.unwrap());
                    if part.exists() {
                        if let Some(real) = std::env::var_os("PICKUP_TEST_FLAC") {
                            std::fs::copy(real, &part).unwrap();
                        }
                        std::fs::rename(part, path).unwrap();
                    }
                    say(format!(r#"{{"ev":"recorded","id":{id},"seconds":3.0,"channels":1}}"#));
                }
                other => panic!("{other}"),
            }
        }
    }

    pub fn made_up() -> Command {
        this_test("calls::program::tests::made_up_recorder")
    }

    /// An ignored test of this very program, to run as a child.
    pub fn this_test(name: &str) -> Command {
        let mut command = hidden(&std::env::current_exe().unwrap());
        command.args([name, "--exact", "--ignored", "--nocapture"]);
        command
    }

    #[test]
    fn a_real_child_records_pauses_and_comes_back_after_a_crash() {
        let dir = std::env::temp_dir().join(format!("pickup-calls-child-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sound.flac");
        let (tx, rx) = channel();
        let program = Program::new(
            "the made-up program",
            || Some(made_up()),
            move |line| {
                let event = match line {
                    None => Some(Event::Gone),
                    Some(line) => serde_json::from_str(line).ok(),
                };
                event.is_none_or(|e| tx.send(e).is_ok())
            },
        );
        let next = || rx.recv_timeout(Duration::from_secs(20)).unwrap();
        let record = |append| Order::Record {
            id: 13,
            path: path.clone(),
            append,
        };
        assert!(
            rx.recv_timeout(Duration::from_millis(300)).is_err(),
            "nothing runs unasked"
        );
        program.want(true);
        assert_eq!(next(), Event::Ready);
        assert!(program.send(&record(false)));
        assert!(matches!(next(), Event::Levels { them: Some(_), .. }));
        // Dies in the middle, and is there again by itself.
        program.send(&Order::StopRecord { id: 13 });
        assert_eq!(next(), Event::Gone);
        assert_eq!(next(), Event::Ready);
        assert!(program.send(&record(true)));
        assert!(matches!(next(), Event::Levels { .. }));
        assert!(program.send(&Order::Finish {
            id: 13,
            path: path.clone()
        }));
        assert_eq!(next(), Event::Recorded { id: 13 });
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "sound\nsound\n", "both parts");
        // A stuck one is ended and started again.
        program.restart();
        assert_eq!(next(), Event::Gone);
        assert_eq!(next(), Event::Ready);
        // Not wanted any more, it goes by itself and stays away until it is.
        program.want(false);
        assert_eq!(next(), Event::Gone);
        assert!(!program.send(&record(true)));
        assert!(rx.recv_timeout(Duration::from_secs(3)).is_err());
        program.want(true);
        assert_eq!(next(), Event::Ready);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
