# Pickup privacy policy

*Last updated: 2026-12-25 (Pickup 0.1.0)*

**In short: Pickup has no servers and no accounts, and it collects nothing.** It talks to your iPhone
over Bluetooth and keeps what it receives on your PC. Nothing is sent to the people who make Pickup.
The few things that go online are listed below, and each one only happens for a feature you use.

## What Pickup doesn't do

- No Pickup servers, no sign-up, no account.
- No analytics, telemetry, crash reporting, advertising or tracking.
- No update checks to anyone but GitHub, where Pickup's releases live (see below).
- Nothing you receive (notifications, texts, contacts, calls, files) is sent anywhere by Pickup.

## What stays on your PC

Pickup stores what it receives from your iPhone so you can see your history and search it. It's kept
in your Windows user profile, readable by your Windows account:

| What | Where |
|---|---|
| Notifications, texts, contacts, recent calls and settings (a SQLite database, `pickup.db`) | `%APPDATA%\io.github.sachdevaethan5-prog.pickup` |
| Contact photos, app icons, album art (caches) | `%APPDATA%\io.github.sachdevaethan5-prog.pickup` |
| Logs (rotated, at most about 10 MB), the window's web storage, the AI tools' access token, and half-received Drop files | `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup` |
| Files you receive with Drop | Your **Pictures\Wi-Fi Drop** folder |
| Texts brought in from an iPhone backup (if you use **Bring in old texts**) | In `pickup.db`, with the rest of your texts |
| Photos and videos brought in from an iPhone backup, and their small previews | `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup\attachments` |
| While a backup is being read: its decrypted message database and each photo on its way in | `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup\backup-tmp`, deleted as soon as it's done (and at the next start if Pickup was closed mid-way) |
| Calls for your own CRM that it hasn't confirmed yet: number, name, times, your note and the recording, if there is one | `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup\calls` |
| Authenticator keys, encrypted by Windows for your account | `authenticator.dat` in `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup` |
| Voice typing's speech models (once downloaded), public files with nothing of yours in them; they stay through updates until you press **Delete** beside **Downloaded speech models** | `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup\speech` |
| Voice typing's personal dictionary (the words you add) | In `pickup.db`, with the rest of your settings |

Pickup's logs record connection events and errors, never message text or contact names (album art
lookups are logged as found, no match or failed, with how long they took: never the artist or
album). **Copy
diagnostics** (Settings > iPhone or About) copies recent logs to your clipboard only when you press
it, with phone numbers, email addresses, names, Bluetooth addresses and your phone's name removed;
it goes nowhere unless you paste it somewhere yourself.

## What goes online, and only when you use it

