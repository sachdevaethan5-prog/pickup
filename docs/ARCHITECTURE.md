# How Pickup is put together

For anyone who wants to change it: where data flows, where the logic that can be tested lives, and how to
work on it without a phone on your desk. What Pickup does is in [FEATURES.md](FEATURES.md), the AI tools and the
command in [DEVELOPERS.md](DEVELOPERS.md).

Pickup is built on [Tug](https://github.com/Davenee12/tug), so many files, threads and crates still have its
name: `tug-ble`, `stores/tug.ts`, `tug-cli`. `tugboat` in the code is what the window calls **Drop**.

## The big picture

Pickup is a **Tauri 2** app: a Rust backend (`src-tauri/`) and a Vue 3 + TypeScript + Pinia +
Tailwind v4 UI (`src/`) in a WebView2 window. It talks to the iPhone the way a smartwatch or car kit
does, over the Bluetooth services Apple publishes for accessories. Nothing runs on the phone and
there is no Pickup server.

| Phone service | Transport | What Pickup gets | Code |
|---|---|---|---|
| ANCS (Apple Notification Center Service) | Bluetooth LE GATT | Notifications, their actions (answer/decline/clear/dial) | `ancs.rs`, `ancs_queue.rs`, `ble/actor/notifications.rs` |
| AMS (Apple Media Service) | Bluetooth LE GATT | Now Playing and remote commands | `ams.rs`, `ble/actor/media.rs` |
| Battery Service, Device Information | Bluetooth LE GATT | Battery level, model | `ble/actor/link.rs`, `device_info.rs` |
| MAP + MNS (Message Access / Notification) | Classic Bluetooth, OBEX over RFCOMM | Texts in, texts out, live text events | `map/` |
| PBAP (Phonebook Access) | Classic Bluetooth, OBEX | Contacts, photos, recent calls | `map/vcard.rs`, `map/calls.rs`, `map/service.rs` |
| HFP (hands-free, experimental) | Classic Bluetooth | Calls check / dial | `hfp/` |
| HFP, the link Windows holds for calls on this PC | Windows' Bluetooth service, by an undocumented interface | The signal bars of one line, only read, asked for every 2 s while the bar is seen. After a Windows update that changes it they aren't known | `hfp/indicators.rs` |
| A2DP (the PC as the phone's speaker) | Classic Bluetooth, via Windows' AudioPlaybackConnection | The iPhone's audio through the PC's speakers, when asked for | `pc_audio/` |

**Connection model.** The PC advertises a connectable GATT service and the iPhone connects to it,
so the PC is the GAP *peripheral*. Over that same link the PC is the GATT *client* of the iPhone's
ANCS, AMS and Battery services. One pairing from the iPhone's Bluetooth settings (or Pickup's Pair)
creates the Classic bond, and Windows derives the LE bond from it (cross-transport key
derivation), so notifications, music, battery and texts all follow from one pairing.

## Processes and threads

Three programs of its own ship: **`pickup.exe`** (the app), **`bin\pickup.exe`** (the `pickup` command and
MCP server, built from `src-tauri/crates/tug-cli`, which AI tools start as `pickup mcp`) and
**`pickup-line.exe`** (the call helper, built from `call-line/`). The screen link runs through
[agent-iphone](https://github.com/sachdevaethan5-prog/agent-iphone), a changed version of
[somebody else's program](https://github.com/minpeter/agent-iphone) that the owner sets up. It isn't part of Pickup and has its own license.

Inside `pickup.exe`:

```
                    ┌────────────────────────── WebView2 (Vue UI, src/) ──────────────────────────┐
                    │  stores/tug.ts · stores/devtools.ts · stores/tugboat.ts                      │
                    └───────────▲ Tauri events (device-status, notification, message, …)  │ invoke ─┘
                                │                                                         ▼
  ┌──────────────┐  Shared (Arc: status, now playing, calls, store, MapHandle) ┌──────────────────────┐
  │ tug-ble      │◄────────────── commands.rs (Tauri commands)     ───────────►│ tug-map              │
  │ BLE actor    │  BleHandle (mpsc + oneshot replies)    MapHandle (mpsc)     │ MAP worker           │
  │ 1 s tick     │                                                             │ MAP/MNS/PBAP/HFP     │
  └──┬───────┬───┘                                                             └──┬───────────────────┘
     │       │ tug-gatt-op helpers (one per GATT call, ≤16, time-limited)        │ MNS server (WinRT
     │       └ tug-wake-watch (sleep/resume heartbeat)                           │ listener → worker)
     │                                                                           └ tug-photos (daily)
  tug-media-keys (Windows media flyout, SMTC) ──► BleHandle
  devtools bridge (named-pipe accept loop, async task) ──► DevTools ──► MapHandle / BleHandle / store
  Drop (axum on the LAN address, only while the panel is open)
```

| Thread / task | Where | What it does |
|---|---|---|
| **`tug-ble`**, the Bluetooth actor | `ble/mod.rs`, `ble/actor/mod.rs` | Owns *all* Bluetooth LE state on its own OS thread (a current-thread runtime and a `LocalSet`, because WinRT types aren't `Send`). One `select!` over UI commands, WinRT events and a 1 s tick (retries, subscription checks, ANCS timeouts, sweeps). Nothing about the link is shared or locked. |
| `tug-gatt-op` helpers | `ble/winrt.rs` | Windows can block the call that *starts* a GATT operation for seconds when the adapter stalls, so each GATT operation runs on a short-lived helper thread that the actor awaits with a time limit (10 s, 30 s for discovery, 90 s for subscribing; at most 16 at once). |
| `tug-wake-watch` | `ble/actor/heartbeat.rs` (logic in `wake.rs`) | Compares the sleep-inclusive and awake-only clocks plus Windows' resume notification, so a real sleep is told apart from a stalled thread; sends `Woke` to the actor. |
| **`tug-map`**, the MAP worker | `map/service.rs` | Own thread and runtime. Texts in and out, live text events, contacts and calls (PBAP), HFP. Polls every 2 to 30 s depending on state; live events from the MNS server arrive on the same loop. |
| MNS server | `map/mns.rs` | The phone connects to Pickup's RFCOMM server to report new texts and send results; connections are served on the MAP worker's runtime. |
| `tug-photos` | `map/service.rs` | Contact photos, at most once a day, serialized with other PBAP users. |
| `tug-media-keys` | `media_keys.rs` | Keeps the Windows media flyout in step with Now Playing; flyout buttons and media keys send commands to the actor. |
| Developer bridge | `devtools/mod.rs`, `crates/tug-bridge/src/server.rs` | A named-pipe accept loop for the app's lifetime (at most 8 connections); answers "off" while switched off. |
| Drop | `tugboat/` | An HTTP server, a 2 s supervisor (idle stop after 10 minutes, network changes) and per-connection tasks; exists only while the panel is open. |
| `tug-hotkey` | `code_fill/win.rs` (logic in `code_fill/mod.rs`) | Owns the type-the-code and quick text shortcuts, each under its own id (RegisterHotKey belongs to the registering thread); a type-the-code press types the newest code with SendInput on a short-lived `tug-code-fill` thread, a quick text press notes what's in front and opens the composer on a short-lived `tug-quick-text` thread (`quick_text/win.rs`). |
| `tug-share-watch` | `share_privacy/win.rs` (logic in `share_privacy/mod.rs`) | Hide previews while sharing or presenting: sleeps on a condition variable until Pickup's window is on screen or a pop-up finds the screen shared; then one look every 2 s (shell notification state, display topology, a pass over top-level window classes, reading the titles of browser and Teams windows only, compared on the spot and never kept or logged: about 0.3 ms) until the window hides and hiding clears. Each pop-up also takes a fresh look (on a short-lived `tug-share-look` helper, at most 500 ms) before it shows. It fails closed: no answer in time, or a failed Windows call with nothing found, hides the preview and blurs the window with a banner saying Pickup couldn't check; a look stuck for 2 s is replaced by a fresh one (at most three at once). When hiding starts, the phone's pop-ups stay on the screen without their words, and only Open and Dismiss work (`toast/list.rs`). |
| `tug-focus-watch` | `focus_mode/win.rs` (logic in `focus_mode/mod.rs`) | Focus mode: sleeps on a condition variable while Focus mode is off. While on, one look every 2 s for the switches that are on: the shell's full-screen answer (confirmed as for hiding previews), the ConsentStore's microphone and webcam entries in the registry (apps using them now, Pickup's own left out; a count only), and the foreground program against voice typing's editor and terminal list. A focus starts after 5 s and ends after 20 s without a sign of it; changes go to the window as `focus-state`, which holds pop-ups and sums them up at the end. Nothing waits on it, and the log names only the category. |
| `tug-voice-key`, `tug-voice` | `voice/` | Only once voice typing is switched on. One owns the hold-to-talk shortcut and the small listening sign, the other runs each hold: microphone while the keys are down, the engine, the text rules, SendInput. The usual build listens with Windows' own offline recognizer. With `--features whisper` there are two more engines (whisper.cpp), whose models are downloaded once |
| Pop-ups, calls, tray | `desktop.rs`, `toast/`, `tray.rs` | One window of Pickup's own at the top of the screen (`desktop.html`, `src/desktop/`) shows the call and every pop-up. `toast/list.rs` has the rules: how long each stays, what waits while you're away or a film is on, and that a reply being written never goes. The window never takes the keyboard until you click into a reply box, and its commands answer only its own page. Out of the bar: the window comes up see-through, its page draws a box exactly over the bar and says so (`desktop_drawn`), the bar goes, and the box grows (`motion.ts`). Back into it: the bar comes over the shape in the shape's size, the window hides, and the bar gets smaller. So one of the two is always there. With no bar to go into (switched off, or something fills the screen) the page slides up over the edge, and what comes in those 200 ms is shown next. A Windows pop-up (`toast/native.rs`) is left for a call or a code when that window can't open. The tray runs on the main thread. |
| `tug-bar` | `bar/` | The bar at the top of the screen. Started the first time there's something to show, and asleep in its message loop from then on. `mod.rs` decides what it says when it's told that something changed, `strip.rs` has the sizes, the layout and the motion, `card.rs` lays out the card that opens in the same window when the mouse is held still on it, `draw.rs` draws it in software (Direct2D, DirectWrite) into a small bitmap, `window.rs` hands that to Windows, which keeps it. Drawn once for each change, or once per screen refresh for the 0.45 s it moves. Windows tells it about full screen, the lock, the display and its colors. Timers run only while the mouse is on it or its card, for the 2 s of a word like "Charging", and once after another window came to the front. |
| `tug-jump-list` | `quick_actions/win.rs` (logic in `quick_actions/mod.rs`) | A short-lived COM thread that hands the taskbar jump list's Tasks to Windows, at startup; nothing waits for it. |
| Calls | `calls/`, `call-line/` | Windows gives a phone's calls and their sound only to an app with a package, so `pickup-line.exe` is installed as one ("Pickup Calls", unsigned, one administrator's yes). Pickup starts it and they speak lines of JSON over stdin and stdout. `line` is what it says about each call and what it's told to do, `program` keeps it running and starts it a second time to record. `engine` puts the calls, the owner's presses and the CRM's answers together, with the time passed in. `crm` hands calls over and keeps what the CRM hasn't confirmed ([CRM.md](CRM.md)). A call is recorded only after a press on Record |
| The phone's screen | `phone_link/` | Starts agent-iphone as a child, only while it's needed, and speaks MCP with it. `gate` says what an AI tool may do, `steps` does it, `messages` reads a conversation, `duo` answers a sign-in for the owner, `live` opens the way for the live page, `status` has what the phone's status bar shows, for a bar of Pickup's own (no AI tool gets it), `air_pair` pairs without a cable |
| Sign-in window | `sign_in.rs`, `authenticator/` | The small window for codes and requests. `tug-code-box` watches for a code box in the browser while there's an authenticator account, `tug-near` asks Windows whether the iPhone's link is up |
| Automatic updates | `updater/mod.rs` (logic in `updater/policy.rs`) | Only in release builds with a real public key in `tauri.conf.json`. An async task that looks at the clock every minute: the first check 90 s after startup, then every 6 hours (an hour after a failure), while Download updates automatically is on. `tauri-plugin-updater` fetches `latest.json` from GitHub Releases, downloads the NSIS installer and verifies its minisign signature; the verified bytes wait in memory until the person clicks Update (`update_apply`, refused during a ringing call, a Drop transfer or voice typing) or quits from the tray. Applying runs the exit tidy-up (`tidy_before_exit`), starts the installer in update mode and exits; the installer restarts Pickup, which reopens the saved screen. |
| PC media | `pc_media/` | No thread of its own: while the iPhone rings, `pc_media_pause` pauses what plays on this PC (Windows' media sessions) on a time-limited helper (`off_thread`) and keeps those sessions behind a mutex, watching each for the person playing it themselves, until `pc_media_resume` or `pc_media_release`. |
| PC audio | `pc_audio/` | One thread (`tug-pc-audio`) that opens, lets go and looks, strictly one after the other: asking Windows for the connection while its service is off fails (and crashed a test program). Each WinRT call still runs on a time-limited helper (`off_thread`). Letting go is closing the connection (0.3 s at most before going on: with music streaming the close hangs, and the switch is what ends it) and then switching Windows' "audio source" service for this iPhone off and straight on (`policy::cycle`, `BluetoothSetServiceState`, 7 to 10 s, no administrator): after a close alone Windows keeps letting the iPhone in, and it's back within 3 s. A file, `pc-audio-open` in the local data folder, exists from before the opening until that's done, so the next start or the uninstaller finishes it after a crash or a shutdown. At the start and 5 s after the iPhone connects it also looks whether the iPhone's sound is here unasked, and sends it away at most twice in 10 minutes, never with the automatic switch on. Each switch leaves one dead, hidden audio input in Windows' registry. Follows the connection through a status hook on `Shared` (stop on a phone switch; the opt-in automatic switch). Closed on Stop, Forget and exit. |

**Talking between them.** `BleHandle` and `MapHandle` are unbounded mpsc senders of commands, with
oneshot replies. `Shared` (`state.rs`) is the one `Arc` everything holds; `update_status` and
`update_now_playing` emit to the UI only when something changed, under the lock, with a `rev` that
counts the changes (PC audio's status has one too; Drop's and Developer tools' statuses number
each copy as it's composed, `RevCounter`). Events and reads can still reach the window out
of order (a startup read, a command's answer), so the stores keep the highest `rev`
(`lib/ordering`), and a notification list read can't undo a removal that landed while it was in
flight.

**Events to the UI** (Rust to Vue) are listed, with their types, in `EventPayloads` in `src/lib/ipc.ts`.

## Startup

`src-tauri/src/lib.rs` (also, before the store opens: sweep any decrypted scratch a backup import
left in `backup-tmp`): claim Pickup's AppUserModelID (`quick_actions::init`, before any window) →
plugins (single-instance first, so a second launch just shows the window or carries out its
`--action`; log with rotation; notification; dialog) → withdraw the last run's pop-ups and, running
elevated, move an old all-users Start with Windows entry back to this user if Pickup lives in that
account's own Local AppData (both off the main thread; this run's own pop-ups wait for the
withdrawal, at most 3 s, so it can't take them back;
`autostart.rs` owns the HKCU Run entry, quoted, with `--minimized`) → create the data folder →
open the SQLite store and migrate → queue this launch's `--action`, if any, and build the taskbar
jump list (off-thread) → `Shared` → start the BLE actor → start the MAP worker → media
keys → Drop service (cleans partial uploads) → developer bridge → register state →
automatic updates (`updater`: does nothing without a public key) → a one-off cache trim → tray → WebView2 watch (reloads the page if its process dies or hangs; rebuilds the
window if WebView2's browser process exits, except during a Windows shutdown) → show the window unless
started minimized.
Closing the window hides it to the tray (unless the user turned that off); on exit Pickup withdraws its
toasts, stops Drop and hands PC audio back to the phone (up to 15 s if it was on, with the windows hidden). When Windows is signing out or shutting
down (`session_end.rs`: the main window is subclassed for WM_QUERYENDSESSION/WM_ENDSESSION, backed
by `SM_SHUTTINGDOWN`), exit runs inside WM_ENDSESSION and Windows waits for it, so it skips the
toast withdrawal and Drop's temp cleanup (both done at the next start) and doesn't wait for PC
audio to close; a log line times the exit either way. The uninstaller runs
`pickup.exe --remove-from-path` before removing files, which takes Pickup's `bin` folder off the user's
PATH whatever its length (`run_uninstall_step` in `lib.rs`) and exits without starting the app.

## Data flows

**A notification arrives (ANCS)**

```
iPhone ─ANCS Notification Source─► WinRT handler ─Event─► BLE actor
  ancs::parse_notification_source ─► ancs_queue (one Control Point request at a time)
  ─► Data Source chunks ─► ancs::Reassembler ─► store.upsert_notification (fresh?)
  ─► emit "notification" ─► stores/tug.ts ─► lib/popup + lib/senders + quiet hours/VIPs
  ─► lib/toastSpec ─► invoke show_toast ─► toast/list.rs ─► desktop.rs ─► src/desktop
  (Messages app? also map.refresh() so the text itself is fetched)
```

Subscribe to Data Source *before* Notification Source. ANCS UIDs are only valid within one
connection, so each subscription gets a session id. After a reconnect iOS replays what's on the lock
screen flagged pre-existing; Pickup matches those to existing rows instead of duplicating, and pops up
only replays that are new to Pickup and arrived during the gap (`lib/reconnectPopups.ts`).

**A text arrives (MAP/MNS)**

```
iPhone ─MNS event report─► MNS server ─► MAP worker: mns::event_action ─► sync()
  update inbox ─► list (map/listing.rs) ─► get each new message (map/bmessage.rs)
  ─► store.insert_incoming (messages.rs) ─► emit "message" ─► learn names ─► emit "contacts"
```

The ordinary text pop-up comes from the Messages *notification* (ANCS); the MAP copy fills the
conversation. iOS lists only about 10 inbox texts, so after a long gap Pickup flags the oldest new text
(`gap_before`) and the thread says earlier texts may only be on the phone.

**Sending a text**

```
composer ─► invoke send_message ─► map::service::send_text
  store.insert_outgoing (pending) + emit "message"      ← shows at once, even if the worker is busy
  ─► MapCommand::Deliver(row id) ─► command_queue: ahead of every refresh, check and mark-read
  ─► worker pushes the bMessage over OBEX (on the open session: the PushMessage alone)
  ─► accepted / unconfirmed ("May have sent") / failed (Retry) ─► emit "message"
  ─► later MNS SendingSuccess/Failure ─► mns::choose_outgoing settles it
```

A send never waits for a whole refresh: the worker looks at its queue between a refresh's steps
(after the listing, before each download, before the contacts and calls pulls, between mark-reads),
and a contacts or calls pull in progress is dropped (its own PBAP connection) and retried later.
What it can't cut into is one OBEX exchange already on the wire, or a message-access connect in
progress. Typing a text opens message access if it isn't open (`warm_texts`). The log follows each
send by id only: `send N: queued`, `pushing after … ms in the queue`, `accepted it in … ms`, and the
phone's own report `… ms after accepting it`.

**Which group a text is from** (`groups/`)

```
the phone's log, over the screen link ─► phone_link/status.rs ─► groups::from_log(shared, when, line)
  log.rs: donotdisturbd's entry for a text: its type, who (a key), which conversation (a key)
Bluetooth text stored ─► groups::text_stored     (either can come first, or the log not at all)
  ─► log::pair: by time and sender; one text, one line, or it isn't said
  ─► messages.group_id ─► emit "message" again ─► the window moves it, emit "text-groups"
the group read on the phone's screen (Look on iPhone, read_conversation_on_phone) ─► groups::from_screen
  that very text, by that very person, at that time ─► the same
```

Bluetooth never says that a text is from a group. A text that can't be told apart stays with its sender,
and its words are never a reason to move it. The phone's keys are learned, and learned again when they
change: a group's id is Pickup's own. A group has no address anywhere, so nothing can text one of its
members by mistake, and an answer begun under a text that turns out to be a group's isn't sent.

```
composer ─► invoke send_to_group ─► groups::send ─► phone_link/to_group.rs (the owner's click on Send)
  opens the group in Messages ─► its name, and a text Pickup has from it ─► types ─► looks again ─► Send
  ─► accepted / unconfirmed / failed, with why. Never over Bluetooth
```

**Bringing in history from an iPhone backup** (Settings > Messages)

```
backup_list ─► discover.rs: %APPDATA%\Apple\MobileSync\Backup\*, %USERPROFILE%\Apple\MobileSync\Backup\*
  (Info/Manifest/Status plists: name, model, iOS, date, size, encrypted, too old/unfinished)
  the window names a backup by id only; Pickup keeps the folder (or Windows' folder picker, from Rust)
backup_open(id, password?) ─► tug-backup thread (BackupService in backup/mod.rs)
  encrypted? keybag.rs: PBKDF2-SHA256 (DPIC rounds, progress + Cancel) → PBKDF2-SHA1 → AES unwrap
             of the class keys (wrong password = failed integrity check) → ManifestKey
  Manifest.db decrypted into backup-tmp\<session> ─► manifest.rs: HomeDomain Library/SMS/sms.db
  (+ -wal), MediaDomain Library/SMS/Attachments/* ─► decrypt.rs (per-file key, AES-256-CBC, chunked)
  ─► smsdb.rs + typedstream.rs ─► SmsData in memory; the decrypted databases deleted at once
  ─► import::scan ─► "backup-import" { phase: ready, scan }
backup_import(texts, photos) ─► import.rs: plan (a group chat? left out; guid already imported?
  the same text from Bluetooth by direction + match_key + words + time? which address Pickup already
  uses?) ─► batches
  of 500 in transactions ─► photos: decrypt to scratch → SHA-256 → attachments\<hash>.<ext>
  ─► "backup-import" { phase: done, summary } ─► the session (keys, data, scratch folder) dropped
window: stores/backup.ts re-reads messages and conversation heads; MessageThreads loads a
  conversation's whole history when it opens (conversation_messages); photos via attachment_preview
  (wic.rs: JPEG preview; HEIC needs HEIF Image Extensions, then HEVC Video Extensions, and the hint names which) and open_attachment (default app)
```

Imported rows are ordinary `messages` with source `iphone-backup` (keyed by the backup's message
guid, so a re-run or a cancelled run adds only what's new), plus `edited`/`unsent` and
`message_attachments`. Only one-to-one conversations come in: group chats (more than one other
person, or marked as a group by iOS) stay on the iPhone, because Messages in Pickup holds only
conversations it can reply to and Bluetooth can't send to a group. A Bluetooth text the import
matched is never changed: its photos are attachment rows pointing at it, undone by Remove imported
history. The other way round, a Bluetooth text listed after the import that the backup already has
is kept but hidden behind the imported row (`dup_of`, v14), and Remove imported history shows it
again (hidden only if its conversation was deleted).

**A media command**

```
Now Playing / Ctrl+K / Windows media keys / MCP media_control
  ─► Command::Media ─► BLE actor ─► ams::CommandGate (drop a duplicate queued behind a stall)
  ─► AMS Remote Command write
```

**Album art on Now Playing**

```
song changes ─► stores/albumArt: lib/albumArt artChoice
  Show album art on, artist + album known, Pickup on screen ─► invoke album_art(artist, album)
    ─► album_art.rs: <data>/album_art/<sha256(artist, album)>.img? ─► data: URI (no network)
       a miss in the last day (.none)? ─► nothing
       Gate: wait 600 ms (a newer song gives up this one), ≤ 1 lookup / 2 s
       ─► iTunes Search (artist + album only) ─► pick: artist and album, normalised ─► 600 px cover
       ─► cache (50 MB, least recently used trimmed) ─► data: URI
  cover ─► lib/artCanvas: one 24 px canvas pass ─► extractPalette ─► cardTint (WCAG AA or none)
  ─► NowPlayingCard: --art-from/--art-to/--art-accent (eased, swapped with reduced motion)
```

**An MCP tool call**

```
AI tool ─stdio─► bin\pickup.exe mcp (rmcp) ─named pipe─► tug-bridge server
  hello → "off"? → challenge/proof (HMAC over nonces) → call
  ─► DevTools::handle: switch on? rate limit ok? ─► devtools/tools.rs ─► store / Shared / MapHandle
send_text: recipient::resolve ─► confirm.rs opens a card ─► emit "devtools-confirm"
  ─► desktop.rs, at the top of the screen (Send armed after 1.5 s), or ToolConfirmCard.vue while
     Pickup's window is in front (and focused) ─► devtools_confirm
  ─► Approved? map::service::send_text (same path as above) ─► result back over the pipe
```

**Files to the phone (`pickup drop`, `send_file_to_phone`)**

```
pickup drop report.pdf ─► tug-cli: resolve against its folder, outgoing::check (regular file, links
  followed) ─► Call::OfferFiles { paths, stdin?, wait_secs, progress: true }
  ─► DevTools::handle: "Send files to your iPhone" on? rate limit ─► devtools/outgoing.rs checks
     again (size, names::sanitize) ─► Progress::Confirming ─► confirm.rs card (Ask::Files)
  ─► Send? DropService::hold (starts Drop) ─► Session::hold: offers + held.rs Hold (window)
     no phone page open? the panel opens, "Scan to receive report.pdf on your iPhone"
  ─► every 500 ms Session::held: Progress::Waiting ─► phone fetches every chunk ─► Delivered
     window over (+ up to 60 s for a file still coming) ─► withdrawn, TimedOut
  ─► OfferResult ─► "Delivered: your iPhone downloaded report.pdf." (exit 0) / exit 1
```

Progress lines (`{"type":"progress",...}`) go only to a call that asked for them, after the
handshake. The supervisor's 2 s tick also settles holds (`held_tick`), so a command stopped with
Ctrl+C never leaves files on offer past their window, and switching sending files off (its switch,
the master switch, Revoke access) withdraws every hold at once (`Session::cancel_all_holds`), even
one whose `--no-wait` caller has gone.

**A Drop upload**

```
QR: http://<LAN IPv4>:<port>/#<secret>   (the secret after # is never sent)
phone page ─POST /api/up─► PUT chunks (XChaCha20-Poly1305, keys from HKDF of the secret)
  every request MAC'd (first phone binds, replays refused) ─► tugboat/session.rs
  first upload: can Pickup write to Pictures\Wi-Fi Drop? Controlled folder access refusing it (access
  denied) ─► Downloads\Wi-Fi Drop, and the panel says why; refused there too ─► "blocked" to the phone
  ─► finish: sanitized name, " (2)" on collisions ─► that folder + Mark-of-the-Web
  ─► emit "tugboat-status"
```

**The shared clipboard (Drop)**

```
PC → phone: tray "Send clipboard to iPhone" (emits tugboat-send-clipboard) / Ctrl+K / the panel
  ─► stores/tugboat.ts sendClipboard (one press, one send) ─► invoke tugboat_send_clipboard
  ─► clipboard::read_for_sharing (Win32, off the main thread) ─► clip::prepare
     (text ≤ 256 KB; a CF_DIB picture ─► dib.rs ─► PNG ≤ 64 MB / 24 MP, held in memory as a hidden offer)
  ─► Drop starts if it's off ─► Session::send_clip ─► clip::Outbox (waiting, 2-minute window)
  no phone on the page? the panel opens: the code says "Scan to receive your clipboard on your iPhone"
phone page polls GET /api/state ─► { clip: { id, text | image } } ─► big Copy card
  (a picture is fetched chunk by chunk like any offer) ─► POST /api/clip { id } (signed, sealed)
  ─► Outbox: delivered, contents let go ─► emit "tugboat-clip" ─► "Your clipboard is on your iPhone"
  2 minutes with no acknowledgement ─► dropped ─► "tugboat-clip" expired ─► "wasn't sent"
phone → PC: "Paste to PC" ─► POST /api/text ─► clipboard::set_text_private (no history, no cloud
  sync) ─► emit "tugboat-text" ─► "Copied from your iPhone"
```

The page is plain HTTP, so it isn't a secure context: browsers give it no `navigator.clipboard`.
Copy uses `execCommand("copy")` inside the tap (`tugboat-page/clip.ts` `copyWith`), and if the browser
refuses, the page selects the text and says to press and hold it. Pictures can't be put on the
clipboard from such a page, so the page shows the picture to press and hold.

**A taskbar quick action (jump list)**

```
right-click Pickup on the taskbar / in Start ─► Tasks: New message · Drop · Copy latest code ·
  Settings
  each task is a shell link: pickup.exe --action <id>   (the exe path made plain by shell_path: tauri's
  current_exe is a \\?\ verbatim path, which IShellLinkW::SetPath rejects; registered by quick_actions/win.rs under the
  AppUserModelID the process claims: the bundle identifier, which the installer stamps on the
  Start menu shortcut; a cargo build uses "<identifier>.dev" so it never repoints the installed list)
Pickup running?  the new pickup.exe hands its args to the running one (single-instance) and exits
              ─► quick_actions::receive: queue it, tray::show, emit "quick-action" (no payload)
not running?  this launch is Pickup: setup queues parse_args(launch_args()) (args_os, read lossily: a non-Unicode argument can't abort Pickup)
UI (App.vue), only after tug.init() has loaded history and settings, and on every nudge:
  invoke take_quick_actions ─► the queue, drained (each click runs once; duplicates of a waiting
  action collapse) ─► lib/quickActions ─► the same paths as Ctrl+K / Ctrl+N / Ctrl+Shift+C / Ctrl+,
```

A nudge carries nothing, so one lost to a page that's still loading loses nothing: the action
waits in the queue until the next take.

**Quick text (texting someone from any app)**

```
Settings > Messages > Quick text from any app (off by default) ─► set_quick_text_hotkey
  ─► quick_text::apply ─► the tug-hotkey thread registers it under its own id (or "inUse")
the shortcut, pressed in any app ─► quick_text::pressed (on tug-hotkey): what's in front, now
  ─► tug-quick-text: how Pickup's window is (behind / minimized / in the tray) ─► remember it
     (pressed in Pickup itself: nothing to give back) ─► quick_actions::receive(QuickText):
     queue, tray::show, emit "quick-action"
UI: take_quick_actions ─► "quick-text" ─► tug.openQuickText ─► QuickText.vue: lib/recipients
  (the people you text, then contacts, or a typed number) ─► Enter ─► tug.sendMessage, as in Messages
  sent, or Esc ─► quick_text_done(giveBack) ─► the app it was pressed in gets the keyboard back,
                  then Pickup's window goes back to how it was
  may have sent / not sent ─► quick_text_done(false) ─► Pickup stays on that conversation
  error (nothing recorded) ─► the composer stays open with the text
```

**Voice typing (hold to talk)**

```
hold the shortcut ─► tug-voice-key: note the window in front ─► tug-voice
  Windows' privacy switch blocks the microphone? ─► "Microphone blocked"
  sound in memory only, while the keys are down ─► too short, silent or only noise? stop
  ─► the engine (voice/engine.rs picks it, voice/win/ runs it)
  ─► voice/text.rs: spoken symbols, casing, code or prose by the program in front
  ─► keys let go and the same window still in front? ─► SendInput
```

The two whisper.cpp engines are a cargo feature, `whisper`, off in the usual build. It needs CMake and LLVM on
top of what's in [CONTRIBUTING.md](../CONTRIBUTING.md), and `.cargo/config.toml` has its build settings: a fixed
AVX2 instruction set, and the C runtime linked in. The models are ggml-base.en (78 MB, English) and
large-v3-turbo (834 MB, many languages), both 8-bit, from Hugging Face addresses pinned to a commit and
checked against the SHA-256 in `voice/model.rs`. The prompt (`voice/vocab.rs`) has the owner's own words and
the names they text most, and a phrase that only plays the prompt back is dropped.

## Where the testable logic lives

Bluetooth can't run in CI, so decisions live in **pure modules** that take plain values and return
plain values; `ble/`, `map/session.rs`, `toast/native.rs` and the other WinRT code stay thin I/O
that calls them. Every module below has a `#[cfg(test)]` suite.

| Module | What it decides |
|---|---|
| `ancs.rs`, `ancs_queue.rs` | ANCS wire format and reassembly; one-request-at-a-time queue with retries and timeouts |
| `ams.rs` | AMS wire format, `NowPlaying`, `CommandGate` (one press, one command) |
| `store.rs`, `messages.rs` | SQLite + FTS5 history, settings, migrations; conversations, contacts, name learning, send states |
| `link_policy.rs` | What a failed connect means, the sticky "away" state, waiting for link-up, keep-or-relink after wake, when to ask for a re-pair, when to check the ANCS subscription again after the link cut a probe off (2, 4, 8 s, then every 15 s) and how often an unchanged check is logged |
| `wedge.rs` | An adapter that's connected but not answering: relink with backoff and a cap |
| `forgotten.rs` | The iPhone forgot this PC while Windows kept the bond: a link that keeps coming up and dropping at once on a phone that has worked here before, Windows' stale-bond error twice, or refused connects while the link is also flapping. Refusals alone never count (a healthy phone refuses too, with Share System Notifications off or after Don't Allow), nor do blips while notifications are subscribed; never while it's locked, and not after a wake, radio change or adapter stall |
| `wake.rs` | A real sleep vs a stalled thread, from two clocks and the resume flag |
| `map/contacts_watch.rs` | When to check the phonebook (every 10 min, plus triggers; every 10 s while the switches are on screen), whether a check must pull the names (PBAP 1.2 version counters), when an empty phonebook means Sync Contacts is off |
| `pin_confirm.rs` | The PIN prompt waiting on the user, by id, so one pairing's leftovers can't close the next's |
| `map/command_queue.rs` | The message worker's priority order: sends before refreshes, mark-read last |
| `map/obex.rs`, `bmessage.rs`, `listing.rs`, `vcard.rs`, `mns_event.rs`, `mns.rs`, `pick.rs` | OBEX framing, MAP/PBAP parsers, MNS event handling, which paired device is the iPhone |
| `map/charset.rs`, `sms_pdu.rs` | A text's bytes to words without U+FFFD: UTF-8, then UTF-16, CESU-8, a cut-off last character, Windows-1252; native SMS PDUs |
| `devtools/confirm.rs`, `rate_limit.rs`, `recipient.rs`, `settings.rs` | The send-confirmation state machine (texts and files), per-tool limits, name → contact, switch defaults |
| `crates/tug-bridge` (`auth`, `protocol`, `framing`, `paths`, `time`, `launcher`) | Bridge protocol and handshake (the whole exchange is also tested over a real pipe); how a caller is named (an AI tool's own name tidied, else the app that started `pickup mcp`, and always "(an AI tool)" on the card) |
| `crates/tug-cli` (`args`, `format`, `mcp`) | Command parsing, terminal output, MCP tool mapping |
| `tugboat/crypto.rs`, `names.rs`, `auth.rs`, `upload.rs` | Drop keys and sealing (a test vector shared with the phone page), safe file names, request MACs, chunk bookkeeping |
| `tugboat/net.rs`, `tugboat/tally.rs`, `tugboat/session.rs` (`choose_folder`) | Which adapter the phone can reach (including a Hyper-V external switch); logging strangers' refused requests once a minute with a count; Pictures or the Downloads fallback |
| `autostart.rs`, `session_end.rs` | Start with Windows over a `Registry` trait (tested with a fake: HKCU only, moving an old HKLM entry only for a Pickup in the process user's own Local AppData); what exit skips when Windows is ending the session |
| `tugboat/held.rs`, `devtools/outgoing.rs`, `crates/tug-bridge` `outgoing` | Files sent to the phone with `pickup drop`: when a hold is delivered, timed out (with grace for a file still coming) or withdrawn; which paths may be sent at all (regular files, links followed, no devices or pipes) |
| `tugboat/clip.rs`, `tugboat/dib.rs` | The shared clipboard: one waiting clipboard at a time, delivered only on the phone's word, dropped after 2 minutes, what can be sent; a clipboard bitmap to PNG |
| `quick_actions/mod.rs` | Taskbar quick actions: reading `--action` from a launch, the jump list's tasks, the AppUserModelID for installed, portable and cargo builds, the take-once queue (quick text's shortcut uses it too, never as a task or a launch) |
| `quick_text/mod.rs` | Quick text: the shortcut list (shared with `src/lib/quickTextHotkeys.json`; no Ctrl+Alt, none of Pickup's other shortcuts), off unless switched on, where the keyboard goes back to when the composer closes |
| `codes.rs` | One-time codes; a port of `src/lib/codes.ts`, both tested against `src/lib/codes.cases.json` |
| `code_fill/mod.rs` | Code fill: what may be copied or typed, the newest fresh code, the clipboard-clear rule, the shortcut list (shared with `src/lib/codeHotkeys.json`), keystrokes |
| `toast/list.rs`, `cache_trim.rs`, `diagnostics.rs` | What the pop-ups show, for how long, and what each button does; cache caps; diagnostics redaction |
| `album_art.rs` | Album art from Apple's catalog: names normalised (editions like Remastered/Deluxe and featured artists set aside), the best match by artist and album, the cache key, the day-long miss memory, the debounce and rate limit (`Gate`); the cache and setting tested with a fake network |
| `share_privacy/mod.rs` | Hide previews while sharing or presenting: which signals mean someone may be watching (shell state confirmed by the foreground window covering its monitor, duplicate display, known share and slideshow windows by program + class), which one names the reason, the log line, what a hidden pop-up says, and that no answer means hidden (which looks to join, start or give up on), which pop-ups to take back when hiding starts |
| `focus_mode/mod.rs` | Focus mode: its switches (off by default), which reason a look names, which apps count as using the microphone or camera (not Pickup, not an entry left behind for over 12 h), and the debouncing that keeps a blip from starting a focus or a quick look elsewhere from ending one |
| `voice/mod.rs`, `text.rs`, `engine.rs`, `model.rs`, `audio.rs`, `vocab.rs` | Voice typing: what a hold means and what it says when it can't, spoken symbols and casing, which engine listens, the models' downloads against a made-up server, telling speech from noise, and the hints |
| `backup/discover.rs`, `keybag.rs`, `decrypt.rs`, `manifest.rs`, `smsdb.rs`, `typedstream.rs`, `import.rs`, `clock.rs`, `files.rs` | Bring in your full history: which backups exist and what they are; iOS backup encryption (keybag TLV, both PBKDF2 steps, RFC 3394 unwrap, AES-256-CBC streaming, against RFC vectors and a generated encrypted backup); Manifest.db and its NSKeyedArchiver file records; Messages' tables across iOS versions, Apple-epoch times, which chats are groups (left out), edits, unsends, tapbacks; the text in `attributedBody`; what's new, dedupe against Bluetooth texts (the phone's zoneless times read in UTC with an offset Pickup knows, never guessed; nothing after the backup's date), resumable batches, Remove imported; content-addressed photo files, key checks, the scratch folder and its startup sweep. `backup/mod.rs` runs a whole encrypted backup end to end in a test |
| `pc_audio/policy.rs` | PC audio on/off state machine (stale attempts can't turn it on), the off-and-on of the iPhone's audio service and its tries, how often an unasked iPhone is sent away, what Windows' open status means, which audio device is the iPhone (never a guess), when to turn on by itself |
| `phone_calls.rs` | The calls on the phone right now: category 1 rings, category 12 (iOS 27, undocumented) is going on, and its removal is the end. Whether the list can be trusted: not while the link is down, in a blip, or while the phone repeats what's on it. While a call goes on the phone is asked about it every 30 s (`check_calls`), because the word that it ended can get lost in a blip |
| `pc_media/policy.rs` | Pausing music and videos on this PC while the iPhone rings: which of Windows' media sessions to pause (playing, not Pickup's own, not the phone's), and whether one Pickup paused is still as it left it (same track, never played since) when the call is over |
| `updater/policy.rs` | Automatic updates: whether the build is set up (a real minisign public key, not a debug build), installed vs portable, newer-only version comparison (no downgrades), the check schedule, what a check leads to, what holds a restart (a ringing call, a Drop transfer, voice typing), applying on quit, the release-notes headline |
| `calls/engine.rs` | When a call is recorded and when not, and whole calls with a made-up iPhone, CRM and helper (`calls/tests.rs`), also that no AI tool gets near any of it |
| `phone_link/gate.rs`, `steps.rs`, `messages.rs`, `waiting.rs` | What needs the owner's click on the phone's screen, lists of steps, whose conversation is open and how its screens join, and waiting for Face ID |
| `authenticator/totp.rs`, `site.rs`, `near.rs` | The codes themselves (RFC 6238), which page may get one, and whether the phone counts as near |
| `groups/log.rs`, `groups/store.rs`, `phone_link/to_group.rs` | Which text goes with which line of the phone's log, what is stored about a group, and sending to one on a made-up screen: whose conversation it is before every touch |
| `network_access.rs`, `return_call.rs` | Which firewall rules and networks are good enough, and which way a call goes back |

Frontend logic lives in **`src/lib/*.ts`**, most of it with a Vitest `*.test.ts` beside it. Components and
stores call these and don't grow logic of their own. Good ones to start with: `notch` (which one thing the notch
shows), `popup` and `toastSpec` (what pops up and how), `codes` (one-time codes, the same cases as `codes.rs`),
`commands` (Ctrl+K), `connectionStatus` (one wording for the link everywhere), `ordering` (the newest state
wins over late events) and `liveLook` (the live page). The phone's Drop page has its own in `src/tugboat-page/`.

Integration tests: `tugboat/tests.rs` plays the phone over a real socket; `tug-bridge` tests run the
handshake over a real named pipe (including a low-integrity impostor). Hardware probes live in
`src-tauri/examples/` (`map_probe`, `hfp_probe`; `cargo run --example …`).

## Rust ↔ TypeScript: `src/types/protocol.ts`

Everything the backend sends to the UI or takes from it is a serde type in Rust **mirrored by hand**
in `src/types/protocol.ts`: `state.rs`, `store.rs`, `ams.rs`, `ancs.rs`, `messages.rs`,
`map/calls.rs`, `map/health.rs`, `toast/`, `code_fill/`, `tugboat/`, `bt_inventory/`, `devtools/`, `voice/`,
`pc_audio/policy.rs`, `share_privacy/`, `focus_mode/` and `backup/`.

- App-facing types use `#[serde(rename_all = "camelCase")]` (fields and enum variants), so
  `contacts_off` in Rust is `contactsOff` in TypeScript.
- **Change both sides in the same commit.** No test compares them automatically; a few Rust tests
  pin JSON shapes (`toast/mod.rs`), and the PR checklist asks.
- The developer bridge's wire protocol (`crates/tug-bridge/src/protocol.rs`) is separate: it uses
  `snake_case`, is versioned, and isn't mirrored in TypeScript.

## Storage

| What | Where |
|---|---|
| History and settings (SQLite, FTS5) | `%APPDATA%\<app id>\pickup.db` |
| App icons, album art, contact photos | `%APPDATA%\<app id>\` (`icons/` 50 MB cap, `album_art/` 50 MB cap, `contacts/`) |
| Logs (2 MB × 5, rotated) | `%LOCALAPPDATA%\<app id>\logs` |
| Bridge token, half-received Drop files | `%LOCALAPPDATA%\<app id>\` |
| Photos and videos brought in from an iPhone backup (`<sha-256>.<ext>`) and their JPEG previews | `%LOCALAPPDATA%\<app id>\attachments\` (`thumbs\`) |
| Decrypted scratch while a backup is read (deleted after, swept at every start) | `%LOCALAPPDATA%\<app id>\backup-tmp\` |
| Authenticator keys, sealed by Windows for this user | `%LOCALAPPDATA%\<app id>\authenticator.dat` |
| Calls the CRM hasn't confirmed yet, with their recordings | `%LOCALAPPDATA%\<app id>\calls\` |
| Files received with Drop | `Pictures\Wi-Fi Drop` (`Downloads\Wi-Fi Drop` while Controlled folder access refuses Pictures) |

`<app id>` is the `identifier` in `src-tauri/tauri.conf.json`. The schema is a baseline plus an
append-only `MIGRATIONS` list in `store.rs`, tracked with `PRAGMA user_version`; each migration runs
in its own transaction, and a database newer than the build is left alone.

## Working without a phone

`npm run dev` opens the UI in a browser at `http://localhost:1420` with `src/lib/devMock.ts`
standing in for the backend (dev builds only, never bundled). Add a scenario to the URL. The list with every
option is at the top of that file. The ones you'll want most:

| URL | Shows |
|---|---|
| `/` | A connected iPhone with sample history |
| `/?setup` (`&btoff`) | The first start, played through from pairing to the first notification |
| `/?forgotten`, `/?away`, `/?textsoff`, `/?lasterror` | A connection that needs something |
| `/?call`, `/?call=facetime` | A call rings after 1.5 s |
| `/?codefill`, `/?textonly`, `/?popupreply` | A code or a text arrives |
| `/?drop` (`&android`), `/?dropwait`, `/?dropnonet`, `/?tugboatclip` | Drop with a phone, without one, without a network, and sending the clipboard |
| `/?devtools`, `/?devconfirm`, `/?devconfirmfiles`, `/?devconfirmphone` (`&steps`, `&typing`) | AI tools: the settings, and the cards for a text, for files and for the phone's screen |
| `/?airpair`, `/?phonewaiting` | Pairing without a cable, and something to unlock on the phone |
| `/live.html` (`?state=`, `?turned`) | The live phone's own window, with a made-up phone |
| `/?sharing`, `/?focus`, `/?whatsnew`, `/?quicktext`, `/?voice`, `/?backup` | Those features with made-up data |
| `/?heavy` | A long history: about 2,000 texts in 60 conversations, 500 notifications, 120 calls |

The phone's Drop page has its own: `npm run dev:tugboat`, then `http://localhost:1430/?mock` (`&busy`,
`&offline`, `&closed`, `&clip`, `&clipimage`).

## Adding a feature safely

1. **Decide in a pure module, do I/O at the edge.** Put the rule (when to retry, what to show,
   how to parse) in a function with plain inputs, test it, and call it from the actor, worker,
   command or component.
2. **Keep the actors single-owner.** Bluetooth LE state belongs to the BLE actor; MAP/PBAP state to
   the MAP worker. Other code sends them a command; don't add locks around link state.
3. **Time-limit every Windows call that can hang** (see `ble/winrt.rs`), and never block the actor
   or the async runtime: use helper threads or `spawn_blocking` for slow work.
4. **Mirror types** in `protocol.ts`, add a migration for schema changes, and emit an event only
   when something changed.
5. **Teach the dev mock** the new command or event so the UI can be built and reviewed without a
   phone, and add a URL scenario if it's a new state.
6. **Tell the truth in the UI.** If Pickup can't know something, it says so; no states that can't end.
7. **Keep the window idle.** Pickup sits open all day, so anything that ticks lives in the small
   component that shows it (`lib/useNow`, which also stops while Pickup is hidden), never in a store
   that big lists read. No transitions on width or height and no endless animations outside short,
   bounded states; long lists render a page at a time (`lib/useRevealMore`). Check with `/?heavy`.
8. **Say what you verified.** `npm run check` passing is not "works on an iPhone".

## Testing without hardware

- `npm run check` builds the Drop page and runs `vue-tsc`, Vitest, the scripts' tests, `cargo fmt --check`,
  clippy with `-D warnings` and `cargo test` for the workspace. `call-line/` is a workspace of its own:
  `cargo test --manifest-path call-line/Cargo.toml`.
- Rust tests cover the pure modules above (several hundred tests); `perf.rs` has manual timing
  tests run with `--ignored`.
- The browser preview covers UI states through the scenarios above.
- A test build with its own identifier (see DEVELOPERS.md) gets its own data, pipe and token, so it
  never touches your installed Pickup.

## Hardware facts worth knowing

- iOS shares its ~10 newest incoming texts over MAP at most (an iPhone on iOS 27 gave none after a reconnect, and refused the handles it gave before), never texts sent from the phone, and no
  attachments.
- After the iPhone restarts, nothing connects until it's unlocked once.
- The iPhone only shows Show Notifications / Sync Contacts for the PC after Pickup has asked for them.
  An empty phonebook (rather than a refusal) usually means Sync Contacts is off.
- A PC whose iPhone forgot it keeps stale bonds that make the phone connect and drop (about every
  2 s, with no stale-bond error); remove both Windows entries before re-pairing. Pickup spots this
  (`forgotten.rs`) and offers Pair again, which does exactly that. ATT refusals (0x05, 0x08, 0x0F)
  or access denied don't prove it: a healthy phone returns them with Share System Notifications off
  or after Don't Allow.
- After registering for notifications, an open MAP session's inbox listing can go stale if the MNS
  link dies; reopening the session fixes it.
- iOS sends nothing when Share System Notifications is turned off, so Pickup asks every 15 s (every
  2 s while the switches are on screen) with a Control Point request it refuses one way or the
  other. When the link drops under a GATT request, Windows fails it with "The operation was
  canceled by the user" (ERROR_CANCELLED): neither the user nor Pickup cancelled anything. Windows
  often closes Pickup's GATT objects for the phone just after, so Pickup checks again within seconds.
- Right after Pickup starts or the phone comes back, iOS can take a while to offer message access
  even with the notifications link up (76 s once). Pickup retries at 2, 4 and 8 s while that link is
  up, then backs off (30 s up to 5 minutes); the link coming up again starts it over.
