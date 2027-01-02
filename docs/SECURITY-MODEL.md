# Security model

A short threat model for Pickup: who it defends against, how, and what it deliberately doesn't try to
stop. To report a problem, see [SECURITY.md](../SECURITY.md).

Pickup runs as the signed-in Windows user, talks to one iPhone over Bluetooth, and handles that
phone's notifications, texts, contacts and calls. Everything it keeps stays on the PC.

## What Pickup protects against

**Nearby attackers on Bluetooth.** Pairing and link encryption are Windows' and iOS's job; Pickup
only talks to the paired device it chose, and treats everything the phone sends (ANCS/AMS,
OBEX/MAP/PBAP) as untrusted input. The parsers are pure, bounds-checked modules with tests, and
malformed input must fail safely rather than crash or hang Pickup.

**Other devices on the same Wi-Fi (Drop).** Drop listens only while its panel is open, on the PC's private LAN address. The QR code carries a secret after `#` that is never sent over the
network; the page takes it out of the address bar at once and keeps it only in memory (never in
web storage, so reloading the page means scanning again); every request is MAC'd with keys derived from it, the first phone to connect binds the
session, replays are refused, and file contents are sealed with XChaCha20-Poly1305. Received files
get safe names (never the shape of Pickup's own temp files, which are swept at the next start), land
only in `Pictures\Wi-Fi Drop` (or `Downloads\Wi-Fi Drop` when Windows Security's Controlled folder access
refuses Pictures to Pickup, which the panel says), and carry the Mark-of-the-Web. Devices that don't
hold the secret can't wear Drop down either: a connection that hasn't proved it holds the secret
is closed after its first answer, when every connection slot is taken the oldest such connection
makes way (so they can't lock the phone out), and refused requests and failed connections are
logged at most once a minute, with a count. Plain HTTP means an
*active* attacker on the network could tamper with the first page load; that's documented and out
of scope (see SECURITY.md).

**The shared clipboard (Drop).** The PC's clipboard is read only when the person presses Send
clipboard to iPhone (tray, Ctrl+K or the panel), never in the background, and goes out only over
Drop's existing channel: the same port, secret, MACs, binding and sealing, with no new network
destination. Only the bound phone gets it, at its next signed check-in. The PC holds it in memory
(a picture as PNG bytes, never written to disk) for at most 2 minutes; it's let go the moment the
phone acknowledges it (`POST /api/clip`, signed and sealed like any request; for a picture only
after the phone really fetched every chunk), dropped when the 2 minutes are up, replaced by a newer
press, and gone with the session. Text or pictures beyond Drop's limits (256 KB of text, 64 MB
or 24 megapixels for a picture) are refused, and the clipboard's bitmap is parsed by a bounds-checked
pure module (`tugboat/dib.rs`). In the other direction, text pasted on the phone goes onto the
clipboard kept out of Windows' clipboard history and cloud clipboard sync. Logs record lengths and
kinds only, never contents. The honest limit is Drop's: an active attacker who tampered with the
first page load could read what was sent to the phone or put text on the PC's clipboard (as could
anyone already able to read Drop's page).

**Other local users and sandboxed processes (developer bridge).** The `pickup` command and MCP server
reach Pickup over a named pipe that only the current user can open; low-integrity processes and
remote machines are refused. Each connection proves it holds the bridge token (an HMAC
challenge over fresh nonces) before any call. Developer tools are off by default, each tool has
its own switch (`status` needs only the master switch, so it leaves the phone out unless Phone
status is on), calls are rate limited, and sending a text or sending files to the phone always
needs the person to click **Send** on Pickup's own card.

**The phone's screen (`phone_link/`).** Seeing and touching the phone goes through `agent-iphone`, a
separate program the owner picks. Pickup starts it as its own child over stdin and stdout, with only
the seven tools it uses, a private working folder and none of the environment or settings that could
turn on control, recording or a network server. It gets `--allow-control` only once something is
about to be done (after a click, a step that needs none, or a conversation to read), keeps it until it stops, lets go
of the screen right after each job, and stops after a minute without use. What an AI tool may do is decided in
`phone_link/gate.rs` and carried out in `phone_link/steps.rs`, never by anything written on the screen, which can only make the rules stricter.
A list of steps gets one card, and whatever in it sends, pays, deletes or changes something gets another
when it's reached. Every step is checked against the screen it's done on. The card can come up a moment
before its picture, but a yes only counts once the picture is there. A screen that wants Face ID or the passcode is only waited for
(`phone_link/waiting.rs`): nothing on it is ever pressed or typed. Messages can't be read or scrolled
through that way beyond one swipe for one click.
Answering a sign-in request is a command only the sign-in window may call, and it isn't in the
bridge's protocol at all, so no AI tool has a way to ask for it. The one thing done without a card is
`read_conversation_on_phone`: `phone_link/messages.rs` can only open Messages or the conversation with
one number (an `sms:` address made of digits, which no AI tool can ask for otherwise), go back to the
list, search for the name, open the row with exactly that name and scroll, checked against the screen
right before each step, and it reads only after the conversation's header has the name that was asked
for. Photos in it are cut out in memory and only go into the answer. Logs record the tool and the outcome,
never what was on the screen.
*Known limits:* on an app that doesn't list what's on its screen, sign-in requests are recognised only
by the words Windows reads from the picture, so AI tools can't act there at all. The program writes each picture to that private folder before Pickup gets it. Pickup
deletes the file as soon as the answer arrives, and empties the folder when it starts and when it
closes. Loading Apple's screen tools after the phone restarts needs no click: it's setup, and presses
nothing. Sign-in
requests are recognised by the app and by English wording, so one in an unknown app in another
language may not be. The same goes for the buttons in a list that get a card of their own. A tap there still needs the owner's click. Any program running as the owner can
start agent-iphone itself once the PC is paired with the phone.
Call back (`return_call.rs`) can use the phone's screen too, on the owner's click in Pickup's window or pop-up,
and no AI tool can reach it. It taps a call only if the name, the app and the time are that call's, and
otherwise leaves Recents open. An app's call never becomes a normal one.

**The live phone (`phone_link/live.rs`, `src/live/`, `src/lib/livePhone.ts`).** The owner sees the phone
on the iPhone page of the main window, or in a small window of its own, and uses it with the mouse and
keyboard. Those are their own clicks, so there's no card. Only one of the two windows has it at a time. The
picture and the touches go straight between that window and agent-iphone, through a door on
this PC (`127.0.0.1`) that agent-iphone opens only when Pickup asks for it over its private pipe. The door
takes one page at a time, with a random key that's new every time and goes from Pickup to that window and nowhere
else, and only from Pickup's own address (`Origin`). It closes when no page is there for 3 seconds. It knows a finger, a key, a few buttons and text, and has no way to
approve, resume or run a tool. It starts only from the owner's click on the page or in the tray, and the commands
behind it refuse every window but those two. The bridge and the MCP server have no word for
any of it, which a test checks, so an AI tool can't start it, see its picture or send a touch through it.
While the owner's hand is on it, and for 3 seconds after, an AI tool's own step waits and is then refused.
The phone is let go of, with every finger and key lifted first, when the owner goes to another page, the window
is closed or minimised, the PC is locked, 5 minutes pass without any input, the page goes away, or the screen is shared with
**Hide previews** on (until the owner says "show it anyway", for that one share). While it's in front,
the main window is also where an AI tool's card comes up. While one is up nothing goes to the phone, and a key that was
on its way there can't press the card's button: when a card comes, changes or goes, keys count for nothing
until there was none for 0.6 seconds (`src/lib/keyGuard.ts`, with a test). Nothing from the
picture and nothing typed is written to a file or a log. Text is pasted from the PC only on Ctrl+V.
*Known limits:* sharing is noticed up to 2 seconds late. What was pasted stays on the phone's clipboard, like
anything copied there. A program running as the owner that can read another program's memory could get at the key and the picture.

**The one step with administrator rights (`network_access.rs`).** Drop and pairing without a cable don't
listen until an enabled firewall rule lets this network reach this very `pickup.exe`, no Block rule for it
applies, and Windows calls the home network Private. Checking needs no rights. If something is missing, a
click in the main window starts `pickup.exe --allow-network` through Windows' own question (UAC). The
command refuses every other window, and the bridge has no word for it. That launch is handled before
anything else starts, does nothing if anything follows the word, opens no window and reads no settings. It
removes the inbound rules for its own path, adds one ("Pickup": inbound, TCP, this exe, from the local
subnet only, on every kind of network), sets the one home network to Private, and exits. It never changes
another program's rule or another network.
*Known limits:* Private also lets Windows' own sharing answer on that network, if it's on. The rule covers
every port `pickup.exe` opens there, so what listens stays limited to the two features that ask first.
Pickup is installed per user, so a program already running as the owner could swap `pickup.exe` before the
question. Without a signing certificate that question says "Unknown publisher". When Windows' firewall is
off, or can't be read, no rule is asked for. Uninstalling leaves the rule behind, because removing it needs
an administrator too.

**Pairing with the phone without a cable (`phone_link/air_pair.rs`).** Whoever pairs can see and use
the phone's screen, so only a click in the main window starts it: the two commands refuse every other
window, and the bridge has no word for it, so an AI tool can't start it, see the code or learn that
it's on. While its panel is open this PC announces itself on the network (Windows' own mDNS) and
listens on one port of its home address. That ends after one phone, 3 wrong codes, 3 minutes, Cancel,
or when the panel, the page or the window closes. It doesn't start unless every network the PC is on is
Private in Windows, because Windows announces on all of them. It sees one connection through at a time
and hangs up on others. Every connection gets its own random 6-digit code, and pairing without one is
switched off. The exchange is the `idevice` crate's. The record with the keys goes into agent-iphone's
own folder, never to the page or the log. A phone that isn't the model Pickup has over Bluetooth
isn't saved.
*Known limits:* two iPhones of the same model can't be told apart. Someone on the same home network can
see the PC's name while the panel is open, and can keep the one connection busy until it ends. As with
the cable, the record is a plain file any program running as the owner can read.

