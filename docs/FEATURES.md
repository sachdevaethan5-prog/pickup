# What Pickup can do

Everything in Pickup 0.1, screen by screen. It needs **no app on the phone**: it uses what iOS
shares with any Bluetooth accessory, like a smartwatch or a car kit. The limits that come from that
are at the end, in [What iPhone doesn't allow](#what-iphone-doesnt-allow). What hasn't been seen
working with a real iPhone yet is in the [README](../README.md#not-tested-yet).

## The window

- The left side has your phone's card (name, model, connection, battery), three lights
  (Notifications, Texts, Calls), the pages (**Messages**, **Calls**, **iPhone**,
  **Codes**, **Drop**, **Settings**), three quick switches (**Quiet**, **Pop-ups**, **Visible**) and what's playing.
- The **notch** at the top shows one thing at a time, the most urgent first: something to
  unlock on the phone, a fresh code to copy, a Drop transfer, a new text, then the song.
- What you have to unlock on the phone also comes as a silent pop-up on your desktop while Pickup's window isn't in
  front, also in Quiet. It goes by itself.
- The bell opens **Notifications**, the search box is **Ctrl+K**.
- Light, dark or the same as Windows (**Settings > Appearance**), and zoom from 67% to 175%.
- Closing the window keeps Pickup in the tray (you can change this), with a one-time hint. The
  **tray icon** opens Pickup and your newest unread conversation, sends the clipboard, opens
  Settings and quits. It has a dot while you have unread texts.
- Right-click Pickup in the taskbar or Start for **New message**, **Wi-Fi Drop**, **Copy latest code**
  and **Settings**. They work when Pickup isn't running too.
- Opening Pickup a second time brings the open window forward.

## Pairing and connection

- The first start shows **Pair your iPhone** instead of the pages. Open Settings > Bluetooth on the
  iPhone, press **Pair** when it shows up, check that the code matches and tap **Allow**. Headphones,
  keyboards and other accessories are left out.
- The three switches on the iPhone (Share System Notifications, Show Notifications, Sync Contacts)
  turn green as they come on. The last two are optional, and Notifications reminds you while
  they're off.
- Plain words for what went wrong: the iPhone forgot this PC (**Pair again**), a pairing left from
  before (**Use** or **Remove**), Bluetooth off (with a button to Windows' settings), no Bluetooth, or
  a phone that isn't an iPhone.
- One status everywhere: Connected, Connecting, Reconnecting, Unlock your iPhone, iPhone away, Waiting
  for iPhone or Bluetooth is off.
- Pickup reconnects by itself when the phone comes back, after a Bluetooth hiccup and when the PC
  wakes up.
- **Settings > iPhone** has **What's connected**, a line for each part with how to fix it, and **Unpair
  and start over**, which also clears the recent calls saved here.
- **Visible to iPhone** off means the iPhone can't find or reconnect to this PC.
- **Notifications and codes only** is for a second PC. Texts, contacts and recent calls stay with the
  other one, and this PC never asks the iPhone for them.

## Sign-in codes

- A code opens in a **small window on top** of what you're doing, already copied, without taking the
  keyboard.
- **Copy new codes for me** (on by default) keeps the code out of clipboard history and takes it off
  the clipboard after 2 minutes, unless you copied something else since.
- **Type the latest code** (on by default): click a sign-in box and press **Ctrl+Alt+V**, or another
  shortcut from the list. It uses codes from the last 10 minutes.
- **Codes** lists them all. **Ctrl+Shift+C** copies the newest one. Copying a code clears its
  notification on the phone.
- **Sign-in requests like Duo** come up in the same window. It uses the phone's own buttons when the
  iPhone offers them. Otherwise it presses Approve or Deny on the iPhone's screen after you click it
  here, which needs the [phone screen](#the-phones-screen) and an unlocked iPhone. If the phone asks
  for the number your browser shows, you type it in the window.
- **Authenticator codes** (Settings > Codes): Pickup makes the 6-digit codes an authenticator app
  makes, on this PC, only while your iPhone is connected. Add an account with the setup key or link
  from the site. When a code box on that site gets the keyboard in Edge, Chrome, Firefox or Brave, the
  window comes up and the code is filled in. That can be turned off per account. With two accounts
  on one site you pick one.

## Messages

- Texts arrive when the iPhone gets them, and you reply here. Enter sends, Shift+Enter adds a line.
- Sending is honest: Sending, Sent, Not sent (with **Retry**) or "May have sent" when a second try
  could text them twice.
- **Suggested replies** above the box and in pop-ups, picked on this PC by simple rules. Codes and
  "Reply STOP" texts get none. Write a few texts the way you'd send them and they sound like you. The three used when
  nothing else fits are yours to change.
- **Send later** (the clock): in 20 minutes up to tomorrow morning, with Send now and Cancel. If the
  phone isn't there it waits, and a text more than 30 minutes late is held for you.
- **New message** (Ctrl+N or the pencil): recent people, contacts or a typed number. A contact with
  several numbers lets you choose.
- **Quick text** (off by default): a shortcut in any app opens a small box to text someone, then puts
  you back where you were.
- **Emoji shortcuts**: `:)` and `:fire:` become emoji as you type. Backspace right after puts back what
  you typed.
- **Unknown senders** wait in their own list without a pop-up, unless the text has a code. **Move to
  conversations** takes one out.
- Reading a text in Pickup never sends a read receipt: it stays unread on the iPhone until you answer
  it or press **Mark read**. **Delete** removes a conversation from this PC only, with Undo.
- Links, numbers, addresses and parcels can be opened, copied or tracked with one click. A link from
  a stranger stays plain text.
- A photo, sticker or video shows as "Open it on your iPhone": iOS doesn't share the picture.
- Only texts sent from Pickup show here. Ones you send on the iPhone stay there.
- **Bring in old texts** (Settings > Messages) reads an iPhone backup on this PC, encrypted or not:
  every text, yours too, with photos and videos. Running it again only adds what's new. Group chats
  and reactions are left out. HEIC photos need two extensions from the Microsoft Store, and Pickup says
  which is missing. **Remove what came from the backup** takes it all out again.

## Calls

- An **incoming call** has its own card with Answer and Decline. Enter answers, Esc hides the card while the
  phone keeps ringing.
- **Calls play on the PC when you ask**, through its speakers and microphone, once the helper program Pickup
  Calls is installed. That's one click under **Settings > Calls** and one Yes in Windows' own box, and it needs
  Windows 11. A call stays on the iPhone unless you press Answer, Record or This PC in Pickup, or choose the PC on
  the iPhone. You can move it back, mute yourself and hang up from the PC. Without the helper you talk on
  the iPhone.
- **Your own CRM**: Pickup can hand calls to a program on this PC, with your note. Press **Answer and
  record** when it rings, or **Record** during a call, and it gets the recording too: the sound comes to the PC and
  Pickup records. Nothing is recorded without that press. Your CRM can start a call too, with the sound on the PC or on the iPhone. How it works is in
  [CRM.md](CRM.md).
- **Calls** is the iPhone's own list, with a Missed filter, Message and Call. It needs Sync Contacts.
- A missed call that's still on the phone can be **called back**, through the app it came in with
  (FaceTime, for one). If the iPhone refuses that over Bluetooth, it's done on the phone's screen. Calling anyone else needs **Call from
  Pickup** (Settings > iPhone). It's experimental, and it checks this PC first because Windows often
  keeps that connection for itself.
- **Pause this PC's music when it rings** (on by default). Pickup plays it again only if it paused it
  and nobody changed it since.

## Notifications and pop-ups

- Messages, calls and sign-ins always come through. **Every other app stays on the iPhone** until you
  switch it on under **Settings > Notifications > Apps that come through**.
- The bell page lists what's waiting on your phone, one row per person or app. The x clears it on the
  iPhone too.
- A row can also do what the phone's own buttons do, open the web page, copy a code, mute that app's
  pop-ups, or **remind you** later (20 minutes up to tomorrow morning).
- **While you were away** sums up what came after 20 minutes or more.
- **A new text shows wherever you are in Pickup**, in the notch, also when the iPhone sent no notification
  for it. Pickup waits 3 seconds for the notification first. While Pickup isn't in front, that text comes
  as a pop-up on your desktop, unless you had already read it on the phone.
- **Pop-ups on your desktop** hang from the top edge of the screen, in the middle or on the right, also while
  Pickup is in the tray. They have a reply box for texts, suggested replies, Mark read, Copy code, Call back
  and Clear where they fit. At most 3 come every 10 seconds, the rest arrive as one. They never take the
  keyboard until you click into a reply box, a reply you're writing stays, and what came while you were away
  or a film was on is summed up after.
- **Always-on notch** (on by default): a slim bar at the top of the main screen with your iPhone's name,
  signal, Wi-Fi, battery and Focus, and how many texts and missed calls wait. With two lines, the bars
  are the first one and the dots under them the second. What isn't known isn't shown: Wi-Fi, Focus and
  the second line's signal need the screen link and the same Wi-Fi. The first line's bars also come over
  Bluetooth, live, with calls on this PC switched on. A charger, a Focus and the connection get a word
  for 2 seconds when they change. It's dark or light as Windows is, with Windows' accent for what waits.
  Move the mouse onto it and it goes glass, and clicks go through to what's under it. Hold it still
  there for half a second and a card opens: both lines with their carriers and 5G or LTE, Wi-Fi, Focus,
  battery, what waits, how fresh all that is, and buttons for Pickup and the notch's settings. Some SIMs
  don't say which brand they're from, so you can type the names of your lines in Settings >
  Notifications. There you also pick what the bar shows: the name, Focus, signal, Wi-Fi, battery, texts,
  missed calls and the words about a change are each on or off. What's off is still in the card, and
  with nothing to show the bar is gone until there is something. The card closes when the mouse leaves
  or something arrives, and doesn't open while others see your screen. The bar is gone while something
  fills the screen. Pop-ups and calls grow out of it and go back into it, in the same gray, and at 20%
  and under the battery is red all over. During a call in Pickup's own window it stays away.
- **Do not disturb**, **Quiet hours** (times and days) and **Focus mode** hold the pop-ups, not the
  notifications. Focus mode can follow full screen apps, meetings and coding, and shows one summary
  after. Calls and codes still come through.
- **Mute calls** silences call pop-ups. People under **Always let through** pop up no matter what.
- **Low iPhone battery** (off by default) pops up at 20% and 10%.
- **Hide previews while I share my screen** (on by default): pop-ups name only the app, and names and
  texts in the window blur. **Show anyway** turns that off for this share. Pickup finds a share by its
  sharing bar, a slide show, a duplicated display or a full screen app. It can't tell for Webex,
  Discord or Slack unless the share is full screen, or for a browser in another language than English.

## Music

- What's playing on the iPhone, with the cover, Previous, Play, Next and volume. Skip and Like show up
  when the player offers them.
- The keyboard's media keys and Windows' media panel work too.
- **Play iPhone audio on this PC** makes this PC a Bluetooth speaker for the iPhone. **Start when my
  iPhone connects** is a separate switch, off by default. Needs Windows 10 version 2004 or later.

## Drop (Wi-Fi Drop)

- Scan the code with the phone's camera and a page opens in its browser. Nothing to install, and it
  works on Android too.
- **Phone to PC**: photos, videos and files, up to 8 GB each, saved in **Pictures\Wi-Fi Drop**.
- **PC to phone**: drag files onto the window or choose them, up to 1 GB each. The phone taps Get.
- Text and links go both ways. **This PC's clipboard** sends the text or picture on it. With no phone
  there, it waits 2 minutes.
- Everything is encrypted with a key from the code, and only the phone that scanned it can join.
- It turns off with **Turn off**, after 10 quiet minutes, or when you close Pickup.
- Phone and PC have to be on the same Wi-Fi. The first time, Windows asks you once: Pickup then adds one
  firewall rule for itself, for devices on your network only, and sets this Wi-Fi to Private. Help shows up after 30 seconds without a phone.

## Search (Ctrl+K)

- Finds people, calls, texts and notifications, cleared ones too.
- It also does things: `text sam on my way`, `call sam`, `copy code`, `play`, `pause`, `next`, `louder`,
  `dnd on`, `clear all`, `mark all read`, `send clipboard`, `voice typing on`, an app's name, `settings`,
  `drop`. If a name fits several people, you pick one.
- Other shortcuts: Ctrl+N new message, Ctrl+Shift+C newest code, Ctrl+, Settings, Ctrl and + or - or 0
  zoom, Esc closes. **Settings > Keyboard shortcuts** lists them.

## Voice typing

- **Off until you turn it on.** Hold **Ctrl+Alt+Space** (or another from the list), talk, let go, and it
  types where you're typing. Your voice is never saved and never leaves this PC.
- It listens with Windows' own speech recognition. A build made with `--features whisper` has two better
  engines, **Accurate** (78 MB, English) and **Most accurate** (834 MB, many languages, several seconds a
  phrase), downloaded once from Hugging Face.
- **Your own words**: a list of words and names, and the names of the people you text most.
- Say symbols and casing for code: "open paren", "camel case user id", "new line". A new line is only
  typed in Notepad, WordPad, Word, Outlook, OneNote, Teams, Slack and Discord. Anywhere else it's a
  space, so nothing gets sent or run by itself. These commands are in English.
- A small pill at the bottom of the screen says what it's doing, and why when it can't.

## AI tools and the `pickup` command

Setup and details: [DEVELOPERS.md](DEVELOPERS.md).

- **Let AI tools use Pickup** is **off until you turn it on**. Only programs on this PC, running as you,
  can connect. There are setup lines for Claude Code, Codex, Cursor and VS Code.
- Each kind of access has its own switch: codes, texts and notifications, developer notifications, files
  from Wi-Fi Drop, phone status, music, sending texts, sending files, authenticator codes, seeing the
  phone's screen and using the phone. **Codes, authenticator codes, music, sending and using the phone
  start off.**
- A text or a file is only sent after you click **Send** on a card that says which tool is asking and
  what it wants to send. The card comes down at the top of your screen, and Pickup's window stays where it is.
- **Connected tools** shows who used it and when. **Revoke access** cuts them all off.
- The command: `pickup code [--copy]`, `pickup text <name> "<message>"`, `pickup drop <file>`,
  `pickup now`, `pickup status`, `pickup play`, `pause`, `next`, `previous` and `pickup mcp`. **Add Pickup
  to PATH** makes it work in any terminal.

### The phone's screen

- The page **iPhone** shows your iPhone live, and you use it with the mouse and keyboard. **Own window** takes
  it out into a small window. AI tools can't open it or see it. It needs the
  [changed version of agent-iphone](https://github.com/sachdevaethan5-prog/agent-iphone/releases).
- With agent-iphone (a separate free program) and iOS 27, Pickup can show and use the iPhone's screen
  over Wi-Fi while it's unlocked. **Settings > AI tools > Phone screen** checks each step. **Pair without
  a cable** shows this PC to the iPhone for 3 minutes at most, and never on a public network.
- An AI tool can go home, scroll and open most apps by itself, but not Settings, Wallet, Mail, Messages
  or your bank. Anything else shows you a picture of what it will press, or a list of the steps, and
  only happens when you click **Do it**.
- With **Tap and type without asking** switched on, it taps, types and opens any app without that question. What
  sends, buys, deletes or changes something still asks.
- It can read one conversation you ask about, both sides, by opening it on the phone. The phone then
  marks it as read.
- No AI tool can answer a sign-in request.

## Privacy, updates and help

The full policy is in [PRIVACY.md](PRIVACY.md).

- **No servers, no account, no tracking.** Your history is in a database on this PC:
  `%APPDATA%\io.github.sachdevaethan5-prog.pickup\pickup.db`.
- **What goes online**: each app's ID to Apple's App Store for its icon, artist and album to Apple's
  music catalog for the cover (both can be turned off), the voice models in builds that use them, update checks in builds set
  up for them, and Apple's signing of the phone screen's tools once you use that.
- **Clear history** deletes the texts, calls and notifications Pickup saved. The iPhone keeps its own.
- **Updates** download by themselves in builds set up for them, and install when you click. The portable
  version opens the download page instead.
- **What's new** shows once after an update. **Report a problem** copies the diagnostics, with names,
  numbers and messages taken out, and opens a report on GitHub for you to read and send. If Pickup
  didn't close normally, it offers that once.
- **Pickups saved** counts how often you didn't have to reach for the phone. It's never sent anywhere.

## What iPhone doesn't allow

- **Texts you send on the iPhone**, photos and other attachments aren't shared over Bluetooth. A backup
  has them.
- **Older texts**: after time away, iOS shares about the 10 newest ones at most, and often none.
- **What you read on the phone**: iOS says that only for texts that came in since it last connected. When the
  iPhone was away for more than 3 minutes, or you read a newer text on it, the ones before no longer count as unread.
- **Group texts** come in one sender at a time, so a reply goes to that one person.
- **iMessage or SMS**: Pickup can't tell which one a text was.
- **Text in notifications** needs Show Previews set to Always on the iPhone.
- **Battery**: the level, but not whether it's charging.
- **Notification buttons** are only the ones iOS offers to accessories.
- **Clipboard sync** by itself isn't possible without an app on the phone. Drop is the one click way.
- **After the iPhone restarts**, nothing connects until it's unlocked once.
- **Android phones** can't pair. Drop works with them.
