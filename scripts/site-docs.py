# Writes the nine docs pages into site/docs/ from one shared frame. Run once, then the pages are plain HTML.
import sys, html, os
OUT = sys.argv[1]
BASE = "https://pickup.barelyworks.fyi/"
REPO = "https://github.com/sachdevaethan5-prog/pickup"
GET = REPO + "/releases/latest"

# file: (name in the list, short name for the narrow row, title, description, lede)
P = {
 "index.html": ("Install and pair", "Install", "Install and pair", "Install Pickup on Windows and pair your iPhone over Bluetooth. Five minutes, once.", "Five minutes, once. After that Pickup connects by itself whenever your iPhone is near."),
 "codes.html": ("Sign-in codes", "Codes", "Sign-in codes", "How Pickup brings texted codes, approval requests and authenticator codes from your iPhone to your PC.", "The code a site sends you is on your PC, already copied, before you reach for the phone."),
 "messages.html": ("Texts, notifications, files and music", "Texts", "Texts, notifications, files and music", "Texts and notifications from your iPhone on Windows, which apps come through, sending files with Drop, and music controls.", "What comes through from the start, what you switch on yourself, and how to send a file either way."),
 "calls.html": ("Calls on your PC", "Calls", "Calls on your PC", "Answer iPhone calls on your Windows PC and talk through its speakers and microphone, with one switch to move a call back to the phone.", "Answer on the PC and talk through its speakers and microphone. One switch moves the call back to your iPhone."),
 "iphone.html": ("Your iPhone's screen", "iPhone", "Your iPhone's screen", "See and use your iPhone's screen live inside Pickup on Windows, and how to set up the screen link.", "The iPhone page shows your phone live. Your mouse is the finger, your keyboard types."),
 "ai.html": ("Claude and other AI tools", "AI tools", "Claude and other AI tools", "Connect Claude Code, Codex, Cursor or VS Code to Pickup: what they can read, what they ask you first, and what they can never do.", "It is off until you turn it on. Then an AI tool can read what you allow, and it asks before it sends anything. It asks before it taps too, unless you switch that off."),
 "crm.html": ("Your own CRM", "CRM", "Connect your own CRM", "Hand your phone calls from Pickup to a program on your own PC: who called, your note and, when you press Record, the recording.", "Pickup can hand each call to a program on your own PC: who it was, your note and, when you press Record, the recording. Your CRM can start a call too."),
 "privacy.html": ("Privacy", "Privacy", "Privacy", "What Pickup keeps on your PC and the few things that go online. No server, no account, no tracking.", "No server, no account, no tracking. Your history is a file on your PC."),
 "help.html": ("When something doesn't work", "Help", "When something doesn't work", "Fixes for Pickup by what you see: pairing, missing texts, pop-ups, Drop, calls and the iPhone's screen.", "Find what you see, then the fix."),
}
GROUPS = [
 ("Start here", ["index.html"]),
 ("What it does", ["codes.html", "messages.html", "calls.html", "iphone.html"]),
 ("Connect things", ["ai.html", "crm.html"]),
 ("Help", ["privacy.html", "help.html"]),
]
ORDER = [f for _, fs in GROUPS for f in fs]

def test(text, tag="Not tested yet"):
    return f'<aside class="note test">\n  <p class="tag">{tag}</p>\n  <p>{text}</p>\n</aside>'
def win(src, alt, cap):
    return f'<figure class="tile rise">\n  <img src="../assets/{src}" width="1080" height="552" loading="lazy" alt="{alt}">\n  <figcaption>{cap}</figcaption>\n</figure>'
def q(summary, body):
    return f"<details>\n  <summary>{summary}</summary>\n{body}\n</details>"

B = {}

B["index.html"] = [
("need", "What you need", """
<ul class="list">
  <li>A 64-bit PC with Windows 11. Windows 10 may work, but it has not been tried.</li>
  <li>Bluetooth on the PC. Pickup tells you if yours can't do what it needs, and a small Bluetooth 5 USB adapter should fix that.</li>
  <li>An iPhone. Nothing gets installed on it.</li>
</ul>"""),
("setup", "Set it up", """
<ol class="steps">
  <li>
    <p><b>Download Pickup and open it.</b> Get <code>Pickup_&lt;version&gt;_x64-setup.exe</code> from the <a href="{GET}">download page</a>.</p>
    <p>The installer isn't signed for Windows, so Windows may warn you. Click <b>More info</b>, then <b>Run anyway</b>.</p>
  </li>
  <li>
    <p><b>Close Phone Link.</b> The iPhone gives its texts to one app at a time. While Phone Link holds them, Pickup gets nothing.</p>
  </li>
  <li>
    <p><b>Pair.</b> On the iPhone, open <b>Settings</b>, then <b>Bluetooth</b>, and keep that page open. Pickup finds the phone. Press <b>Pair</b>, check that both show the same code, and tap <b>Allow</b> on the iPhone.</p>
    <figure class="shot rise">
      <picture>
        <source media="(max-width: 760px)" srcset="../assets/pair-phone.webp?v=2" width="920" height="620">
        <img src="../assets/pair.webp?v=2" width="1760" height="840" loading="lazy" alt="Pickup's first screen, Pair your iPhone, with a list of phones nearby and a Pair button.">
      </picture>
    </figure>
  </li>
  <li>
    <p><b>Turn on three switches on the iPhone.</b> Still in Bluetooth, tap the info button next to your PC's name.</p>
    <ul class="list">
      <li><b>Share System Notifications</b> brings notifications, calls and codes.</li>
      <li><b>Show Notifications</b> brings your texts.</li>
      <li><b>Sync Contacts</b> brings names, photos and the list of recent calls.</li>
    </ul>
    <p>Pickup shows each one as it comes on. The last two are optional, and Pickup reminds you while they're off.</p>
  </li>
</ol>
<p>That's it. When the tile at the top left says <b>Connected</b>, the next text or code you get shows up on the PC.</p>"""),
("know", "Good to know", """
<aside class="note">
  <ul class="list">
    <li>You pair once. Pickup reconnects by itself when the phone comes back, and when the PC wakes up.</li>
    <li>From the start you get messages, calls and sign-ins. Other apps stay on the iPhone until you <a href="messages.html#notifications">switch them on</a>.</li>
    <li>To see what a notification says, the iPhone has to show previews: <b>Settings</b>, <b>Notifications</b>, <b>Show Previews</b>, <b>Always</b>.</li>
    <li>After the iPhone restarts, nothing connects until you unlock it once.</li>
    <li>Closing the window keeps Pickup in the tray, so codes still come up.</li>
  </ul>
</aside>"""),
]

