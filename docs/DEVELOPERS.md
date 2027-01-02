# AI tools and the `pickup` command

Pickup can hand your iPhone to the tools you code in: the newest sign-in code, a search of your texts
and notifications, CI and deploy notifications, a phone screenshot sent with Drop, what's playing, and
(only with a click from you) a text or files sent to the phone. It works through **`pickup mcp`**, an
MCP server for AI tools, and the **`pickup`** command for your terminal. Both are one small program that
comes with Pickup: `bin\pickup.exe` in its install folder.

Everything is **off** until you turn on **Settings > AI tools > Let AI tools use Pickup**.

## Find your install path

Settings > AI tools shows the full path to `pickup.exe` under **The Pickup command**, with a
**Copy path** button, and fills it into every setup snippet below. Pickup installs per user, so the
path is normally:

```text
%LOCALAPPDATA%\Pickup\bin\pickup.exe    (C:\Users\<you>\AppData\Local\Pickup\bin\pickup.exe)
```

If you chose another folder in the installer, use that folder's `bin\pickup.exe`. Don't point AI tools
at the `pickup.exe` one folder up: that's the app with the window, not the command.

## Set up an AI tool

Settings > AI tools has these with your real path filled in and a Copy button. Turn on
**Let AI tools use Pickup** first, then restart the AI tool after adding Pickup.

**Claude Code**, in a terminal:

```bash
claude mcp add --scope user pickup -- "C:\Users\<you>\AppData\Local\Pickup\bin\pickup.exe" mcp
```

**Codex**, in `~/.codex/config.toml`:

```toml
[mcp_servers.pickup]
command = 'C:\Users\<you>\AppData\Local\Pickup\bin\pickup.exe'
args = ["mcp"]
```

**Cursor**, in `~/.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "pickup": { "command": "C:\\Users\\<you>\\AppData\\Local\\Pickup\\bin\\pickup.exe", "args": ["mcp"] }
  }
}
```

**VS Code**, in `mcp.json` (Command Palette > *MCP: Open User Configuration*):

```json
{
  "servers": {
    "pickup": { "type": "stdio", "command": "C:\\Users\\<you>\\AppData\\Local\\Pickup\\bin\\pickup.exe", "args": ["mcp"] }
  }
}
```

**ChatGPT desktop: not supported yet.** It only connects to MCP servers on the internet (remote
connectors), not local stdio ones like Pickup's, so it can't start `pickup mcp`.

## Tools and switches

Once **Let AI tools use Pickup** is on, each switch below starts in its default; change any of them
in Settings > AI tools. The same switches apply to the `pickup` command.

