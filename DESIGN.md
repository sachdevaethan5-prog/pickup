# Design

How Pickup looks and why. Tokens live in `src/style.css` (the phone's Drop page has its own copy in `src/tugboat-page/page.css`).

## Direction

- **Mode:** a tool, open all day next to an iPhone. Reading a text and copying a code come first. Messages opens first.
- **Thesis:** the logo is alive. The tomato tile with the phone hanging from its stem is not a picture in a corner, it is the iPhone: it sits at the top of the left panel and shows how the phone is doing. The category default it refuses is the grey window with one accent.
- **Two places, two jobs.** The **phone panel** (left, always in view) is how the phone is: its name, model, battery, what is coming through, the switches, the music. The **notch** (top centre) is what is happening right now: a call, a code, a transfer, a text, a new song. Nothing is said in both.
- **At home next to iMessage, never a copy of it:** no Apple artwork, icons or font files. The only phone drawn is ours.
- **Not the app it was built on:** no black column, no cream page, no serif, no outlined pills, no cards with long explanations.

## Colour

Bark is the ink, cream is the phone's side of the window, tomato is the phone itself. Every neutral leans the same warm way.

| Role | Light | Dark |
|---|---|---|
| Reading surface (`canvas`) | `#fffdf9` | `#1a1312` |
| The phone panel and top strip (`rail`) | `#fdf0da` | `#241715` |
| Behind groups of rows (`page`) | `#f9f3e8` | `#1a1312` |
| Groups, cards (`raised`) | `#ffffff` | `#281c1a` |
| Ink | `#2b1614` (bark) | `#fff4df` (cream) |
| Quiet text (`muted`) | `#6f5b55` | `#b8a598` |
| The phone tile, here | `#f04a32` tomato, bark text | the same |
| The phone tile, away | `#5a3a34`, cream text | the same |
| The notch, its sheets, the music card, the sign-in window | `#2b1614` | `#2b1614` with a `#6b4842` edge |
| The main action, unread | `#cf3a24` | `#cf3a24` |
| Leaf: connected, switched on, charging | `#3f9a4b` | `#3f9a4b` |

- The brand tomato `#F04A32` carries bark text (4.7:1), never white. Buttons use the darker tomato so white text passes 4.5:1.
- People and apps without a picture get one of six fills (`tone-1` to `tone-6`), all dark enough for cream letters, chosen from the name so a person keeps their colour.
- The `bark` utility renames the colour tokens inside it, so any control dropped in needs nothing of its own.
- One filled tomato button per screen. Answer and Approve are green, Decline is red.
- Blue and green bubbles mean iMessage and text. They are not decoration.

## Type

Segoe UI Variable, then Inter. 13 and 14 px in the app, 12 px for quiet text, nothing smaller. Weights 400, 500, 600. Page titles are 22 px. Two numbers are allowed to be big: the battery on the phone tile (26 px) and a sign-in code (`digits`, 28 px, and 40 px for the newest one in Codes).

## The phone panel (`PhonePanel.vue`)

Top to bottom, 252 px wide, on every screen once a phone is paired (in a window under 900 px it is the rail, see "Beside another window"):

1. **The tile.** The logo's phone hangs from the top edge by its stalk (`PhoneArt` with `hang`). Its screen is a battery: dark where it is empty, cream as far as the charge goes, so 9% looks like 9%. Press it for iPhone settings.
   - Here: tomato tile, the level in cream and as a number. On the tile the leaf is bark, as in the logo, because green on tomato can't be told apart. Everywhere else a connected phone has a green leaf.
   - Low (20% and under, the level Pickup first warns at): "Low battery" with a warning sign, and the number turns into a bark block with cream digits.
   - Charging: the fill turns leaf green with a cream bolt, inside the bark frame, never straight on the tomato. The phone only reports its level, so this is read from the level going up (`chargingAfter` in `lib/battery.ts`).
   - A text lands, or the phone comes back: it swings once on its stalk.
   - Ringing: it keeps swinging until the call is dealt with.
   - Away, forgotten, Bluetooth off: the tile goes dark, the leaf fades, and the line under it says what to do, with the one button that fixes it. Forgotten is just the tile's own line and a full-width **Pair again**. The reply box says the same sentence (`connectionSentence`) and never sends people to Settings for it.
2. **What is coming through:** Notifications, Texts, Calls, each with a green square (on), a hollow one (off on the phone) or a grey one (not known yet). The same answers as Settings › iPhone.
3. **The six places:** Messages, Calls, iPhone, Codes, Drop, Settings. The one you are in is a raised cream row with a tomato icon. iPhone has a green square and "Live" at its right for as long as the phone's picture is on this PC, on its page or in its own window.
4. **The quick switches:** three rounded squares. Pop-ups (on your desktop) and Visible (Visible to iPhone) are leaf green when on. Quiet (Do not disturb) is not green when on: it turns to ink with a filled moon, and Pop-ups next to it becomes "Held back", a pale green square with a crossed-out bell, because Quiet mutes it.
5. **The music** (`NowPlayingCard.vue`, `lib/lastSong.ts`): the foot of the panel is the player, always. It is never a way into anything else and it never leaves a hole.
   - Playing: the cover as large as the room allows, the song, the line it has got to, previous, play or pause in a cream circle, next, and the volume.
   - At rest: the same player with the last song this PC saw (kept in `pickup.music.last`), its cover stepped back to 55%, an empty line, previous and next greyed. Play is the one thing to press and it starts music on the phone. If the phone takes the press and nothing starts, a notice says to start a song on the iPhone once.
   - Before any song was ever seen: Pickup's own record (bark grooves, a tomato label), "Nothing playing" and "Press play to start your music". The record also stands in for any song without a cover.
   - It goes by the room it has, not by the window (a container query on `np-room`). 340 px and up it is the tall player with the square cover, at most 396 px high and at the foot. Under that it is one card with a small cover beside the song. Under 142 px the volume goes. At 960 by 600 it is the small card and nothing scrolls. In a window lower than 600 px it steps aside, so the places and the switches fit.
   - It is bark in both themes, with the cover washed across it while there is one.

It scrolls if the window is ever too short. At 960 by 480 and at the smallest window (420 by 480) everything fits without scrolling.

## Beside another window (`lib/layout.ts`, the `two:` and `wide:` variants in `style.css`)

Pickup gets snapped to half, a third or a quarter of the screen. Two widths decide everything, on every page, and the window goes down to 420 by 480.

- **900 px and up (`wide`):** the whole phone panel, as above.
- **Under 900 px: the rail.** The panel is 64 px of icons with the same things in the same order: the tile (the phone hanging, the battery as a number under it), three squares for what is coming through, the six places (unread as a tomato badge on Messages, a green square for Drop on and iPhone live), the three switches, and the music as its cover and the play button. Every icon says its name when pointed at. Search in the top strip is its icon alone.
- **700 px and up (`two`):** Messages shows the list and the conversation side by side.
- **Under 700 px: one at a time.** Messages opens on the list. Choosing a conversation fills the page, and the arrow at its top left goes back to the list, like Settings. Nothing is opened (or marked read) behind the list. Drop and setting up stack into one column, a notification's chips go on a line under its words, Copy on a code is its icon, and the notch hangs between the rail and the top strip's buttons.
- Sheets and cards that come down from the top never get wider than the window.

## The iPhone page (`PhonePage.vue`, `LiveScreen.vue`, `lib/liveLook.ts`)

The third place in the menu. The phone is live inside Pickup's own window, on the whole area right of the panel. Ctrl+K "Open my iPhone" goes here too.

- **It is the logo's phone at full size.** It hangs from the top of the page by its stalk, with the stem on its frame and a leaf that is green while the picture is live and grey while it isn't. The frame is 8 px of bark, and a lighter bark (`#96655c`) on the dark page, where bark would vanish. The iPhone's screen sits in the frame with its own corners (`cornerShare`).
- **As big as fits** (`stageFit`): the picture keeps the phone's shape and takes the page's height, or its width when the phone is turned. A phone that doesn't reach the foot of the page hangs lower, on a longer stalk.
- **The space beside it holds its buttons and nothing else:** Home, App switcher and Search in the menu's own row style, at the top beside the phone. At the foot of that column one quiet line says where the keys go, and under it is "Own window". The rest stays empty on purpose. When the phone is turned, or the page is narrow, the buttons are one row of icons in the middle under the phone, with the line below them.
- **The mouse is a finger:** a small see-through round pointer that turns tomato and smaller while it presses, and leaves one ring where it tapped. Click is a tap, hold or right click a long press, the wheel scrolls, the mouse's Back button goes back.
- **Keys go to the phone only while it has the focus.** Click it or tab to it: the screen's edge turns into a tomato line and the line beside it says "Keys go to your iPhone. F6 steps out." F6 goes to the buttons, F6 or Esc there goes back, and a click anywhere beside the phone gives the keys back. Pressing one of its buttons with the mouse leaves the keys on the phone. Pickup keeps Ctrl+K, Ctrl+comma, Ctrl+Shift+C and the zoom keys for itself (`pageKey`); Ctrl+1, 2, 3 are Home, App switcher and Search.
- **Every state is a title and one line** (`LIVE_WORDS`) in the phone's own screen, over the last picture dimmed to 78% bark so it is readable on any screen. With no picture yet, or while the screen is being shared, the screen is solid bark. One button at most, and only where pressing it can help. The phone's buttons are greyed while there is no live picture.
- **Before the first use** the screen says once what will happen: the iPhone has to be unlocked, its own screen stays on, iOS shows its own sign the whole time, and where the keys go. Then Start.
- **The picture runs only while the page is in sight.** Leaving the page, or hiding Pickup's window, stops it. Coming back starts it again by itself.
- **A small phone** (a low window, a big zoom): its words get tighter, and past that they scroll inside the screen. Nothing is cut off.

## Its own window (`src/live/LiveWindow.vue`)

"Own window" on the page takes the phone out into a window that is only the phone: its shape, its corners, no title bar, the picture edge to edge. It is the same screen (`LiveScreen`), one phone at a time. While it is out, the phone on the page is empty and says "In its own window", with **Bring it back here** and **Show the window**, and the menu still says Live. Closing that window brings the phone back to the page. The two windows talk over `LIVE_CHANNEL`.

- **Pickup's bar is the notch.** A small bark tab that drops out of the top middle when the mouse comes within 40 px of the top edge, and goes back up when it leaves. It lies over the picture, so the picture never moves. In it: a grip to drag the window (double click for the normal size), Home, App switcher, Keep on top, Close. It never drops into a drag that began on the phone, and it stays down whenever there is no live picture, so the window can always be moved and closed.
- **Keys:** the window keeps only Ctrl+1, 2, 3, Ctrl+Plus, Minus, 0 (bigger, smaller, normal), F6 and paste. F6 moves between the phone and the bar; Esc in the bar goes back. The bar says so once ("Keys go to your iPhone. F6 moves here.") each time the keyboard arrives.
- **Without a picture** the logo's phone hangs from the bar over solid bark. On the page it doesn't, because there the frame is that phone.
- **Size:** always the phone's shape. The bottom corners resize it, Ctrl+Plus and Minus step it, and when the phone turns the window turns around its own middle and stays on the screen (`turnWindow`).

## Asking before Windows does (`NetworkAccess.vue`, `lib/networkAccess.ts`)

Drop and "Pair without a cable" need Windows to let the phone reach this PC. Windows' own box never comes out of nowhere: Pickup asks first, in the place the feature would have started (Drop's "Your phone" group, the pairing row in Settings), and one press there brings up Windows' box once.