B["codes.html"] = [
("texted", "Codes a site texts you", """
<p>When a text with a code arrives, a small window opens on top of what you're doing. The code is already copied, and the window doesn't take the keyboard, so you can paste right away.</p>
""" + win("sign-in-code.webp", "Pickup's small sign-in window with a Cloudflare code, 482 193, and a Copy button.", "A sample code.") + """
<ul class="list">
  <li><b>Copy new codes for me</b> is on from the start. The code stays out of Windows' clipboard history and comes off the clipboard after 2 minutes, unless you copied something else since.</li>
  <li><b>Type the latest code</b>: click a sign-in box and press <b>Ctrl+Alt+V</b>. It uses codes from the last 10 minutes.</li>
  <li>The <b>Codes</b> page lists them all, and <b>Ctrl+Shift+C</b> copies the newest.</li>
  <li>Copying a code clears its notification on the phone.</li>
  <li>While you share your screen, Pickup covers the code until you press <b>Show</b>.</li>
</ul>"""),
("requests", "Approval requests", """
<p>A login request from an app like Duo comes up in the same window, with <b>Approve</b> and <b>Deny</b>. Only you can press them. Pickup never approves anything by itself, and no AI tool can.</p>
""" + win("sign-in-request.webp", "Pickup's sign-in window with a login request from Duo Mobile and the buttons Deny and Approve.", "A sample request.") + """
<p>If the iPhone offers those buttons over Bluetooth, Pickup uses them. If it doesn't, Pickup presses the button on the iPhone's own screen after you click it here. That way needs the <a href="iphone.html">screen link</a>, an unlocked iPhone and a phone set to English. If the phone asks for the number your browser shows, you type it in the window.</p>
""" + test("Answering a real request from the PC has not been seen working with a real phone. Until it has, keep the phone within reach for these.")),
("authenticator", "Authenticator codes", """
<p>Pickup can make the 6-digit codes an authenticator app makes, so the phone can stay in your pocket. It makes them on this PC, and only while your iPhone is connected.</p>
<ol class="steps">
  <li><p>Open <b>Settings</b>, then <b>Codes</b>, and add an account with the setup key or link the site gives you.</p></li>
  <li><p>Sign in on that site in Edge, Chrome, Firefox or Brave. When its code box gets the keyboard, the window comes up and the code is filled in.</p></li>
</ol>
""" + win("sign-in-auth.webp", "Pickup's sign-in window with an authenticator code for a Cloudflare account, 239 480, and a Fill in button.", "A sample account.") + """
<ul class="list">
  <li>Filling in can be turned off for each account. With two accounts on one site, you pick one.</li>
  <li>The keys are in one file, encrypted by Windows for your account on this PC. Another PC can't open it, so keep the accounts in your phone's app too.</li>
</ul>
""" + test("This worked in Edge and Chrome with made-up accounts, but not yet with a real phone nearby. Firefox and Brave have not been tried.")),
]