| Feature | Who it talks to | What it sends | When |
|---|---|---|---|
| **App icons** | Apple's public App Store lookup (`itunes.apple.com`) and Apple's image servers | The app's identifier (for example `com.example.app`), once per app; nothing about you or your notifications | While **App icons** is on (Settings > Privacy; on by default) |
| **Album art** | Apple's public iTunes Search API (`itunes.apple.com`) and Apple's image servers | The artist and album name of the song playing on your iPhone, and nothing else: no account, no song title, nothing about you. Only for albums Pickup has no cover for yet; an album Apple doesn't know is asked again after a day at most | While **Album art** is on (Settings > Privacy; on by default). |
| **Open on the web** | The website, in your browser | Whatever your browser sends | Only when you click it |
| **Automatic updates** | GitHub (`github.com` and GitHub's download servers, `objects.githubusercontent.com`) | An ordinary web request for Pickup's `latest.json`, then the installer if there's a new version; nothing about you, your phone or your data | In release builds set up for updates: shortly after Pickup starts and then every 6 hours, while **Download updates automatically** is on (Settings > About; on by default); otherwise only when you press **Check for updates**. Builds without an update key never check |
| **Voice typing's speech models** (the Accurate and Most accurate engines, which the builds on the releases page don't have) | Hugging Face (`huggingface.co`, and its download servers such as `cdn.hf.co`) | An ordinary request for one public file, the official whisper.cpp model for that engine (English, 78 MB; or multilingual, 834 MB); nothing about you, your voice, your words, your contacts, your phone or your data | Once per engine, in the background, when you turn voice typing on or pick that engine in Settings > General > Voice typing, or press **Download** (including on the one-time "Get voice typing ready now?" card); again only if the file is deleted or damaged. Never after you cancel it, until you ask again. Recognition never goes online |
| **Phone screen** | Apple's signing servers, through agent-iphone | What Apple needs to sign its screen tools for your iPhone (its chip and its own ID); nothing on the screen | Only once you've set up the phone screen, and then after each time the iPhone restarts |
| **Get it** (HEIF Image Extensions or HEVC Video Extensions, when iPhone photos can't be shown) | The Microsoft Store page, in your browser | Whatever your browser sends | Only when you click it |

**Automatic updates** only ever contact GitHub. Like any web request, GitHub sees your IP address
and that a copy of Pickup asked for its latest version; GitHub's privacy statement applies to that.
Pickup sends no identifier, no version history and nothing from your phone. A downloaded update is
checked against Pickup's signing key before it can be installed, and Pickup only restarts to install it
when you click **Update** (or quit from the tray).

**Report a problem** (Settings > About) sends nothing by itself: it copies the diagnostics (with
phone numbers, names and message contents removed, as for Copy diagnostics) to your clipboard and
opens GitHub's bug report form in your browser with Pickup's version and your Windows version filled
in. Nothing reaches anyone unless you read it, paste what you choose and submit the issue, which is
public. Pickup also notes, in a small file on your PC, whether it closed normally; if this version
didn't last time, it offers that report once.

## Features that stay local

- **Drop** (phone and PC transfers) runs a small server on your local network only while the
  Drop panel is open. Everything is encrypted with a key from the QR code, only the phone that
  scanned it can join, and nothing goes over the internet. It stops when you close it or after 10
  idle minutes. The first time, after you say yes in
  Windows' own box, Pickup adds one Windows Firewall rule for itself, for devices on your network only, and
  sets your home network to Private. It changes no other rule and no other network, and never without
  that yes. Your clipboard is read only when you press
  **Send** beside **This PC's clipboard**, held in memory (never saved) for at most 2 minutes until your phone
  has it, and never written to Pickup's logs. Text you paste on the phone is kept out of Windows'
  clipboard history and cloud clipboard sync.
- **Authenticator codes** (Settings > Codes) are made on this PC and never go online. The keys you
  add are kept in one file, encrypted by Windows for your account on this PC, and Pickup never shows
  them again, logs them or gives them to an AI tool. While you have an account there, Windows tells
  Pickup when the keyboard moves to another box. If that's in Edge, Chrome, Firefox or Brave, Pickup
  reads that box's label and, for a code box, the page's address, to see whether it's one of your
  sites. Neither is saved or logged.
- **Bring in old texts** (Settings > Messages) only runs when you start it. Pickup reads a
  backup of your iPhone that the Apple Devices app or iTunes already made **on this PC**, copies
  your texts into its database and your photos and videos into its own folder (never your
  Pictures), and goes nowhere online to do it. For an encrypted backup you type its password;
  Pickup uses it once, in memory, to unlock the backup, and never saves it, logs it or sends it
  anywhere. The decrypted message database exists only in Pickup's private temporary folder while
  it's read, and is deleted straight after (or at Pickup's next start if it was closed mid-way). Pickup's
  logs record how many texts and photos came in and how long it took, never a word of a message,
  a name, a number, a file name or the password. Once brought in, texts and photos from an
  encrypted backup are kept like the rest of Pickup's history (see the table above), no longer behind
  the backup's password. They're part of your history in Pickup like any text, so if you let AI tools
  search your texts (AI tools), that search includes them. **Remove what came from the backup** in
  the same place deletes everything it brought in.
- **Voice typing** is **off by default**. When you turn it on and hold its shortcut, Pickup listens to
  your microphone only while the keys are down, and speech recognition **on this PC** turns it
  into text: the recording is never sent anywhere, never saved to disk, and dropped as soon as the
  words are typed. Pickup's logs note how long you spoke, how many characters were typed and which
  engine listened, never what you said. The builds on the releases page listen with
  **Basic**. A build made with the whisper feature has two more engines, and all run on your PC:
  **Accurate** and **Most accurate** (whisper.cpp) each need a speech model, **a one-time
  download; your voice never leaves the PC**. Pickup downloads one when you turn voice typing on, pick
  that engine, or press **Download**, from the address listed above, and checks it against a fixed
  fingerprint (SHA-256) before using it. **Basic** is Windows' own speech recognizer and downloads
  nothing. Until a model is downloaded, Basic listens.
  To spell your words your way, Accurate and Most accurate are given a short list of hints before
  each phrase: the words in your **personal dictionary** and, while **Names from your contacts** is
  on (it is by default), the names of up to 30 of the people you text most, from Pickup's own
  contacts. The hints only ever go to the speech engine on your PC: they're never sent anywhere and
  never written to Pickup's logs. Turning the switch off stops using the names straight away.