- **It is not a warning.** No warning sign, no red or yellow, the usual type and the usual tomato button. A title, one line on what it's for, then the Wi-Fi's name in a quiet inset with "Do this on your own Wi-Fi only."
- **It says what comes next, in small lines:** what the one press does (only what is still missing), what Windows will show, and that Windows may call the publisher unknown for now. The button carries a small shield, as Windows' own buttons do when its box follows.
- **States:** asking, waiting for Windows (the button waits with a spinner, the line says where the box may be hiding), "Nothing changed" after a No with **Ask again**, "Windows couldn't do that" with **Try again** and **Open Windows settings**. An account that isn't an administrator is told that somebody has to type a password. After a yes the card is gone and the feature goes on by itself.
- The Wi-Fi inset stays through every state, so the card keeps its place.

## The installer (`src-tauri/windows/installer-sidebar.bmp`, `installer-header.bmp`)

The first thing people see is the tile: tomato, the logo's phone hanging from the top edge with its bark leaf, and the word Pickup in bark. The sidebar is 164 by 314, the header 150 by 57, both 24-bit BMP, wired up under `bundle.windows.nsis`.

## The notch (`Notch.vue`, `lib/notch.ts`)

- While nothing is happening there is no notch at all, on any screen. Quiet shows in the panel's switches, not here.
- It drops out of the top edge (`animate-hang-in`: slides down in 420 ms and lands with a small stretch), stays for its moment, and goes back up (`animate-hang-out`, 180 ms). The call card and every sheet come down the same way.
- It comes down for one thing, most urgent first: a ringing call (`IncomingCall`), a fresh code with Copy, a Drop transfer, a text that just came in (press to open it), a song that just started. A text and a song stay for 8 seconds.
- Anything Pickup has to ask (pairing, sending a text, updating, a call) comes down out of the same place as a bark sheet. Search, new message and the backup steps are the same shape in the surface colour.