B["messages.html"] = [
("texts", "Texts", """
<p>A text shows in Pickup when the iPhone gets it, with the name and photo from your contacts. Type an answer and press <b>Enter</b>.</p>
<figure class="shot rise">
  <picture>
    <source media="(max-width: 760px)" srcset="../assets/app-phone.webp" width="1166" height="1280">
    <img src="../assets/app.webp?v=2" width="2360" height="1520" loading="lazy" alt="Pickup's window with the list of conversations and an open conversation with Zoe.">
  </picture>
  <figcaption>The people and numbers are made up.</figcaption>
</figure>
<ul class="list">
  <li>Reading a text here never sends a read receipt. It stays unread on the iPhone until you answer it or press <b>Mark read</b>.</li>
  <li>Pickup says what happened to a text you send: Sending, Sent, or Not sent with <b>Retry</b>.</li>
  <li>People you don't know wait in <b>Unknown senders</b> without a pop-up, unless the text has a code.</li>
  <li>The clock next to the box sends a text later.</li>
  <li>Suggested replies sit above the box and in notifications. They are picked on this PC. Write a few texts the way you'd send them under <b>Settings</b>, <b>Messages</b>, <b>How you text</b>, and they sound like you.</li>
</ul>
<p><b>Bring in old texts</b> under <b>Settings</b>, <b>Messages</b> reads an iPhone backup that is already on this PC and adds every text from it, yours too, with photos and videos.</p>
<aside class="note">
  <h3>What the iPhone keeps to itself</h3>
  <ul class="list">
    <li><b>Texts you type on the phone.</b> Only what you send from Pickup shows here.</li>
    <li><b>Pictures, stickers and videos.</b> You get a note that says to open it on your iPhone.</li>
    <li><b>Older texts.</b> You start with an empty or nearly empty list. Pickup keeps every text that comes in after you connect.</li>
    <li><b>Group chats.</b> They come in one sender at a time, so an answer goes to that one person.</li>
  </ul>
</aside>
"""),
("bar", "The bar at the top of your screen", """
<p>A slim bar sits on the top edge of your main screen. It has your iPhone's name, the signal of both lines, Wi-Fi, battery and Focus, and how many texts and missed calls wait. It is on from the start.</p>
<figure class="shot rise">
  <img src="../assets/desk-bar-card.webp?v=3" width="840" height="640" loading="lazy" alt="A dark bar at the top of a desktop with Robin's iPhone 15 Pro Max, signal bars, Wi-Fi, a battery at 82, 3 texts and 1 missed call. Under it a card lists both lines with their carriers, Wi-Fi, Focus, battery and what waits in Pickup, with an Open Pickup button.">
  <figcaption>From the design. The phone and the carriers are made up.</figcaption>
</figure>
<ul class="list">
  <li>Clicks go through it to what's under it.</li>
  <li>Hold the mouse still on it for half a second and a card opens: both lines with their carriers, Wi-Fi, Focus, battery, what waits, and how fresh all that is.</li>
  <li>With two lines, the bars are the first one and the dots under them the second.</li>
  <li>A charger, a Focus and the connection get a word for 2 seconds when they change. At 20% and under, the battery is red.</li>
  <li>It is dark or light as Windows is. It is gone while something fills the screen, and the card stays shut while others see your screen.</li>
  <li><b>What it shows</b> under <b>Settings</b>, <b>Notifications</b> turns each part on or off: Name, Focus, Signal, Wi-Fi, Battery, Texts, Missed calls and Status words.</li>
  <li>To switch it off, turn off <b>Always-on notch</b> under <b>Settings</b>, <b>Notifications</b>.</li>
</ul>
<aside class="note">
  <p>The bars, Wi-Fi and Focus need the <a href="iphone.html#setup">screen link</a> and the iPhone on the same Wi-Fi. Over Bluetooth alone the bar shows the name and the battery. What isn't known isn't shown.</p>
</aside>
"""),
("desktop", "Notifications on your desktop", """
<p>While Pickup isn't in front, a text, a call or a code drops in at the top of your screen, in the middle or on the right. It is Pickup's own notification, it grows out of the bar and goes back into it, and it comes while Pickup is in the tray too.</p>
<figure class="tile hangs wide rise">
  <img src="../assets/desk-text.webp" width="1000" height="360" loading="lazy" alt="A notification at the top of a desktop: a text from Dana Whitlock, three suggested replies, a reply box with a half-written answer and Mark read.">
  <figcaption>From the design. A made-up person.</figcaption>
</figure>
<ul class="list">
  <li>A text has a reply box, suggested replies and <b>Mark read</b>. Others have <b>Copy code</b>, <b>Call back</b> and <b>Clear</b> where they fit.</li>
  <li>It never takes the keyboard until you click into the reply box, and a reply you're writing stays.</li>
  <li>At most 3 come every 10 seconds. The rest arrive as one.</li>
  <li>What came while you were away or a film was on is summed up after.</li>
  <li><b>Show on your desktop</b> under <b>Settings</b>, <b>Notifications</b> turns them off. <b>Pop-ups</b>, bottom left in Pickup, is the same switch.</li>
</ul>"""),
("notifications", "Notifications", """
<p>Messages, calls and sign-ins always come through. Every other app stays on the iPhone until you switch it on under <b>Settings</b>, <b>Notifications</b>, <b>Apps that come through</b>.</p>
<ul class="list">
  <li>The bell at the top right lists what's waiting on your phone. The x on a row clears it on the iPhone too.</li>
  <li><b>Quiet</b>, quiet hours and focus mode hold the pop-ups back, not the notifications. Calls and codes still come through.</li>
  <li>While you share your screen, pop-ups name only the app, and names and texts in the window blur.</li>
</ul>"""),
("drop", "Drop: files between phone and PC", """
<p>Open <b>Drop</b> and scan its code with the phone's camera. A page opens in the phone's browser. There is nothing to install, and it works with an Android phone too.</p>
<dl class="rows">
  <div><dt>Phone to PC</dt><dd>Photos, videos and files, up to 8 GB each. They are saved in <b>Pictures</b>, in the folder <b>Wi-Fi Drop</b>.</dd></div>
  <div><dt>PC to phone</dt><dd>Drag files onto the window or choose them, up to 1 GB each. On the phone, tap <b>Get</b>.</dd></div>
  <div><dt>Text and links</dt><dd>Both ways. <b>This PC's clipboard</b> sends what you copied last.</dd></div>
</dl>
<p>Phone and PC have to be on the same Wi-Fi. The first time, Windows asks you once. Pickup then adds one firewall rule for itself and sets this Wi-Fi to Private. Everything is encrypted, nothing goes over the internet, and Drop turns itself off after 10 quiet minutes.</p>"""),
("music", "Music", """
<p>The bottom left shows what's playing on the iPhone, with the cover, Previous, Play, Next and volume. Your keyboard's media keys work too.</p>
<p>The sound stays on the iPhone. <b>Play iPhone audio on this PC</b> turns this PC into a Bluetooth speaker for it when you want that.</p>
""" + test("Drop and the music controls come from Tug, the app Pickup is built on, and have not been tested properly in Pickup.")),
]