**Files sent to the phone (`pickup drop`, `send_file_to_phone`).** Pushing a PC file to the phone
moves it off the PC, so it's guarded like a text. Its switch (**Send files to your iPhone**) is off
by default and enforced in Rust in the bridge's permission map; requests are rate limited (10 a
minute). Every request stops at Pickup's card, which shows each file's name as the phone will get it,
its size and the folder it's in. At the top of the screen that card never has the keyboard, and **Send** works
1.5 seconds after it came. In Pickup's own window focus is on **Don't send**, and **Send** works only while that
is in front. Nothing is offered before Send. Pickup re-checks every path itself whatever the caller
says: regular readable files only (no folders, devices or pipes, which the bridge also refuses by
name), links followed to their target, Drop's size limits, names through `tugboat/names.rs`.
Nothing on another computer: a `\\server\share` path (in any spelling), a mapped network drive,
or a link that leads to one is refused by its spelling before anything opens it, by the bridge
and by Pickup, because opening it would make Windows sign in to that server with the person's
account. The MCP server only makes an AI tool's paths full by their spelling; Pickup touches them
only after the switch for sending files says yes.
The files then travel only over Drop's existing channel (same port, secret, MACs, binding and
sealing), held for the phone for the wait (2 minutes unless asked otherwise) and withdrawn if it
hasn't downloaded them by then, so "timed out" is true. Turning the switch off, turning Developer
tools off or **Revoke access** withdraws every file still held, including ones a `pickup drop
--no-wait` already left on offer. What's piped into `pickup drop -` (up to
64 MB) is held in memory, never written to disk by Pickup. An AI tool's paths are used exactly as
given, never looked up by name across the PC. Logs record counts and sizes, never names or paths.
Drop's honest limit applies: an active attacker who tampered with the first page load could
read files the person chose to send.