## A question on the desktop (`src/desktop/Ask.vue`)

When an AI tool wants to text someone, send files or touch the iPhone while Pickup isn't in front, the question hangs from the bar on the desktop, 400 px wide like the rows there, in the bar's gray. Pickup's own window keeps its sheet (`ToolConfirmCard.vue`).

- **Top to bottom:** who asks (12 px, quiet), what (16 px, the one heavy line), then exactly what: the whole message, every file with its folder, every step, what is typed. A long one scrolls in its box and a yellow line says so.
- **The phone's screen twice.** Whole and small at the left (200 px high), dimmed except the spot, for where. Beside it the spot close up at about the phone's own size, for what is written on it. The ring is always the same yellow with a dark line, so it shows on any screen.
- **Two equal buttons, no on the left, yes on the right, always.** Yes is the Windows accent, the only colour in the card. While a press would still do nothing it is gray and fills from the left for 1.5 seconds, and starts over when a call comes or goes above it.
- **One quiet line over the buttons** counts down: "Closes in 1:52 without doing it."
- **Screen shared:** an eye with a line through it, "An AI tool asks something", and Don't do it beside Show it. Nothing of the question is drawn until Show it.
- A call stays above it. Texts and codes come under it.

## Shapes and layout

- Things that hang from the top edge: square above, 20 px corners below. The tile and the music card 16 px, groups 12 px, rows and switches 10 px, controls 6 to 8 px.
- The content sits on the canvas with one rounded corner against the panel.
- The iPhone page has no title and no column: the phone is the page.
- Pages of their own (Calls, Codes, Drop, Settings, Notifications) put the title and the content in one column (`page-head`, `page-col`), so they line up at any width. Rows sit in `panel-rows` groups on the page colour: Calls and Notifications a card a day, Codes one card. A card never touches the window edge: it sits inside `page-col`, which keeps the title's side padding. A long list (the apps in Settings › Notifications) makes the page scroll, never a box inside it.
- Calls are grouped by day. Codes are one list, the newest working one largest (`code-row`, `code-row-fresh`).
- Row actions that aren't the main one appear when the row is pointed at or has focus.
- Empty screens (`EmptyState`): the tomato phone hanging from the top of the page, a title, one line on what to do.
- First run: setting up the iPhone has the window to itself. No panel, search or bell until a phone is paired.