B["calls.html"] = [
("on-pc", "Put the call on your PC", """
<p>With a small helper program, the call itself plays on the PC: you hear the other person from its speakers and talk into its microphone. You can answer, decline, mute, hang up and dial from Pickup.</p>
<h3>Before you start</h3>
<ul class="list">
  <li><b>Windows 11.</b> It doesn't work on anything older.</li>
  <li><b>Remove Phone Link from the PC.</b> Windows gives the phone's line to one app. Phone Link has to be removed, and nothing else is proven to be enough.</li>
  <li><b>Check one Windows update.</b> After update KB5135566 from December 2026, no app can carry an iPhone's call. Microsoft fixed it in <a href="https://support.microsoft.com/help/5143899">KB5143899</a>. That one is an optional update, so Windows doesn't install it by itself. After you install it, restart the PC.</li>
</ul>
<h3>Turn it on</h3>
<ol class="steps">
  <li><p>In Pickup, open <b>Settings</b>, then <b>Calls</b>, and press <b>Set up</b>.</p></li>
  <li><p>Press <b>Install Pickup Calls</b>.</p></li>
  <li><p>Press <b>Yes</b> in Windows' box. Windows may call the publisher unknown.</p></li>
</ol>
<figure class="tile hangs wide rise">
  <img src="../assets/desk-call.webp" width="1000" height="380" loading="lazy" alt="A call from Dana Whitlock at the top of a desktop, with the buttons Decline, Answer on this PC and Answer and record.">
  <figcaption>From the design. A made-up person. Answer and record is only there with <a href="crm.html">your own CRM</a> connected.</figcaption>
</figure>
<aside class="note">
  <h3>Why a second program</h3>
  <p>Windows gives a phone call's sound only to an app that is installed as a Windows package, and only to one such app per phone. Pickup isn't installed that way, so the call's sound goes through a small program that is. It comes with Pickup and is called <b>Pickup Calls</b>.</p>
  <p>Windows asks again each time Pickup Calls gets an update.</p>
</aside>
""" + test("A real call has played on the PC with sound both ways. Answering, muting and hanging up from the PC have not been checked one by one. Dialing, calling back and recording a call have not been seen working with a real phone.")),
("during", "During a call", """
<p>The call sits at the top of your screen and says who you're talking to and for how long. Open it for the switch that says where the call is.</p>
<dl class="rows">
  <div><dt>This PC or iPhone</dt><dd>Press <b>iPhone</b> to carry on with the phone at your ear. Press <b>This PC</b> to bring the call back.</dd></div>
  <div><dt>Mute</dt><dd>It says <b>Muted</b> while they can't hear you. While the call is on the iPhone, mute it there.</dd></div>
  <div><dt>End call</dt><dd>Hangs up.</dd></div>
  <div><dt>Record</dt><dd>Only there with <a href="crm.html#recording">your own CRM</a> connected. Nothing is recorded without that press.</dd></div>
</dl>
<h3>When a call comes to the PC</h3>
<p>Only when you ask for it: press <b>Answer</b> or <b>Record</b> in Pickup, use the switch, or choose the PC on the iPhone. Every other call stays on the phone.</p>"""),
("without", "Without the setup", """
<p>When your iPhone rings, a card drops from the top of Pickup with who it is, <b>Decline</b> and <b>Answer</b>. You then talk on the iPhone. <b>Enter</b> answers, and <b>Esc</b> hides the card while the phone keeps ringing.</p>
<p>The <b>Calls</b> page is the iPhone's own list of recent calls, with a filter for missed ones and a button to call back. It needs <b>Sync Contacts</b> switched on, from <a href="./">pairing</a>.</p>
<figure class="shot rise">
  <picture>
    <source media="(max-width: 760px)" srcset="../assets/calls-phone.webp?v=2" width="966" height="1280">
    <img src="../assets/calls.webp?v=2" width="2360" height="1520" loading="lazy" alt="Pickup's Calls page: recent calls grouped by day, missed ones in red, each with a button to call back.">
  </picture>
  <figcaption>Made-up people and numbers.</figcaption>
</figure>"""),
("limits", "Limits", """
<aside class="note">
  <ul class="list">
    <li><b>A Bluetooth headset on the PC.</b> While one is connected, Windows keeps calls on the phone. Other projects report this, and it has not been tried with Pickup.</li>
    <li><b>FaceTime and other apps' calls.</b> Pickup can only carry the iPhone's own phone calls.</li>
  </ul>
</aside>
"""),
]

B["iphone.html"] = [
("get", "What you get", """
<p>The <b>iPhone</b> page, after Calls in the menu, shows your phone's screen as live video. Click to tap, drag to swipe, and type on your keyboard. <b>Home</b>, <b>App switcher</b> and <b>Search</b> sit beside it, and <b>Own window</b> moves the phone into a small window of its own.</p>
<figure class="shot rise">
  <picture>
    <source media="(max-width: 760px)" srcset="../assets/iphone-page-phone.webp" width="960" height="1520">
    <img src="../assets/iphone-page.webp?v=2" width="2360" height="1520" loading="lazy" alt="Pickup's iPhone page before it starts. It says: unlock your iPhone and leave it unlocked, iOS shows its own sign on the phone the whole time, and keys go to the iPhone once you click it. Below is a Start button.">
  </picture>
  <figcaption>The page before you press Start.</figcaption>
</figure>
<ul class="list">
  <li>The phone has to be unlocked, and its own screen stays on while you use it here.</li>
  <li>iOS shows its own sign on the phone the whole time. It goes away when you leave the page.</li>
  <li>Keys go to the iPhone once you click it. <b>F6</b> steps out again.</li>
  <li>Only your own mouse and keyboard work here. An AI tool can't use this page.</li>
</ul>
""" + test("The live picture and scrolling by touch, on a real iPhone over Wi-Fi. Typing, paste, right click, the mouse wheel, the lock and volume buttons and Search have not been tried on a real phone yet.", "Proven so far")),
("need", "What you need", """
<ul class="list">
  <li>iOS 27 or later.</li>
  <li><a href="https://github.com/sachdevaethan5-prog/agent-iphone">agent-iphone</a>, a separate free program that does the talking to the phone. You download it separately. This is a changed version of minpeter's <a href="https://github.com/minpeter/agent-iphone">agent-iphone</a>, under the AGPL-3.0 license. The live picture on the iPhone page and the fast reading of a conversation need this one. The rest also works with the original.</li>
  <li>Phone and PC on the same Wi-Fi, and that Wi-Fi set to <b>Private network</b> in Windows. On a public network Pickup stays hidden.</li>
</ul>"""),
("setup", "Set up the screen link", """
<p><b>Settings</b>, <b>AI tools</b>, <b>Phone screen</b> shows which of these steps are done and what comes next.</p>
<ol class="steps">
  <li><p>Download agent-iphone from its <a href="https://github.com/sachdevaethan5-prog/agent-iphone/releases">releases page</a>, unzip it and choose it in Pickup.</p></li>
  <li><p>On the iPhone, turn on <b>Settings</b>, <b>Privacy &amp; Security</b>, <b>Developer Mode</b>. The phone restarts once.</p></li>
  <li><p>In Pickup, click <b>Pair without a cable</b>. The first time, press <b>Allow on this Wi-Fi</b> and then <b>Yes</b> in Windows' box. Pickup shows itself to the iPhone for 3 minutes at most.</p></li>
  <li><p>On the iPhone, unlocked and on the same Wi-Fi, open <b>Settings</b>, <b>Privacy &amp; Security</b>, <b>Developer Mode</b>, <b>Remote Device Pairing</b>. Tap your PC's name and type the code Pickup shows.</p></li>
  <li><p>Choose the folder with Apple's screen tools. Downloading them the first time still takes a cable, and Pickup says how.</p></li>
</ol>
""" + test("Pairing without a cable works against a made-up iPhone, not yet a real one. The cable way below has worked.") + """
<h3>With a cable instead</h3>
<p>For step 4, plug the iPhone in, tap <b>Trust</b>, and run this in a terminal:</p>
<pre tabindex="0"><code>agent-iphone connect pair</code></pre>
<p>After that the link runs over Wi-Fi while the phone is unlocked.</p>"""),
("limits", "Limits", """
<aside class="note">
  <ul class="list">
    <li><b>A locked phone.</b> Pickup can't unlock it and can't see its screen.</li>
    <li><b>Sound.</b> The picture comes through, the phone's sound doesn't.</li>
    <li><b>Hiding iOS's sign.</b> The phone always shows that its screen is in use.</li>
    <li><b>After the phone restarts.</b> Apple's screen tools have to be loaded again. Pickup should do that over Wi-Fi, which has not been proven yet.</li>
    <li><b>If the iPhone stops letting this PC in.</b> Do steps 3 and 4 again.</li>
  </ul>
</aside>"""),
]