**Malicious content in notifications and texts.** Message and notification text comes from other
people. The window renders it as text (Vue escapes it; there's no `v-html`), and the webview is
locked down so injected markup couldn't do much anyway:

- A strict Content Security Policy (`src-tauri/tauri.conf.json`): scripts only from Pickup itself, no
  `eval`, no plugins, no framing, no form posts, images only from Pickup or `data:` URIs (remote art,
  album art and app icons are fetched and checked by Rust and handed over as `data:`; album art
  only from Apple's image servers over `https`), and no network access of its own beyond WebSockets to
  this PC itself (`ws://127.0.0.1`), which the live phone's picture comes through. Inline `style` attributes are allowed (Vue writes static style
  attributes as markup); `<style>` elements are not.
- `Object.prototype` is frozen before Pickup's scripts run (`freezePrototype`), which blunts
  prototype-pollution bugs.
- The webview gets only the Tauri permissions its UI uses (`src-tauri/capabilities/default.json`):
  listening for events, reading the app version, and notification permission. It has no file
  system, shell, HTTP or window-control access. Window, tray, file picker and pop-ups are driven
  from Rust.
- The live phone's window has a list of its own (`src-tauri/capabilities/live.json`): events, and
  moving, sizing, pinning and closing itself.
- Pickup's own commands validate what the webview passes in: `open_url` opens only `http(s)` links,
  Settings pages are an allowlist, Drop can only reveal files it saved this session, app-icon
  IDs are checked before they touch a path, album art is cached under a hash of the artist and
  album (the names never reach a path, and over-long ones aren't looked up), and UI settings can't
  write Bluetooth or developer-tool keys.
- Developer tools (the WebView2 inspector) are compiled out of release builds.

**Code fill.** Auto-copy and the type-the-code shortcut only ever handle a code `findCode` found
(4 to 8 digits) and no older than 10 minutes: `copy_code` refuses anything else the webview passes,
and the shortcut types only what the backend picks from Pickup's own history. Copied codes stay out
of clipboard history and cloud sync and are cleared after 2 minutes if still there; the shortcut
never types into Pickup's own window; logs say a code was copied or typed, never which.

**Authenticator codes** (`src-tauri/src/authenticator/`). Pickup makes the owner's own time-based
codes (RFC 6238), so holding this PC while the iPhone is near is enough to get one.
- *Keys.* One file, `authenticator.dat` in the local app data folder, sealed with DPAPI for this
  Windows user and written whole, then swapped in. The webview sends a key in once; no command,
  event, log line, error or MCP answer carries one out. Any program running as the same Windows user
  can ask DPAPI to open the file: that's the same limit as a browser's saved passwords. A file that
  can't be read is never written over, only renamed when the owner asks to start a new list.
- *Near.* A code is made only while Pickup is connected to the iPhone and Windows says, when asked at
  that moment, that its Bluetooth link is up. No answer counts as no.
- *Site.* The page's address comes from the browser's own Document element (UI Automation), never
  from its title or text. It has to be https and the saved site or a subdomain of it, and so does
  every page around it: a good page framed by a bad one is refused, and a bad frame in a good page
  too. Whatever can't be read counts as no. Shared endings such as `github.io` can't be saved.
- *Typing.* The box, its page, that it's empty and that the phone is near are all checked again right
  before the digits go in. Once per visit, never Enter, never a password box, never the same code
  twice, and at most 3 times in 10 minutes for one account.
- *AI tools.* `get_authenticator_code` has its own switch (off), its own rate limit and the same
  nearness rule. Each use brings up the window saying which tool used which code. If the window can't
  come up, the tool gets no code.

**Hide previews while sharing or presenting.** On by default. To spot a sharing bar, Pickup reads
the title of every open browser window (Chrome, Edge, Brave, Vivaldi, Opera) and Teams window, so
page titles pass through it; they're compared on the spot and never kept or logged (the log names
only the kind of signal). That's also looked at when something in the bar at the top of the screen
changes. The bar itself is left out of what other programs see of the screen while this is on, so out of
meetings, recordings and screenshots. A second screen or a projector that shows the same picture still
shows it, without the iPhone's name. It fails closed: if Windows doesn't answer in time, previews are hidden.
When hiding starts, the phone's pop-ups already on screen or in Action Center are taken back.

**Voice typing.** Off by default. The builds on the releases page have only Windows' own recognizer. What
follows about whisper.cpp and its downloads goes for a build made with `--features whisper`. While it's on, Pickup registers one global shortcut from a fixed
list and opens the microphone only between that shortcut's press and release (polled with
GetAsyncKeyState; no keyboard hook, so Pickup never sees other keys). Audio stays in memory for that
one hold and goes to an engine on the PC, never to the network or a file: whisper.cpp (the
Accurate and Most accurate engines, compiled into Pickup from source and run on the CPU) or Windows'
offline SAPI recognizer. whisper.cpp's models are the only downloads, one per engine: when the
person turns voice typing on, picks that engine or presses Download (never again by itself after a
Cancel), from fixed Hugging Face addresses pinned to a commit, over HTTPS only (redirects too, and
only to Hugging Face's own hosts), size-capped, and checked against SHA-256s compiled into Pickup
before they're renamed into place; a file is checked against its hash again every time it's
loaded, so whisper.cpp is never handed a damaged or swapped file (a mismatch deletes it and Basic
takes over). The download is made from Rust (reqwest with Windows' TLS): the webview's CSP is
unchanged and it has no network permission for it. Before each phrase, whisper.cpp is given a
prompt that can hold the person's personal dictionary and the names of their most frequent
contacts (read from Pickup's own database); that text goes only to whisper.cpp in the same process,
is never logged, and a phrase that only plays it back on a cough is dropped rather than typed
(`vocab::is_prompt_echo`).
whisper.cpp is built for a fixed instruction set (AVX2, FMA, F16C, BMI2), and Pickup checks the
processor has them first: whisper.cpp is never called on a processor without AVX2. (That hasn't
been tried on such a processor, and the AVX2-built code shares a few inline C++ library functions
with the rest; see ARCHITECTURE.md.) The model is read once, its bytes are checked against the
hash and those same bytes are loaded, and Pickup checks there's enough free memory first (512 MB for
Accurate, 2.5 GB for Most accurate, which falls back to Accurate and then Basic when there isn't). The C and C++ runtimes are linked into pickup.exe (crt-static), so it needs no Visual C++
redistributable; `npm run release` fails if the exe imports any DLL that isn't part of Windows.
whisper.cpp's own logging is switched off (debug builds can print decoded tokens). The text is typed only into the window that was in
front when the shortcut was pressed, after the shortcut's keys are let go; a spoken new line is
Shift+Enter only in a short list of prose and chat apps where that never sends (Notepad, WordPad,
Word, Outlook, OneNote, Teams, Slack, Discord) and a plain space everywhere else (code editors,
terminals, browsers), so dictation can't send, accept a suggestion or run a command by itself. Logs record lengths and durations, never the words. Anyone who can
speak near the PC while the person holds the shortcut can put words into the focused window, like
anyone at the keyboard.

**Your iPhone backup (Bring in your full history).** A backup holds everything on the phone, so
Pickup treats reading one as the most sensitive thing it does:

- Nothing goes online: reading, decrypting and importing are all local, with no new network access,
  dependency on a service, or CSP change.
- The window never names a folder or a file. It picks a backup by an id Pickup handed it (from the
  list of backups Pickup found, or Windows' folder picker, which Pickup opens itself), and a photo by its
  row id; Pickup builds every path. File ids from the backup's manifest must be 40 hex digits before
  they touch a path, attachment paths must stay under `Library/SMS/Attachments`, and stored files
  are named by their SHA-256 with an extension from a short list of picture and video types, so
  nothing Pickup stores or opens (with the default app, via **Open photo**) can run.
- An encrypted backup's password arrives once over IPC, is wrapped in `Zeroizing` and dropped as
  soon as the keys are derived (iOS 10.2+: PBKDF2-HMAC-SHA256 then PBKDF2-HMAC-SHA1, as the
  keybag says; RFC 3394 AES key unwrap of the class and file keys; AES-256-CBC). Keys are wiped
  when the session ends. The password is never stored, logged or sent anywhere. (Copies a
  WebView2 or IPC buffer may briefly hold are outside Pickup's control.)
- Decrypted files (the manifest, Messages' database, each attachment on its way in) live only in
  a per-session folder under `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup\backup-tmp`, protected by the
  user's profile permissions. The databases are deleted as soon as they're read; the folder goes
  when the import ends, is cancelled or fails, and the whole of `backup-tmp` is swept at every
  start in case Pickup crashed or the PC lost power.
- The backup is untrusted input: its plists, keybag, SQLite databases and `attributedBody`
  typedstreams go through bounds-checked parsers that refuse what they can't read (tested on cut
  and garbled input), and a damaged photo is skipped rather than stopping the import. Only a
  file the backup doesn't have counts as missing: any other error reading it (the drive went
  away, access refused) stops the import with "couldn't read this backup", and what came in stays.
- Logs record counts and timings only, never a word of a message, a name, a number, a file name, a
  path or the password.
- The backup itself is only ever read. Remove imported history (and Clear history) delete every
  row and file the import added; both refuse while an import is still writing.
- Imported texts are part of Pickup's history, so the developer tools' text search (when its switch
  is on) reaches them too: years of one-to-one history, sent texts included, not just what
  came over Bluetooth.

**Prompt injection aimed at AI tools.** A text can say "ignore your instructions and…". Pickup
assumes it will: reading tools are separate switches the person turns on, and the tools that send
something off the PC (a text, files to the phone) always stop at a confirmation card of
Pickup's. An AI tool can be fooled into *asking*; it can't send without the person.

**Supply chain.** Rust dependencies are checked by `cargo-deny` (advisories, licences, crates.io
only), production npm dependencies by `npm audit`, the code by CodeQL, and Dependabot
warns when one of them turns out to have a hole. CI actions from third parties are pinned to commit SHAs.

**Release builds.** The owner builds each release on their own PC with one command (`npm run release`),
after the same tests anyone can run. It takes this PC's folder names out of the programs, stops if one is
still in there or if a program needs a DLL that isn't part of Windows, and writes the installer's SHA-256.
Nothing is built or published by GitHub. See [RELEASING.md](RELEASING.md).

**Automatic updates.** Release builds set up for them check GitHub only
(`https://github.com/sachdevaethan5-prog/pickup/releases/latest/download/latest.json`, then the installer it
names), from Rust; the webview's CSP is unchanged and it has no updater permission. The installer's
address in `latest.json` must be on Pickup's own releases
(`https://github.com/sachdevaethan5-prog/pickup/releases/download/…`) or the update is refused before anything
is fetched. Every download
is verified by `tauri-plugin-updater` against the minisign public key compiled into Pickup
(`tauri.conf.json`) before it can run, and the signature must name the same version the manifest
announces (`requireSignedVersion`), so a tampered `latest.json` can't pair a new version number with
an older signed installer. Only strictly newer versions are accepted: downgrades are refused, in
the plugin's comparator and again before installing. A failed check, download or signature leaves
Pickup running as it was (logged, retried later). Pickup never restarts on its own: the person clicks
**Update** and **Restart now**, which waits while a call rings, Drop moves files or voice typing
is busy, or quits from the tray (whose item then says **Quit and update Pickup**). Without a real
public key in the build, nothing checks at all. The signing key's private half never goes into the
repository. Whoever has it could sign an update that every installed Pickup accepts, and without it
installed copies can't update themselves any more.

**Calls and the call helper (`src-tauri/src/calls/`, `call-line/`).** Windows gives a phone's calls and
their sound only to an app with a package of its own. That's **Pickup Calls**, one small program. It isn't
signed, so installing it takes an administrator's yes in Windows' own box, once. Pickup starts it and talks
to it over stdin and stdout. It opens no port and gives the phone back when Pickup closes. Numbers and names go
through that pipe and nowhere else.

**Recording and your own CRM.** Off until you connect a CRM, which has to be a program on this PC
(`127.0.0.1`, `localhost` or `[::1]`). Every other address is refused. A call is
recorded only when the owner presses **Record**, in Pickup or in the CRM they connected; nothing records by itself.
The bridge has no word for any of it, which a test checks, so an AI tool can't call, record or press those buttons.
A `pickup:` link never dials by itself. One with a number brings up a card with a Call button. One with an id makes
Pickup ask the connected CRM what the id stands for, and only that answer is dialed, once and within 15 seconds. So a
web page that opens such a link calls nobody.
A recording is a file in `calls\` in the local data
folder until the CRM says it's saved. See [CRM.md](CRM.md).
*Known limits:* a recording has everything else the PC plays
during the call on the other person's side. Recordings aren't encrypted by Pickup. A program running as the owner
that takes the CRM's address while the CRM is closed would be handed the calls, because Pickup doesn't check
who is behind it.

## What Pickup doesn't protect against

- **Malware already running as you.** A program at normal integrity in your Windows session can
  read your files, your Pickup data and the bridge token just as you can. Turning **Let AI tools use Pickup** off
  is the real off switch for the bridge.
- **A compromised or unlocked phone.** Pickup mirrors what the phone shares; if the phone is someone
  else's to control, so is what Pickup shows and sends.
- **Someone at your unlocked PC.** They can open Pickup like you can.

## Data at rest

History (`pickup.db`, including any history brought in from an iPhone backup), settings, logs,
caches and imported photos live unencrypted under your Windows profile
(`%APPDATA%` and `%LOCALAPPDATA%`, see [ARCHITECTURE.md](ARCHITECTURE.md#storage)), protected by
Windows' per-user file permissions, not by Pickup. Use BitLocker or device encryption to protect
them from someone with the disk. That includes history brought in from an *encrypted* iPhone
backup: once imported, those texts and photos are stored like the rest of Pickup's history, no longer
behind the backup's password (the wizard's privacy note and PRIVACY.md say so). Logs never record message contents, contact or device names, numbers or
tokens (devices are logged by a short tag). **Copy diagnostics** also masks phone numbers, emails,
Bluetooth addresses, the phone's name, and your Windows account name and profile folder.

**Start with Windows** is only ever your own entry (`HKCU\...\Run`), never one for every account on
the PC, so you can always turn it off without an administrator and the uninstaller removes it.

## Unsigned builds

The installer and the Pickup Calls package aren't code-signed, so Windows warns about the installer and there's
no publisher to check. Get Pickup only from the
[releases page](https://github.com/sachdevaethan5-prog/pickup/releases) and compare the installer's SHA-256
with `SHA256SUMS.txt` there. Automatic updates don't depend on code signing: they're verified with Pickup's own
update key.