## Motion

150 to 250 ms for controls, one curve (`cubic-bezier(0.22, 1, 0.36, 1)`), transform and opacity. The tile changes colour over 500 ms and the battery settles over 600 ms. Nothing moves while nothing happens: the notch drops in and goes back up, the leaf on the iPhone page turns green over 400 ms when the picture arrives, and the only loops are the phone swinging and the ring around the caller while a call rings, and a spinner while connecting. All of it is off with reduced motion.

## Words

Short and plain. Say what to do next. No dashes. Pickup, never the old name. Shortcuts are written with plus signs: Ctrl+Shift+C.

## Lift pass, what was done

Scale jump (battery, the newest code, the phone as big as its page), colour committed to areas (cream panel, tomato tile, bark music card), chrome cut (the Pickup word and mark left the top bar, the notch's drop-down is gone), density with hierarchy (page titles, day groups), one moment (the swing).

## The sign-in window (`SignInCard.vue`)

Bark in both themes, on purpose: it comes up over other apps. A texted code shows its sender's letter (Cloudflare is C), not the Messages app. A request to approve has its question at 15 px filling the room between who asks and the two buttons; Approve is green.

## The website (`site/`)

A front page and the docs under it, plain HTML and CSS, with one small script of our own (`site/assets/site.js`) for motion. Everything reads and works without it. The front page sells one thing: download for Windows.

- **Mode:** persuade. Arrives from a post, mostly on a phone.
- **Thesis:** the page is the social picture come alive. Flat tomato, cream lettering, the logo's phone hanging from the top of the page by its stem. The default it refuses is the white software page with three icon cards.
- **Signature:** the notch. The page's own menu is the app's dark pill at the top centre, square above and round below, with the download in it.
- **Colour:** tomato, cream and bark, the three in the logo, plus near white to read on. No other colour is in the stylesheet. Tomato for the opening and the close, cream for the sign-in window, AI tools and how it connects, bark for texts, calls and the iPhone's screen, near white for what it can't do and questions. Bark text everywhere except on bark. Cream on tomato is for the big lettering only. Any green on a page is inside a picture of the app.
- **Type:** Bricolage Grotesque, the wordmark's face, at 400, 600 and 800, served from `site/assets/fonts`. Monospace only for the real tool names.
- **Pictures:** the real app with its sample data, taken from the dev server. What lives on the desktop (the bar, its notifications, a call) is cut from the pages in `design/`, with made-up people, and says "From the design". A phone gets its own pictures, taken closer in, so their words stay readable. Nothing is drawn to look like a screen.
- **Shapes:** rules instead of cards. Buttons use the app's 10 px corner.
- **Words:** only what the code does. What is not proven on a real phone yet is said on the docs page it belongs to, in a card that starts "Not tested yet" or "Proven so far".

### Motion on the site

It shows the app working. Transform and opacity only, everything runs once, nothing loops. With reduced motion, or without the script, each piece is in its finished place from the start.

- **The window in the hero is a scene.** The picture is the app at rest with a song in its notch (`window.webp`). Two pieces cut from the app itself lie over it (`notch-code.webp`, `notch-call.webp`) and drop from the window's top edge: a sign-in code, then a call over it, then the call goes and the code stays. About 7 seconds, once, when the window's top is in view. "Play it again" sits in the caption. On a phone only the code drops, because the call card is wider than the cut of the window.
- **The hanging phone** swings once on load, again when the call rings in the scene, and when the pointer touches it.
- **The page's notch** drops in from the top edge on the front page.
- **Arrivals,** each the way it happens in the app: whole windows are set down with a slight turn, sign-in windows rise, notch cards (the call, the AI request) drop from above, lines come in from the side one after another.
- **Folds** (questions, help) open softly.
- **Docs:** pictures rise once, the tomato marker beside "On this page" slides to the section you are in, and between pages only the dark marker in the page list moves (a cross-page view transition). Text never waits.

### The docs (`site/docs/`)

Nine pages, laid out like the app's own window: the page list is the left pane with a tomato tile on top, the text is one column beside it.

- **Mode:** read. Near white, one column of 660 px, and every block in it (text, lists, pictures, cards) is exactly that wide.
- **The page list** is in four groups: Start here, What it does, Connect things, Help. It stays in view on a wide screen. Under 960 px it is one row of short names under the notch that scrolls sideways, and the full list comes back at the end of the page.
- **On this page** lists the page's sections: beside the column from 1280 px, folded under the title below that.
- **The head** is the group's name in tomato, the title and one line. No colour block. Pages do not have colours of their own.
- **Three kinds of list, one set of hairlines:** things (a dot), steps (a number in a bark circle), and a word with what it means (two columns).
- **What to do is in the flow. What to know is in a cream card** that hangs from a line, square above and round below like the notch: limits, good to know, why. A tomato line means not tested yet, proven so far, or a warning.
- **Type:** title 46, section 28, sub-heading 19, text 17.
- **Pictures:** the real app with sample data. Small ones sit in a cream tile as wide as the column. The call card hangs from the tile's top edge the way it hangs in the window.
- **Tomato means something:** the group name, the primary button, the section marker, and the line on a not tested card.
- **The pages are written by `scripts/site-docs.py`** from one frame, so all nine share a pattern. Change the script and run `python scripts/site-docs.py site/docs`.
- **File names** `calls.html` and `crm.html` stay: the app and `docs/CRM.md` link to them.
- `404.html` is the one file with paths from `/pickup/`, because GitHub Pages shows it for a missing address at any depth.