B["ai.html"] = [
("connect", "Connect one", """
<ol class="steps">
  <li><p>In Pickup, open <b>Settings</b>, then <b>AI tools</b>, and turn on <b>Let AI tools use Pickup</b>.</p></li>
  <li><p>Copy the line for your tool. There is one for Claude Code, Codex, Cursor and VS Code.</p></li>
  <li><p>Paste it into a terminal, or into the tool's settings where it says so.</p></li>
</ol>
<p>Only programs on this PC, running as you, can connect. There is no door from the internet.</p>"""),
("switches", "A switch for each kind of access", """
<p>Texts and notifications, codes, phone status, files, music, sending, authenticator codes, seeing the phone's screen and using the phone each have their own switch. Codes, authenticator codes, music, sending and using the phone start switched off.</p>"""),
("can", "What it can do", """
<h3>Reads without asking, once its switch is on</h3>
<dl class="rows">
  <div><dt>Your newest sign-in code</dt><dd><code>get_latest_code</code></dd></div>
  <div><dt>A search of your texts</dt><dd><code>search_messages</code></dd></div>
  <div><dt>Who texted you, and a whole conversation</dt><dd><code>list_conversations</code> and <code>read_conversation</code></dd></div>
  <div><dt>Battery and connection</dt><dd><code>phone_status</code></dd></div>
  <div><dt>What is on the phone's screen</dt><dd><code>phone_screen</code>, with the <a href="iphone.html">screen link</a></dd></div>
</dl>
<p>Over Bluetooth, Pickup only has the texts people sent you. To read your side too, a tool can open one conversation you ask about on the phone's own screen and scroll through it (<code>read_conversation_on_phone</code>). The phone then marks it as read. A short conversation has been read this way. Long ones are not reliable yet.</p>
<h3>Asks you first</h3>
<dl class="rows">
  <div><dt>Sending a text or a file</dt><dd>Pickup shows which tool is asking and what it wants to send. It only goes out when you click <b>Send</b>.</dd></div>
  <div><dt>Tapping or typing on the phone</dt><dd>You see a picture of what it will press, or a list of the steps. It only happens when you click <b>Do it</b>.</dd></div>
</dl>
<p>The question comes down at the top of your screen, where calls and texts do, and you answer it there. If Pickup is the window you're in, it asks in there.</p>
<p>With <b>Tap and type without asking</b> on (Settings, AI tools, under <b>Use your phone</b>), taps, typing and opening apps don't ask. It starts switched off. What sends, buys, deletes or changes something still asks.</p>
<figure class="tile hangs ask rise">
  <img src="../assets/ai-asks.webp?v=2" width="840" height="538" loading="lazy" alt="Pickup asking: Claude Code, an AI tool, wants to text Zoe. The text is shown, with the buttons Don't send and Send.">
  <figcaption>A sample request.</figcaption>
</figure>
<p>On the phone's screen a tool can go home, scroll and open most apps by itself. Settings, Wallet, Mail, Messages and your bank need your click even for that.</p>
""" + test("Letting a tool tap or type after you click <b>Do it</b> has not been seen working with a real phone.")),
("never", "What it can never do", """
<aside class="note">
  <ul class="list">
    <li><b>Approve or deny a sign-in.</b> Pickup never gives a tool that button. You click it yourself.</li>
    <li><b>Touch a phone call.</b> A tool can't answer, dial, end or record one.</li>
    <li><b>Use the live iPhone page.</b> That page takes your own mouse and keyboard only.</li>
  </ul>
</aside>"""),
("watch", "Keep an eye on it", """
<ul class="list">
  <li><b>Connected tools</b> shows which tool used Pickup and when.</li>
  <li><b>Revoke access</b> cuts them all off at once.</li>
  <li>What a tool reads goes to the company that runs it. Only switch on what you are fine with sharing.</li>
</ul>"""),
]