- **Calls on this PC** play through Windows and a small helper program of Pickup's own, Pickup Calls. Their
  sound isn't kept, and numbers and names go to Pickup and nowhere else.
- **Your own CRM and recordings** (Settings > Calls) are off until you connect a CRM. That has to be a program on
  this PC. Pickup gives it the number, the name, the times, your note and the recording of a call,
  and deletes its own copy once the CRM says it's saved. A call is recorded only when you press **Record** on it,
  or the same button in your CRM, and you can see it while it happens. What your CRM does with it is up to that
  program.
- **Your iPhone's screen** (Settings > AI tools > Phone screen) comes over your own Wi-Fi through agent-iphone.
  Pickup keeps no picture and no text from it. What an AI tool asked for goes to that tool.
- **AI tools** are **off by default**. When you turn them on, AI tools and the `pickup` command
  on your PC can connect through a local channel (a Windows named pipe) that only your Windows
  account can open; there's no network port. AI tools you connect can read only what you allow
  with the switches in Settings > AI tools (codes, authenticator codes, music control, sending
  and using the phone start off), and a text is only ever sent after you click **Send** in Pickup. What an AI tool
  does with what it reads is up to that tool and its provider's privacy policy.
- **Hide previews while I share my screen** (Settings > Notifications, on by default) looks at
  this PC only: whether Windows reports a full-screen app or presentation mode, whether the display
  is duplicated, and whether a meeting app's or browser's sharing bar is open. To spot those bars,
  Pickup reads the title of every open browser window (Chrome, Edge, Brave, Vivaldi, Opera) and Teams
  window, which can include the page you're on; it compares it on the spot and never keeps or logs
  a window title, and its log names only which kind of signal it saw. When hiding starts, Pickup takes
  back its text and notification pop-ups still on screen or in Action Center (they stay in Pickup's
  Notifications); its own pop-ups, like low battery, stay.

## Deleting your data

- **Inside Pickup:** Settings > Messages > **Remove what came from the backup** deletes every text, photo and
  video Pickup brought in from an iPhone backup (texts it got over Bluetooth stay). Your backup itself
  is never changed. Settings > Privacy > **Clear history** deletes the texts, calls and notifications
  Pickup saved, and what came from a backup.
  Deleting a conversation hides it in Pickup. **Unpair and start over** (Settings > iPhone) unpairs the phone and
  clears saved recent calls.
- **Everything:** uninstall Pickup (Windows Settings > Apps > Installed apps > Pickup > Uninstall; tick
  the uninstaller's option to delete the app's data if it offers one), then delete any of these that
  are left:
  - `%APPDATA%\io.github.sachdevaethan5-prog.pickup`
  - `%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup` (this includes photos brought in from an iPhone backup)
  - Pickup Calls, the helper for calls on this PC. The uninstaller takes it along. If Windows kept it,
    `Get-AppxPackage PickupCalls | Remove-AppxPackage` in PowerShell removes it
  - `Pictures\Wi-Fi Drop` (if you want to remove received files)
- To remove the PC from your iPhone, open iPhone Settings > Bluetooth, tap ⓘ next to this PC, and
  choose Forget This Device.

## Your iPhone and other services

Pickup only receives what iOS shares with Bluetooth accessories and what you allow with the iPhone's
switches (Share System Notifications, Show Notifications, Sync Contacts). You can turn any of them
off on the iPhone at any time. Apple, Microsoft, GitHub and
Hugging Face have their own privacy policies for what they receive.

## Changes and contact

Changes to this policy are made in this file, and its history is public in the repository. Questions
or concerns: open an issue on GitHub, or for anything sensitive, use the repository's **Security**
tab (**Report a vulnerability**) to reach the maintainer privately.
