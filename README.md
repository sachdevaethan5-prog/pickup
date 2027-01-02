<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/wordmark-dark.svg">
    <img src="brand/wordmark-light.svg" alt="Pickup" width="280">
  </picture>
</h1>

Pickup puts your iPhone on your Windows PC. Sign-in codes show up by themselves, your texts are there,
calls play on the PC, and Claude can read a conversation when you ask it to.

It is free and open source. There is no account, no server and nothing to install on the phone.

[How to set it up and use it](https://pickup.barelyworks.fyi/docs/)

<img src="site/assets/app.webp" alt="Pickup's main window: the phone on the left, the conversations next to it, and a sign-in code at the top" width="840">

The people, numbers and codes in these pictures are made up.

This is an early version. Tested with an iPhone 16 Pro Max on iOS 27.3.1 and a Windows 11 laptop: codes,
texts both ways, the call list, a call on the laptop, and Claude reading a conversation. What is built but not
proven is listed under [Not tested yet](#not-tested-yet).

## What it does

### Sign-in codes show up by themselves

When a site texts you a code, a small window opens on top of what you are doing and the code is
already copied. It does not take the keyboard, so you can paste right away.

<img src="docs/media/sign-in-code.png" alt="The small window with a sign-in code and a Copy button" width="360">

### Texts and notifications

New texts and notifications come in over Bluetooth, with the names from your contacts. At first you only
get messages, calls and sign-ins. You pick any other apps under **Settings > Notifications**.

A slim bar at the top of the screen has the phone's signal, Wi-Fi and battery, and how much waits for you. You
choose what it shows, or switch it off.

### Calls play on the PC

You hear a call on the PC's speakers or headphones and talk into its microphone. This takes a small helper
program that comes with Pickup: one click under **Settings > Calls** and one Yes in Windows' own box. Without
it you still see who is calling and your recent calls, and you talk on the phone.

<img src="site/assets/calls.webp" alt="The list of recent calls, with the missed ones in red" width="840">

### Calls can go into your own CRM

If you have your own program for keeping track of people, Pickup can look up who is calling and hand it the
finished call with your note and a recording. It has to run on the same PC.
[docs/CRM.md](docs/CRM.md) explains it, and [examples/local_crm.py](examples/local_crm.py) is a small one to
start from.

Only the calls you choose are recorded. Press **Answer and record** when it rings, and Pickup answers on the PC
and records it. During a call, press **Record**.

### Claude can read your phone when you ask

Pickup has an MCP server built in. I use it with Claude, which can get the newest code, list my
conversations and read one. **Settings > AI tools** also has setup lines for Codex, Cursor and VS Code.

It is all off until you turn on **Let AI tools use Pickup**. After that, each kind of access has its
own switch, and codes start switched off.

Bluetooth only brings in the texts people send you. To see your side too, Claude can open the
conversation on the phone's own screen and scroll through it. The phone then marks it as read. This
needs the [screen link](#the-screen-link), which works on iOS 27 or later.

### It asks before anything is sent or tapped

An AI tool cannot send a text or a file by itself. Pickup shows you what it wants to send, and it
only goes out when you click **Send**.

On the phone's screen, an AI tool can go home, scroll and open most apps without asking, but not Settings,
Wallet, Mail or your bank. For a tap or any typing you first see a picture of what it will press, or a list of
the steps, and it only happens when you click **Do it**. In a list it asks again before anything that sends,
buys, deletes or changes something. No AI tool can approve or deny a sign-in.

If those questions get in your way, switch on **Tap and type without asking**. Then only what sends, buys, deletes
or changes something still asks. It is off until you turn it on, and made for an iPhone in English.

<img src="docs/media/asks-first.png" alt="Claude Code wants to text Zoe. The text is shown, with the buttons Don't send and Send" width="640">

## Not tested yet

These are built, but I have not seen them work with a real phone.

- **Answering a Duo request from the PC.** The sign-in window has Approve and Deny, and only you can
  press them. If the iPhone does not offer those buttons over Bluetooth, Pickup presses them on the
  phone's screen, which needs the screen link and a phone set to English.
- **Authenticator codes.** Pickup can make the 6-digit codes for your accounts and type them into the
  right site while your iPhone is near. This worked in Edge and Chrome with made-up accounts, but not
  yet with a real phone nearby.
- **Recording a call.** The call itself has worked on the PC, with sound both ways. A recording of a real one
  has not been made yet.
- **A call you start from your own CRM.** It works with a made-up phone line.
- **Calling someone back** from the PC.
- **Letting an AI tool tap or type on the phone** after you click Do it. Opening an app and scrolling through it
  worked.
- **Your iPhone live in the window.** Picture and touch came through, but slow and in the wrong shape at first. I
  have not tried it since I fixed that, nor typing, pasting and the phone's buttons.
- **Two PCs with one iPhone.**
- **Pairing the screen link without a cable.** It works against a made-up iPhone, not yet a real one.
- **The screen link after the phone restarts.** Pickup should bring it back over Wi-Fi.
- **Sending files with Wi-Fi Drop, and voice typing.**

Playing the iPhone's music on the PC works, but it can crackle. Apple Music goes silent while the screen
link is in use.

## Install

1. Download `Pickup_<version>_x64-setup.exe` from
   [Releases](https://github.com/sachdevaethan5-prog/pickup/releases) and open it. The installer is
   not signed, so Windows may warn you. Click **More info**, then **Run anyway**.
2. Close Phone Link. Only one app can hold the iPhone's texts at a time.
3. On the iPhone, open **Settings > Bluetooth** and keep it open. Pickup finds the phone and walks you
   through pairing.
4. On the iPhone, tap the info button next to your PC and turn on **Share System Notifications**,
   **Show Notifications** and **Sync Contacts**.

To connect Claude Code, turn on **Let AI tools use Pickup** in **Settings > AI tools** and paste the
line it gives you into a terminal.

### The screen link

This part is optional. It lets Pickup see and use the iPhone's screen over your Wi-Fi while the phone is
unlocked. You need iOS 27 or later, and a cable once, for Apple's screen tools.

It runs through agent-iphone, a separate free program. [Download it here](https://github.com/sachdevaethan5-prog/agent-iphone/releases).
This is a changed version of [minpeter's agent-iphone](https://github.com/minpeter/agent-iphone). The live picture on
the **iPhone** page and the quick way to read a long conversation need it. The rest works with the original too.

**Settings > AI tools > Phone screen** shows which steps are done and what to do next. The
[docs](https://pickup.barelyworks.fyi/docs/) go through them one by one.

## What you need

- A 64-bit PC with Windows 11. Windows 10 may work, but I have not tried it, and calls can't play there.
- Bluetooth that can act as a peripheral. Pickup tells you if yours can't, and a small Bluetooth 5 USB
  adapter should fix that.
- An iPhone.

## Privacy

- Your texts, calls, notifications and contacts stay in a database on your PC, in
  `%APPDATA%\io.github.sachdevaethan5-prog.pickup`.
- Authenticator keys are in `authenticator.dat`, encrypted by Windows for your account. Another PC
  can't open that file, so keep the accounts on your phone too.
- What Pickup reads from the phone's screen is not kept.
- A call is only recorded when you press Record, and only with a CRM connected. Pickup deletes its copy once your CRM has saved it.
- Pickup goes online for app icons and album art. Apple gets the app's ID, or the artist and album
  name. You can turn both off in **Settings > Privacy**. The screen link asks Apple to sign its tools for your
  iPhone.
- What an AI tool reads goes to the company that runs it. Only turn on what you are fine with sharing.

All of it is in [docs/PRIVACY.md](docs/PRIVACY.md).

## What it can't do

Most of this is what an iPhone allows a PC to do.

- It can't show texts you typed on the phone, pictures or reactions over Bluetooth. You may
  start with an empty list. Pickup keeps the texts that come in from then on.
- It can't tell group chats apart from other texts over Bluetooth.
- It can't choose between iMessage and SMS. The iPhone decides.
- It can't see the screen of a locked phone.
- It can't run next to Phone Link.

## Report a problem

Use **Settings > About > Report a problem**. Never put real texts, names or numbers in an issue. For a
security problem, read [SECURITY.md](SECURITY.md) first.

## Build it yourself

You need [Node.js](https://nodejs.org) 22 or later, [Rust](https://rustup.rs), and the Visual Studio
Build Tools with **Desktop development with C++** and a Windows SDK.

```bash
npm install
npm run dev            # the window in a browser with sample data, no phone needed
npm run tauri dev      # the real app
npm run check          # types, tests and lints
npm run build:release  # the installer
```

The installer also needs Microsoft's makeappx.exe, which comes with the Windows SDK.
[CONTRIBUTING.md](CONTRIBUTING.md) has the rest, and
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) shows how it is put together.

## Credits

Pickup is made by Ethan Sachdeva. It is built on [Tug](https://github.com/Davenee12/tug), an open
source app by Davenee12 and its contributors. The Bluetooth connection to the iPhone and a lot of the
app underneath are their work. The icons are from [Lucide](https://lucide.dev).

Pickup has the [MIT license](LICENSE), the same as Tug. It is not made or approved by Apple,
Microsoft, Duo or Anthropic.