B["crm.html"] = [
("what", "What this is", """
<p>A CRM is a program where you keep the people you deal with. If you have one on your PC, or write a small one, Pickup can tell it who is calling, how the call is going and what became of it. It can also call someone when you click their number there.</p>
<p>It only works with a program on the same PC. Pickup takes no other address, so calls, names and recordings never go to another computer from Pickup. What your CRM does with them is up to your CRM.</p>
""" + test("No real call has been recorded and handed to a CRM yet, and a call started from a CRM has only worked with a made-up phone line. The example below passes its own test with made-up calls.")),
("example", "Connect the example in 2 minutes", """
<p>The example is a working CRM in one Python file. You need <a href="https://www.python.org/downloads/">Python</a> 3.9 or later, and nothing else.</p>
<ol class="steps">
  <li>
    <p>Download <a href="{REPO}/blob/main/examples/local_crm.py"><code>local_crm.py</code></a> into a folder of its own.</p>
  </li>
  <li>
    <p>Open a terminal in that folder and start it:</p>
    <pre tabindex="0"><code>python local_crm.py</code></pre>
    <p>It answers with the address to use: <code>http://127.0.0.1:8765</code></p>
  </li>
  <li>
    <p>In Pickup, open <b>Settings</b>, then <b>Calls</b>. Under <b>Your CRM</b>, type that address and press <b>Connect</b>. When it says <b>Connected</b>, you're done.</p>
  </li>
  <li>
    <p>To give it people, put a file called <code>people.csv</code> beside it. One person per line: number, name, company.</p>
    <pre tabindex="0"><code>(555) 555-0142,Dana Whitlock,Oak Street Dental</code></pre>
  </li>
</ol>"""),
("lands", "What lands in it", """
<p>The example makes a folder called <code>calls</code> and puts every call in it.</p>
<dl class="rows">
  <div><dt>Every call</dt><dd>One small file with the number, the name, when it started and ended, whether it was answered, and the note you typed during the call.</dd></div>
  <div><dt>A recorded call</dt><dd>A sound file as well. You are on the left channel and the other person on the right, so a program that writes speech down never has to guess who is talking.</dd></div>
  <div><dt>While you talk</dt><dd>Every 2 seconds Pickup says how the call is going, so a CRM can show it live.</dd></div>
</dl>
<p>Pickup doesn't write calls down or sum them up. That is your CRM's job. If the CRM is closed when a call ends, Pickup keeps the call and hands it over when the CRM is open again.</p>
"""),
("recording", "What gets recorded", """
<p>Only the calls you choose. Without a press nothing is recorded, and no AI tool can start a recording.</p>
<dl class="rows">
  <div><dt>A call that rings</dt><dd>Press <b>Answer and record</b>. Pickup answers it, brings its sound to the PC and records it, in one press.</dd></div>
  <div><dt>A call that's running</dt><dd>Press <b>Record</b>. It does the same from there, also when you answered on the iPhone.</dd></div>
  <div><dt>A call you make</dt><dd>It starts recording when they answer.</dd></div>
  <div><dt>Someone in your CRM, or a call your CRM started</dt><dd>Pickup asks once when you're both on: <b>Record this call?</b> It records only if you press <b>Record</b>. Without an answer the question goes away after 20 seconds.</dd></div>
</dl>
<figure class="tile hangs wide rise">
  <img src="../assets/desk-record.webp" width="1000" height="280" loading="lazy" alt="A running call with Dana Whitlock at the top of a desktop. Under it the question Record this call?, with the buttons Record and Not now.">
  <figcaption>From the design. A made-up person.</figcaption>
</figure>
<p><b>Record</b> is there when a CRM is connected and <a href="calls.html">calls play on your PC</a>. If the sound can't come to the PC, you talk on the iPhone and Pickup says that it isn't recording.</p>
<p>Pickup deletes its own copy of a call once your CRM has saved it.</p>"""),
("calling", "Call someone from your CRM", """
<p>A <b>Call</b> button in your CRM can have the iPhone call somebody. Your CRM asks whether you want the sound on this PC or on the iPhone, and Pickup dials at once, without another question. The example has that button.</p>
<ul class="list">
  <li>During another call, or for an emergency number, Pickup calls nobody and says so.</li>
  <li>If the iPhone's line is still connecting, Pickup waits up to 15 seconds for it and then gives up. It never calls later than that.</li>
  <li>A CRM can also only bring up a number. Pickup then shows a card with that person, and calls when you press <b>Call</b> there.</li>
</ul>"""),
("own", "Build your own", """
<p>Any program that answers a few web requests can be the CRM. Every request, every answer, the buttons a CRM can press during a call and the link that starts one are in the <a href="{REPO}/blob/main/docs/CRM.md">CRM reference on GitHub</a>.</p>"""),
]