| Tool | What it does | Switch (default) |
|---|---|---|
| `get_latest_code` | Newest verification code from the last 10 minutes, with sender, app and age | Verification codes (**off**: a code is a key to an account, so it's opt-in. While it's off the other tools say `[code hidden]` where a text, a notification or the screen has one) |
| `get_authenticator_code` | The current code for one of your authenticator accounts (`account`: its site or name), with the seconds left, only while your iPhone is near. Leave `account` out for the names and sites. Pickup shows which tool used which code. At most 10 a minute. No tool can see a key, or add, change or remove an account | Authenticator codes (**off**) |
| `list_contacts` | The names in the phone's contacts, people texted lately first (`limit`). Never their numbers | Read texts and notifications (on) |
| `search_messages` | Search texts and notifications (`query`, `limit` ≤ 50, `since`) | Read texts and notifications (on) |
| `list_conversations` | Who you have texts with, people and groups, latest first, with the last text of each (`limit` ≤ 50, `since`) | Read texts and notifications (on) |
| `read_conversation` | The texts with one person or in one group, oldest first (`with` a name or number, `limit` ≤ 500, default 100, `since`), and `stopped_at` (below). Texts you typed on the phone itself are only there after a backup import | Read texts and notifications (on) |
| `read_conversation_on_phone` | The same from Messages on the iPhone itself, with both sides (`limit` ≤ 300, which is the default), what each reply answers (`reply_to`), voice messages with their transcript, and up to 10 photos (`photos`, default true). It opens the conversation there and scrolls, so it's marked as read | See your phone's screen (on, once the phone screen is set up) and Read texts and notifications (on) |
| `recent_dev_notifications` | Notifications from GitHub (incl. Actions), Slack, Linear, Jira, Sentry, PagerDuty, Vercel, Netlify (`since`, default 24 h) | Developer notifications (on) |
| `list_drop_files` | Files received with Drop (`Pictures\Wi-Fi Drop`, or `Downloads\Wi-Fi Drop` while Windows Security refuses Pictures), newest first | Files from Wi-Fi Drop (on) |
| `get_drop_file` | One of those by name; PNG/JPEG/GIF/WebP up to 3.5 MB come back as an image | Files from Wi-Fi Drop (on) |
| `phone_status` | Connected or not, model, battery, now playing | Phone status (on) |
| `media_control` | `play`, `pause`, `toggle`, `next`, `previous` | Music controls (**off**) |
| `send_text` | Asks to text `to` (contact name or number, not a group) `message`: Pickup shows a card, and it's sent only if you click **Send** within 2 minutes. Returns `sent`, `declined`, `timed_out`, `cancelled` or `failed` | Send texts (**off**) |
| `send_file_to_phone` | Asks to send `paths` (full, or relative to the AI tool's folder) to the iPhone with Drop: Pickup shows a card, and on **Send** waits up to 2 minutes for the phone to download them. Returns `Delivered`, `Declined`, `Not confirmed`, `Waiting for the phone timed out` or `Cancelled` | Send files to your iPhone (**off**; also `pickup drop`) |
| `phone_screen` | The app in front on the iPhone and a numbered list of what's on its screen. A picture too with `picture`, or when the app gives no list. Marked as untrusted content from the phone. The phone has to be unlocked | See your phone's screen (on, once the phone screen is set up) |
| `phone_apps` | The apps on the iPhone, with their names and ids (`query`) | See your phone's screen (on, once the phone screen is set up) |
| `phone_act` | One thing on the iPhone, or up to 10 as `steps`: `tap` something by its exact `label` or by `screen` and `item`, `type` one line into the field with the cursor, `swipe`, `home`, `open_app` by exact name or id, `scroll_to` a `label` further down, or `read` what's there and further down into one list (`screens` ≤ 30, default 5). Taps and typing wait for your click (below). Returns `done`, `declined`, `timed_out`, `cancelled` or `stopped`, what became of each step, and the new screen as `phone_screen` gives it (`picture` for a picture of it), while the switch for that is on | Use your phone (**off**) |

`since` takes `30m`, `2h`, `1d`, `1 week` or an ISO time/date (UTC unless it has an offset).
Times come back as UTC ISO 8601. The developer-app list lives in one place:
`src-tauri/src/devtools/dev_apps.rs`.

Both conversation tools go back to `since`. Without it they give only the current conversation: they
stop at the newest 24 hours in which nobody wrote, and leave out everything before that. `stopped_at`
says why they stopped: `since`, `silence (3 days)`, `limit` or `start`. The rule is one function,
`src-tauri/src/devtools/stretch.rs`.

## The confirmation card

A text from an AI tool or `pickup text`, and files from `send_file_to_phone` or `pickup drop`, are only
ever sent from Pickup's own card:

- For a text it says "*<tool>* wants to text *<name>*", with the number and the exact message.
  An AI tool is named the way it introduces itself over MCP, tidied (`claude-code` → "Claude
  Code (an AI tool)", `cursor-vscode` → "Cursor (an AI tool)"). If it gives no name, or only its
  SDK's (`mcp`), Pickup names the app that started `pickup mcp` when it's one it knows (Cursor, VS Code,
  Windsurf, Claude, …), looked up from Windows' process list, never from anything the tool says;
  otherwise it's "An AI tool". Any program could claim any name, so an AI tool's name always
  comes with "(an AI tool)".
- For files it asks "Send report.pdf (2.1 MB) to your iPhone?" (or "Send 3 files (…)"), lists each
  file with its size and the folder it's in (so you can see it's *that* `notes.txt`, or that it's
  in `.ssh`), and says who's asking. Names are shown the way the phone will get them.
- Nothing is sent unless you click **Send** within **2 minutes**. After that the card closes and
  the tool is told `timed_out`; a click after the 2 minutes never sends.
- The card comes down at the top of the screen, where calls and texts do, over whatever you're in. It never
  takes the keyboard, so only a click answers it. While Pickup's own window is in front the card is in there:
  focus starts on **Don't send**, and **Esc** means Don't send, so a stray Enter can't send.
- **Send** stays disabled for 1.5 s after the card appears, and again when something above it comes or goes, so a
  click meant for something else can't land on it. In Pickup's own window it's also off whenever that isn't in front.
- While your screen is shared, the card at the top says only that a tool is asking, until you uncover it.
- One card at a time, and an answer only counts for the card it was given on.
- A message longer than the box says so, so you can scroll through all of it before you send.
- The **Send texts** (or **Send files to your iPhone**) switch must be on; with it off the tool is
  told so and no card appears. Turning a switch off closes its card as not sent.
- At most 5 texts per 10 minutes, and 10 file requests a minute.

## The phone's screen

`phone_screen` and `phone_act` need the one-time setup in Settings > AI tools > Phone screen.
It uses [agent-iphone](https://github.com/sachdevaethan5-prog/agent-iphone), a separate AGPL program you download yourself. Pickup
starts it privately and never bundles it. When the phone's Wi-Fi address changes, Pickup looks it up
again. When the phone restarts, Pickup loads Apple's screen tools again from the folder in that section.
Pairing (**Pair without a cable**, or `agent-iphone connect pair` with the cable in) is only for the
owner, in that section. No tool can start it or tell that it's going on.

- No click: `home`, `swipe` up or down, and `open_app`. In or into Settings, App Store, Wallet, Mail,
  Messages, Phone, a password manager or an app that handles money, those ask too. So does an app Pickup can't identify.
- Everything else shows Pickup's card first: the phone's screen, the spot marked, and one sentence of
  what will happen. The same rules as for a text apply (1.5 s, 2 minutes, one card).
  The card comes up first and its picture about two seconds later. **Do it** stays off until 1.5 s after that,
  and Pickup takes no yes before the picture is there. Without a picture the card goes and nothing is done.
- Several steps with any of those among them show one card before anything is touched, with every step
  and the exact text that will be typed. That click covers these steps once and nothing else.
- Inside a list some steps still have their own card, with the picture, when they're reached: a button
  or link whose words send, pay, buy, delete, call, confirm or change something, one with no clear
  words, a switch, a slider, a password field, a sideways swipe, and everything in the apps above.
  The words are English ones (`gate.rs`), so in another language the list's own card is what tells.
- With **Tap and type without asking** on (`phone_no_ask`, off by default) there's no card for a list, and the apps
  above are like any other. The steps with a card of their own inside a list keep it, also when they come
  alone. Turning it off stops what is running.
- A list ends at the first step that doesn't fit: nothing on the screen has that label, more than one
  thing has, another app is in front, or a sign-in request came up. Nothing is guessed, and the answer says which
  steps were done, where it stopped and what wasn't done. A step the phone didn't confirm is
  `may_have_happened`.
- Right before each touch, Pickup looks at the phone again, asks the switches again, and does nothing if
  the marked thing moved or changed. That look is also the look after the step before it, so three
  steps take three looks, one for the card and one for the answer.
- `read` joins the screens the way the chat reader below does, and `stopped_at` says `end`, `screens`,
  `length` (30,000 characters) or what went wrong. It needs See your phone's screen too. Texts in Messages aren't
  read or scrolled through this way, only with `read_conversation_on_phone`.
- While the phone shows a sign-in request, every action is refused, with or without a click. There is
  no tool for answering one. The owner does that in Pickup's sign-in window.
- Some apps, Duo Mobile among them, don't say what's on their screen. `phone_screen` then gives the
  words Windows' own text recognition finds in the picture, on this PC. Every action there is refused.
- While Verification codes is off, one-time codes are taken out of both the list and the picture, and
  out of what the reader below gives, photos included. Any number of 6 to 8 digits on its own counts,
  and so does one of 4 to 8 written in pieces on one line.
  A picture that can't be checked (no text recognition in Windows) is left out, and the answer says so.
- An app can want Face ID before it opens (**Require Face ID** on the iPhone), and the phone can be locked
  as a whole. Then the notch says "Look at your iPhone to open Messages" or "Unlock your iPhone", and
  Pickup waits up to 30 seconds, looks again every moment, and goes on by itself (`waiting.rs`). After 6
  seconds on the button that tries again it says "Tap Try Face ID on your iPhone". While Pickup's window
  is not in front, a silent pop-up at the top of the screen says the same, also during Do not disturb and quiet
  hours, and goes when the waiting is over. It never
  touches or types anything there. If nobody comes, the answer says which app is locked and how to turn that
  off: hold its icon and choose **Don't Require Face ID**. The same goes for the reader below and for the
  owner's own Approve and Deny. The waiting isn't counted as reading time.
- While the owner is answering a sign-in, none of the phone screen's tools look or act.
- Pickup lets go of the screen right after each job, so the phone's sign that it's being shared goes
  and it can lock by itself again. Only the connection stays, for 10 minutes, so the next question
  doesn't wait for a new one. After 10 seconds without an answer the phone gets 3 seconds to show
  that it's still there, and then Pickup connects again. A list of the screen or of the apps that takes
  longer than 5 seconds counts as a lost connection too, and is asked for once more over a new one.

`read_conversation_on_phone` needs no click, because asking for the conversation is the OK. In return
it can only open Messages or the conversation with a number Pickup has for that person (`sms:` and
the digits, never any words), go back to the list, type the name into the list's search field, open
the row with that name and scroll (`src-tauri/src/phone_link/messages.rs`). Before it reads, it
makes sure whose conversation it is: the header or a text on the screen has the whole name and nobody
else in the contacts could, or it came from the list, by the row with exactly that name or by the
number. A first name alone is never enough. With two rows of that name, or only one like it, it names
them instead. A name with several numbers always goes by the list and the number.

It leaves whatever app is in front for Messages, but touches nothing during a call or while a sign-in request, an authenticator app, a question or a picture-only
screen that may be about signing in is showing. Messages gives
a time only above a group of texts, so a text without its own has the group's.

A text's own time is only a time of day ("1:41 AM"). Which day that is comes from the date above it,
or from a text that Pickup received too: the same words at the same minute. With neither on the
screen it scrolls up until there is one, because it never guesses a day.

`stopped_at` can also be `unclear times` (no time anywhere, so only two screens are handed over), `out
of time` (4 minutes), `lost its place`, or `stopped early` with the reason. Each says that older texts
are missing, and the ones read before that are still there. Pickup keeps nothing: no pictures, no
texts, and only how long it took in the log: in all, and how much of that was starting the engine,
looks, touches, pictures, Pickup's own pauses and waiting for the owner. `phone_screen` and `phone_act`
write the same line. Photos are cut out of a picture of the screen, in memory,
at most 1000 pixels on the long side. An AI tool can keep its own copy: Claude Code saves pictures it
gets in its `tool-results` folder. It also cuts an answer with pictures at 25,000 tokens, so a long
conversation leaves room for fewer (`photos_left_out`). The reader knows Messages by its English labels.

The engine is started with `AGENT_IPHONE_QUICK_AX=1`. One that knows it answers a look right after a
drag in a fraction of a second; others ignore it. Of the engine's other settings in Pickup's own
environment only `AGENT_IPHONE_TIMING_FILE` is passed on: a file it writes its times to, numbers only.

The reader scrolls with the engine's `scroll_page`, which touches nothing. Its answer has the new screen,
so that's the next look, and how far the texts moved, which says exactly what two screens have in common.
It takes a drag instead to put the keyboard away, when a page moved nothing, after a page that skipped
something, and with an engine or an app that can't do pages. A page can still glide when its answer
comes, so before a picture for a photo it looks again until the texts stand still. The debug log has a
line for each step with how long its look, picture and page or drag took, and only numbers.

A debug build started with `PICKUP_PHONE_MOCK=1` uses agent-iphone's made-up phone. The end-to-end
test needs `AGENT_IPHONE_EXE` set to `agent-iphone-mcp.exe`, and skips itself without it.

## The `pickup` command

```text
pickup code [--copy]          the newest code on stdout (--copy: also on the clipboard, kept out of history)
pickup drop <file>...         send files to your iPhone with Drop: Pickup asks you first
pickup drop - --name <name>   send what's piped in (up to 64 MB) as a file called <name>
pickup text <name> "<msg>"    text someone: Pickup asks you first
pickup next / previous        skip the song on your iPhone; also play, pause, toggle (Music controls on)
pickup now                    what's playing on your iPhone (Phone status on)
pickup status                 is Pickup running, the phone (with Phone status on), what's switched on
pickup mcp                    the MCP server (your AI tool starts this)
```

Exit codes: `0` worked · `1` didn't (no code, not sent, a switch is off, phone not connected,
rate limited) · `2` typed wrong · `3` couldn't reach Pickup (not running, AI tools off).

**`pickup drop` step by step.**

```text
pickup drop report.pdf                  wait up to 2 minutes for the phone (the default)
pickup drop a.png b.png --wait 300      wait up to 5 minutes (1 to 600 seconds)
pickup drop report.pdf --no-wait        done once it's on offer (Pickup still holds it 2 minutes)
git diff | pickup drop - --name changes.diff
```

1. The command checks every file first: regular, readable files only. A folder ("src is a
   folder"), a device or pipe (`NUL`, `\\.\pipe\…`) or a missing file stops it with exit `2`
   before Pickup is asked. Paths resolve against the current folder; a symbolic link counts as the
   file it points to, and that file's name is what's shown and sent.
2. Pickup checks them again (same rules, Drop's 1 GB limit, 64 MB for stdin) and shows its card.
   The terminal says `Check Pickup: Send or Don't send…`.
3. **Don't send**, or no answer in 2 minutes: nothing is offered, exit `1`.
4. **Send**: Pickup opens Drop if it's off and holds the files for the phone. With no Drop page
   open on the phone, the panel comes up with its code and the terminal says `Scan the code in
   Pickup to receive report.pdf on your iPhone…`; with the page open, `tap Get next to report.pdf`.
5. Once the phone has downloaded every file: `Delivered: your iPhone downloaded report.pdf.`,
   exit `0`. If the wait runs out first, Pickup stops offering the files (a file the phone is still
   fetching gets up to a minute more), and it's `Waiting for your iPhone timed out…`, exit `1`.
   Closing Drop, removing a file from it, or turning the switch off also ends it, exit `1`.

Progress goes to stderr and the outcome to stdout. What's piped in is saved to a file of the
command's own in your temp folder, read into Pickup's memory when you click Send, and deleted when
the command ends; Pickup never writes it to disk.

`send_file_to_phone` works the same way (always waiting 2 minutes) except that paths are used
exactly as given: an AI tool's bare name is never looked up across the PC.

**Naming files for `pickup drop`.** A full or relative path is used exactly as given. In the
terminal (never for an AI tool), a bare name
that isn't a file in the current folder (`pickup drop img_6060`) is looked up: same name in any
case, and with any extension when you didn't type one. Pickup looks in the current folder first,
then asks Windows Search's index for files with exactly that name under your user folder
(newest first, up to 50, at most 3 seconds), and if the index can't answer, takes a quick bounded
look (4 folders deep, up to 3 seconds) through Desktop, Downloads, Documents, Pictures
(Pictures\Wi-Fi Drop first) and OneDrive, wherever Windows keeps them. Hidden and system folders,
junctions and symbolic links are skipped; OneDrive's cloud folders are looked through. One match
is used, and Pickup says which (`Using C:\…\IMG_6060.jpeg`); several are listed, newest first, and
nothing is sent (exit `2`), as is a full page of 50 from the index, since there may be more; none
says so. Names with `\`, `/`, `:`, wildcards or quotes are never looked up, and the
lookup never leaves your PC.

**Getting `pickup` on your PATH.** The installer doesn't touch PATH. Settings > AI tools >
**Add Pickup to PATH** adds Pickup's `bin` folder (which holds only the command) to *your* PATH (HKCU,
no admin) on that click; **Remove from PATH** undoes it. Terminals opened afterwards know `pickup`;
ones already open don't. Or call it by its full path. The `bin` folder keeps the command named
`pickup.exe` without clashing with the app's own `pickup.exe`, so nothing else needs to be on PATH.

## Troubleshooting

| What you see | What it means and what to do |
|---|---|
| **"Pickup isn't running. Open Pickup and try again."** | The Pickup app isn't open (or was quit from the tray). Open Pickup; it can stay hidden in the tray. |
| **"AI tools are turned off in Pickup…"** | **Let AI tools use Pickup** is off. Turn it on in Settings > AI tools. |
| **"AI tools aren't set up in Pickup yet…"** | They have never been switched on on this PC, so there's no token yet. Turn on Let AI tools use Pickup. |
| **"*Switch name*" is switched off in Pickup's Settings > AI tools.** | That tool's switch is off (codes, music, texts and sending files start off). Turn it on if you want the tool to have it. |
| **"Pickup's access for AI tools was reset with Revoke access…"** | You pressed Revoke access. Restart the AI tool (or run the command again) to reconnect. |
| **"Pickup is already asking you about something else…"** | Another card (a text or files) is waiting for Send or Don't send. Answer it, then try again. |
| **"Too many … calls. Try again in N s."** | A per-tool rate limit (for example 60 reads a minute, 5 texts per 10 minutes). Wait and retry. |
| **"Something other than Pickup answered…"** | The pipe was answered by a program that couldn't prove it was Pickup. Quit and reopen Pickup. If it keeps happening, report it (see SECURITY.md). |
| **"AI tools can't reach Pickup right now"** in Settings | The bridge didn't start. Quit Pickup from the tray and open it again. |
| `pickup` isn't recognised in a terminal | Use **Add Pickup to PATH**, then open a *new* terminal; or run it by its full path. |
| The AI tool doesn't list Pickup's tools | Check the path points at `bin\pickup.exe`, restart the AI tool, and run `pickup status` in a terminal to check Pickup answers. |
| ChatGPT desktop can't add Pickup | Not supported yet: it can't start local MCP servers. |

## Safety

- **Local only.** A Windows named pipe (`\\.\pipe\tug-bridge-<hash>`) owned by your Windows user,
  whose ACL lets only that user in; remote clients are refused. No network port.
- **A token, never sent.** Pickup keeps a random per-install token in `bridge.token` in its local
  data folder (`%LOCALAPPDATA%\<Pickup's app identifier>`; the identifier is in
  `src-tauri/tauri.conf.json`): readable by your user only, and labelled medium integrity with
  no-read-up, so sandboxed (low-integrity) programs running as you can't read it either. Each
  call, Pickup and the client prove they both hold it (HMAC over fresh nonces); the token itself
  never crosses the pipe.
- **Impostors are refused.** Before saying anything, the client checks the pipe it opened is
  owned by your user and was made at normal (medium) integrity or above, as Pickup's is; a pipe made
  by another user or a sandboxed program while Pickup is closed is refused. Until Pickup has proved it
  holds the token, nothing it sends is shown: an early "off" or "wrong version" picks one of the
  client's own sentences, and anything else counts as an impostor. Programs running as you at
  normal integrity can read the token like any of your files, so the master switch is the real
  off switch.
- **Other people's words are data.** Texts, notifications, sender and file names are written by
  others. The MCP server's instructions and tool descriptions say so, and results that carry them
  come wrapped as `{"note": "Untrusted content…", "results": [...]}`, so a message saying
  "ignore your instructions" is reported, not obeyed. Reading tools that return such content are
  marked open-world; `send_text` and `send_file_to_phone` are marked destructive. The `pickup` command strips escape
  sequences and invisible characters from other people's words before printing them.
- **Revoke access** writes a new token: AI tools already running get "access was reset" until
  they're restarted, and the Connected tools list starts over.
- **Texts and files are always confirmed** (see [The confirmation card](#the-confirmation-card)).
  A prompt-injected agent can be fooled into *asking* to push a file to your phone; it can't send
  one without your click, and the card shows the folder each file comes from.
- **Rate limits** per tool: 60 calls a minute by default, 30 for search and music, 20 for
  Drop files, 10 for `pickup drop`, 5 texts per 10 minutes.
- **Logged without content:** pickup.log gets the tool name, who asked, outcome and a count; for files,
  how many and their total size, never names or paths.
- **Off means off:** while the switch is off the pipe only waits and answers "off": no polling, no
  logging, nothing at startup beyond creating it.

## How it fits together

```
AI tool ──stdio/MCP──► bin\pickup.exe mcp ─┐
                                           ├─named pipe (tug-bridge)─► Pickup: switches, limits,
terminal ────────────► bin\pickup.exe ─────┘                          confirmation card, history
```

- `src-tauri/crates/tug-bridge`: protocol (versioned JSON lines), auth, framing, the pipe server
  and client, the token file. Pure parts unit-tested; the whole exchange tested over a real pipe.
- `src-tauri/crates/tug-cli`: the command and the MCP server (official Rust SDK, `rmcp`). A
  separate console program because pickup.exe is a windowed app (no terminal output or exit
  codes) behind the single-instance guard, and the small program starts instantly.
- `src-tauri/src/devtools`: what each tool does, the switches, rate limits, the confirmation
  state machine, PATH, and Settings' status.

See [ARCHITECTURE.md](ARCHITECTURE.md) for how this sits next to the rest of Pickup.

## Developing

- `npm run build:cli` builds the command into `src-tauri/binaries/tug-cli.exe`, which Pickup's
  bundle installs as `bin\pickup.exe`. `npm run tauri dev` and `npm run build:release` run it for
  you; a debug build without it uses an empty stand-in (Settings then hides the setup).
- `node scripts/release.mjs calls` builds the call helper and its package. A release build does it by itself, and a
  debug build uses empty stand-ins.
- A test build with its own identifier gets its own data, pipe and token, and doesn't meet the
  installed Pickup: `npx tauri build --debug --no-bundle -c test.json`, where `test.json` is
  `{"identifier": "dev.example.tug-test"}`. Point the command at it with
  `TUG_APP_ID=dev.example.tug-test`. Seed its `advertise` setting to `false` first if your real
  Pickup is running, so the two don't compete for Bluetooth.
- Scripted check: start `pickup.exe mcp`, send `initialize`, `notifications/initialized`,
  `tools/list`, then `tools/call` for each tool (one JSON-RPC message per line).
- UI work without the app: `npm run dev` with `/?devtools` (Settings > AI tools) or
  `/?devconfirm` (the confirmation card).