B["privacy.html"] = [
("stays", "What stays on your PC", r"""
<dl class="rows">
  <div><dt>Texts, calls, notifications and contacts</dt><dd>In a database in your Windows profile: <code>%APPDATA%\io.github.sachdevaethan5-prog.pickup</code></dd></div>
  <div><dt>Files from Drop</dt><dd>In <b>Pictures</b>, in the folder <b>Wi-Fi Drop</b>.</dd></div>
  <div><dt>Authenticator keys</dt><dd>In one file, encrypted by Windows for your account on this PC.</dd></div>
  <div><dt>What Pickup reads from the phone's screen</dt><dd>Not kept.</dd></div>
  <div><dt>Calls handed to your CRM</dt><dd>Only to a program on this PC. Pickup takes no other address. A call is recorded only when you press <b>Record</b>, and Pickup deletes its copy once your CRM has saved it.</dd></div>
  <div><dt>Logs</dt><dd>Connection events and errors. Never the words of a text or a name.</dd></div>
</dl>
<p>Nothing is sent to the people who make Pickup. There are no analytics and no crash reports.</p>"""),
("online", "What goes online", """
<p>Each of these only happens for a feature you use.</p>
<dl class="rows">
  <div><dt>App icons</dt><dd>Apple's public App Store gets the app's ID, once per app. There is a switch under <b>Settings</b>, <b>Privacy</b>.</dd></div>
  <div><dt>Album art</dt><dd>Apple's music catalog gets the artist and album name. It has a switch in the same place.</dd></div>
  <div><dt>Voice typing</dt><dd>Off until you turn it on. Two of its three engines download a speech model once from Hugging Face. Your voice never leaves the PC.</dd></div>
  <div><dt>The iPhone's screen</dt><dd>Once you set it up, Apple signs its screen tools for your iPhone, and gets the phone's chip and ID for that. Nothing that's on the screen.</dd></div>
  <div><dt>Updates</dt><dd>Pickup updates itself. The check asks GitHub for the newest version and nothing else.</dd></div>
  <div><dt>AI tools</dt><dd>What a tool reads through Pickup goes to the company that runs that tool. It's off until you <a href="ai.html">turn it on</a>.</dd></div>
</dl>"""),
("delete", "Delete it", r"""
<ul class="list">
  <li><b>Settings</b>, <b>Privacy</b>, <b>Clear history</b> deletes the texts, calls and notifications Pickup saved. The iPhone keeps its own.</li>
  <li>To remove everything, uninstall Pickup and delete its two folders: <code>%APPDATA%\io.github.sachdevaethan5-prog.pickup</code> and <code>%LOCALAPPDATA%\io.github.sachdevaethan5-prog.pickup</code></li>
  <li>To make the iPhone forget this PC, open <b>Settings</b>, <b>Bluetooth</b> on the phone, tap the info button next to the PC and choose <b>Forget This Device</b>.</li>
</ul>"""),
("policy", "The full policy", """
<p>Every folder and every request, in detail, is in the <a href="{REPO}/blob/main/docs/PRIVACY.md">privacy policy on GitHub</a>.</p>"""),
]

B["help.html"] = [
("pairing", "Installing and pairing", "\n".join([
    q("Windows warns me about the installer", "  <p>The installer isn't signed for Windows. Click <b>More info</b>, then <b>Run anyway</b>.</p>"),
    q("My iPhone doesn't show up to pair", "  <p>Keep <b>Settings</b>, <b>Bluetooth</b> open on the iPhone while Pickup looks. Check that Bluetooth is on in Windows and that <b>Visible</b>, bottom left in Pickup, is on.</p>\n  <p>If Pickup says this PC's Bluetooth can't do it, a small Bluetooth 5 USB adapter should fix that.</p>"),
    q("Pickup says my iPhone forgot this PC", "  <p>Press <b>Pair again</b>. If Windows still has an iPhone from before, Pickup offers it with <b>Use</b> and <b>Remove</b>. Use it if the phone still knows this PC. If not, remove it and pair fresh.</p>"),
    q("It says Unlock your iPhone", "  <p>Unlock the phone once. After an iPhone restarts, it shares nothing until it has been unlocked.</p>"),
])),
("texts", "Texts and notifications", "\n".join([
    q("It's connected, but no texts arrive", "  <p>Close Phone Link, which holds the texts while it runs. Then check <b>Show Notifications</b> on the iPhone: <b>Settings</b>, <b>Bluetooth</b>, the info button next to your PC.</p>\n  <p><b>Settings</b>, <b>iPhone</b>, <b>What's connected</b> in Pickup has a line for each part and how to fix it.</p>"),
    q("Notifications come without their text", "  <p>On the iPhone, set <b>Settings</b>, <b>Notifications</b>, <b>Show Previews</b> to <b>Always</b>.</p>"),
    q("An app's notifications don't come", "  <p>Only messages, calls and sign-ins come by themselves. Switch the app on under <b>Settings</b>, <b>Notifications</b>, <b>Apps that come through</b>.</p>"),
    q("I can't see texts I sent from the phone, or pictures", "  <p>The iPhone doesn't share those over Bluetooth. <b>Bring in old texts</b> under <b>Settings</b>, <b>Messages</b> can read them from an iPhone backup on this PC.</p>"),
    q("Nothing drops in on my desktop", "  <p>Check that <b>Pop-ups</b>, bottom left, is on and <b>Quiet</b> is off. Notifications come at the top of the screen while Pickup's window isn't in front.</p>"),
    q("The bar only shows the name and the battery", "  <p>The bars, Wi-Fi and Focus need the <a href=\"iphone.html#setup\">screen link</a> and the iPhone on the same Wi-Fi as the PC.</p>"),
])),
("drop", "Drop", "\n".join([
    q("The page doesn't open on my phone", "  <p>Phone and PC have to be on the same Wi-Fi. Say yes when Windows asks the first time, and turn off a VPN on the phone or the PC. After 30 seconds without a phone, Drop shows more help.</p>"),
])),
("calls", "Calls", "\n".join([
    q("Calls stay on the phone", "  <p>That is how it should be, unless you press <b>Answer</b> or <b>Record</b> in Pickup. Move one over with the switch <b>This PC</b>.</p>\n  <p>If it never works: you need Windows 11, Phone Link has to be removed, and a Bluetooth headset connected to the PC keeps calls on the phone. If your Windows has update KB5135566 from December 2026, install <a href=\"https://support.microsoft.com/help/5143899\">KB5143899</a>, which fixes it, and restart the PC.</p>"),
    q("Windows asks about Pickup Calls again", "  <p>That is expected. Windows asks each time Pickup Calls gets an update. Press <b>Yes</b>. Windows may call the publisher unknown.</p>"),
    q("The call back button does nothing", "  <p>Calling back is for a missed call that is still in the phone's notifications. It has not been seen working with a real phone yet. Calling anyone else needs <b>Call from Pickup</b> under <b>Settings</b>, <b>iPhone</b>, which is still experimental.</p>"),
])),
("screen", "The iPhone's screen", "\n".join([
    q("The iPhone page shows nothing", "  <p>Unlock the phone and keep it on the same Wi-Fi as the PC. <b>Settings</b>, <b>AI tools</b>, <b>Phone screen</b> shows which step is missing.</p>\n  <p>If the phone stopped letting this PC in, pair again: steps 3 and 4 of <a href=\"iphone.html#setup\">the setup</a>.</p>"),
])),
("stuck", "Still stuck", """
<p>Use <b>Settings</b>, <b>About</b>, <b>Report a problem</b>. It copies what Pickup logged, with names, numbers and messages taken out, and opens a report on GitHub for you to read before you send it.</p>
<aside class="note test">
  <p>Never put real texts, names or numbers in a report. It is public.</p>
</aside>"""),
]

CUR = ' aria-current="page"'
def href(g): return "./" if g == "index.html" else g

def groups(f, indent):
    out = []
    for name, fs in GROUPS:
        items = "\n".join(f'{indent}    <li><a class="rail-link" href="{href(g)}"{CUR if g == f else ""}><span class="long">{P[g][0]}</span><span class="short">{P[g][1]}</span></a></li>' for g in fs)
        out.append(f'{indent}<div class="rail-group">\n{indent}  <p>{name}</p>\n{indent}  <ul>\n{items}\n{indent}  </ul>\n{indent}</div>')
    return "\n".join(out)

def page(f):
    name, short, title, desc, lede = P[f]
    i = ORDER.index(f)
    group = next(n for n, fs in GROUPS if f in fs)
    url = BASE + "docs/" + ("" if f == "index.html" else f)
    full = f"{title} | Pickup docs"
    e = html.escape
    secs = "\n\n".join(f'<section id="{sid}" aria-labelledby="h-{sid}">\n<h2 id="h-{sid}">{t}</h2>\n{body.strip()}\n</section>' for sid, t, body in B[f])
    secs = secs.replace("{GET}", GET).replace("{REPO}", REPO)
    toc = "\n".join(f'        <li><a href="#{sid}">{t}</a></li>' for sid, t, _ in B[f])
    prev = (f'  <a class="back" href="{href(ORDER[i-1])}"><span>Before</span><strong>{P[ORDER[i-1]][0]}</strong></a>\n' if i else "")
    nxt = (f'  <a class="fwd" href="{href(ORDER[i+1])}"><span>Next</span><strong>{P[ORDER[i+1]][0]}</strong></a>' if i + 1 < len(ORDER)
           else f'  <a class="fwd" href="{GET}"><span>That\'s all of it</span><strong>Download Pickup</strong></a>')
    return f"""<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{e(full)}</title>
<meta name="description" content="{e(desc)}">
<meta name="theme-color" content="#FFF4DF">
<link rel="canonical" href="{url}">
<link rel="icon" type="image/svg+xml" href="../assets/icon.svg">
<meta property="og:type" content="article">
<meta property="og:title" content="{e(full)}">
<meta property="og:description" content="{e(desc)}">
<meta property="og:url" content="{url}">
<meta property="og:image" content="{BASE}assets/social-preview.png">
<meta property="og:image:width" content="1280">
<meta property="og:image:height" content="640">
<meta property="og:image:alt" content="The Pickup logo, a phone with a stem and a leaf, next to the words: Texts, calls and sign-in codes from your iPhone, on Windows.">
<meta name="twitter:card" content="summary_large_image">
<link rel="preload" href="../assets/fonts/bricolage-grotesque-latin-800-normal.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="../assets/site.css">
<script src="../assets/site.js" defer></script>
</head>
<body class="docs">
<a class="skip" href="#main">Skip to the page</a>

<header class="notch">
  <a class="notch-name" href="../" aria-label="Pickup, front page">
    <img src="../assets/icon.svg" alt="" width="28" height="28">
    <span>Pickup</span>
  </a>
  <nav aria-label="Site">
    <a class="notch-link" href="./"{CUR if f == "index.html" else ""}>Docs</a>
    <a class="notch-get" href="{GET}">Download</a>
  </nav>
</header>

<div class="shell">

<!-- The page list. Beside the text on a wide screen, one row under the notch on a narrow one. -->
<nav class="rail" aria-label="Docs pages">
  <div class="rail-in">
    <a class="rail-tile" href="./"><strong>Pickup docs</strong><span>Set it up, use it, fix it.</span></a>
    <div class="rail-list">
{groups(f, "      ")}
    </div>
  </div>
</nav>

<main id="main" class="page">
  <header class="page-head">
    <p class="kicker">{group}</p>
    <h1>{title}</h1>
    <p class="lede">{lede}</p>
  </header>

  <details class="toc-fold">
    <summary>On this page</summary>
    <ol>
{toc}
    </ol>
  </details>

  <div class="doc">
{secs}
  </div>

  <div>
  <nav class="turn" aria-label="Before and next">
  {prev.strip()}
{nxt}
  </nav>
  <nav class="all-pages" aria-label="All docs pages">
{groups(f, "    ")}
  </nav>
  </div>

  <nav class="toc" aria-label="On this page">
    <p>On this page</p>
    <div class="toc-list">
      <span class="toc-mark"></span>
      <ol>
{toc}
      </ol>
    </div>
  </nav>
</main>

</div>

<footer class="foot on-bark">
  <div class="wrap foot-grid">
    <p class="foot-name"><img src="../assets/icon.svg" alt="" width="32" height="32"> Pickup</p>
    <p>Made by Ethan Sachdeva. <a href="{REPO}">GitHub</a></p>
    <p>Built on <a href="https://github.com/Davenee12/tug">Tug</a>, MIT licensed.</p>
    <p class="small">iPhone, iMessage, Windows, Phone Link, Duo and the other names on this page belong to their owners. Pickup is not made or approved by Apple, Microsoft, Duo or Anthropic.</p>
  </div>
</footer>
</body>
</html>
"""

os.makedirs(OUT, exist_ok=True)
for f in ORDER:
    open(os.path.join(OUT, f), "w", encoding="utf-8", newline="\n").write(page(f))
print("wrote", len(ORDER))
