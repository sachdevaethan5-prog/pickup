// Mirrors the serde types in src-tauri/src/{state,store,ams,ancs,map/calls,toast}.rs.
// Keep field names and enum strings in sync with the Rust side.

export type RadioState = "unknown" | "on" | "off" | "unavailable";
export type AdvertisingState = "off" | "starting" | "on" | "error";
export type ConnectionState = "noDevice" | "disconnected" | "connecting" | "connected";

export interface PairedDevice {
  id: string;
  name: string;
  /** Apple's model identifier ("iPhone16,2") read over Bluetooth; null until the phone reports it.
   *  `lib/phoneModel` turns it into a name. */
  model: string | null;
}

export interface Services {
  notifications: boolean;
  media: boolean;
  battery: boolean;
  /** Bluetooth MAP session (read inbox, send replies) is up. */
  messages: boolean;
}

export interface DeviceStatus {
  /**
   * Counts the backend's status changes. Events and the startup read can arrive out of order, so
   * the store keeps the highest (`lib/ordering`). Always sent; optional only so the store's
   * initial status and test fixtures needn't name it.
   */
  rev?: number;
  radio: RadioState;
  peripheralSupported: boolean | null;
  advertising: AdvertisingState;
  device: PairedDevice | null;
  connection: ConnectionState;
  battery: number | null;
  services: Services;
  lastError: string | null;
  /** Unix ms when `lastError` last changed to its current value (for "2m ago"). */
  lastErrorAt: number | null;
  /** The iPhone rejects this PC's notifications pairing (forgotten on the phone): pair again. */
  pairingStale: boolean;
  /** iOS is holding the ANCS subscribe open until "Allow" is tapped on the phone: prompt for it. */
  awaitingPhoneAllow: boolean;
  /** The iPhone is connected but locked (no ANCS yet): tell the user to unlock it to reconnect. */
  awaitingUnlock: boolean;
  /**
   * The paired phone has no notification service and doesn't look like an Apple device (an
   * Android phone): tug says it works with iPhone instead of "Unlock your iPhone". Optional only
   * so the store's initial status needn't name it.
   */
  notIphone?: boolean;
  /** With awaitingUnlock: the phone restarted after working this run (unlock and tug reconnects). */
  phoneRestarted?: boolean;
  /**
   * Settings › iPhone › "Notifications and codes only": this PC never asks for texts, contacts or
   * calls, and nothing about them is a problem. Optional only so the store's initial status needn't
   * name it.
   */
  textsOff?: boolean;
  /**
   * Message access has worked with this phone since it was set up (or tug started), so texts
   * being down now is a reconnect, not a setup problem. Optional only so the store's initial
   * status needn't name it.
   */
  textsWereConnected?: boolean;
  /** Message access has failed several times in a row ("Can't reach your texts right now"). */
  textsUnreachable?: boolean;
  /** tug is rebuilding the link on its own (Bluetooth stalled, the PC woke): say "Reconnecting…", not "Waiting". */
  reconnecting: boolean;
  /** The iPhone is away (out of range): steady until it connects again, not flipping with each retry. */
  away?: boolean;
  /** Why message access isn't available, when the user can fix it. */
  messagesError: string | null;
  /** Why the phone's contacts aren't available, when the user can fix it. */
  contactsError: string | null;
  /** The phone shared contacts on the current connection (Sync Contacts on). */
  contactsShared: boolean;
  /** The phone keeps sharing an empty phonebook (or refused): Sync Contacts is off. Never true with contactsShared. */
  contactsOff: boolean;
  /** Whether the texts (Classic) pairing works, is missing, or needs making again. */
  textsPairing: TextsPairing;
  /** The phone Windows has paired for texts (what to remove when it needs re-pairing). */
  textsDevice: string | null;
  /** Live texts (MAP notifications): off, starting, active, or fell back to polling. */
  liveTexts: LiveTexts;
}

export type TextsPairing = "unknown" | "missing" | "broken" | "ok";

export type LiveTexts = "off" | "starting" | "active" | "unavailable";

export type Category =
  | "other"
  | "incomingCall"
  | "missedCall"
  | "voicemail"
  | "social"
  | "schedule"
  | "email"
  | "news"
  | "healthAndFitness"
  | "businessAndFinance"
  | "location"
  | "entertainment"
  /** A call that's going on. Never comes as a notification: see `PhoneCalls`. */
  | "activeCall";

/** The calls on the iPhone right now (`phone_calls.rs`). */
export interface PhoneCalls {
  /** Whether the list can be trusted: not while Bluetooth is down. */
  known: boolean;
  calls: { appId: string; title: string; talking: boolean; since: number }[];
}

export interface EventFlags {
  silent: boolean;
  important: boolean;
  preExisting: boolean;
  positiveAction: boolean;
  negativeAction: boolean;
}

export interface PhoneNotification {
  id: number;
  appId: string;
  appName: string | null;
  category: Category;
  title: string;
  subtitle: string;
  message: string;
  /** iPhone-local time, ISO without zone. */
  postedAt: string | null;
  /** Unix ms when tug received it. */
  receivedAt: number;
  flags: EventFlags;
  positiveLabel: string;
  negativeLabel: string;
  removedAt: number | null;
  /** Still on the phone in the current connection, so actions can be sent. */
  live: boolean;
  /**
   * The event that carried this inserted it: tug had never stored it before. False on updates and
   * on every list/search read (iOS flags replays after a reconnect as pre-existing, including what
   * arrived during the gap; this tells the gap's new ones apart).
   */
  fresh: boolean;
  /** Made in the window for a text from a group: the conversation it opens, and who wrote it. */
  thread?: string;
  from?: string;
}

export type PlaybackState = "unknown" | "paused" | "playing" | "rewinding" | "fastForwarding";

export type MediaCommand =
  | "play"
  | "pause"
  | "togglePlayPause"
  | "nextTrack"
  | "previousTrack"
  | "volumeUp"
  | "volumeDown"
  | "advanceRepeatMode"
  | "skipForward"
  | "skipBackward"
  | "likeTrack"
  | "dislikeTrack";

export interface NowPlaying {
  /** Counts Now Playing changes (`Stamped` in state.rs), like `DeviceStatus.rev`. Optional only for fixtures. */
  rev?: number;
  player: string | null;
  state: PlaybackState;
  rate: number | null;
  elapsed: number | null;
  /** Unix ms when the phone reported `elapsed`; progress advances from here. */
  elapsedAt: number | null;
  volume: number | null;
  title: string | null;
  artist: string | null;
  album: string | null;
  duration: number | null;
  /** The player's repeat mode, when it reports one. */
  repeat: RepeatMode | null;
  available: MediaCommand[];
}

export type RepeatMode = "off" | "one" | "all";

export type Transport = "le" | "classic";

export interface DiscoveredDevice {
  id: string;
  name: string;
  transport: Transport;
  paired: boolean;
  connected: boolean;
  canPair: boolean;
  /** "accessory": keyboards, mice, headphones — never offered as the iPhone. */
  kind: DeviceKind;
}

export type DeviceKind = "phone" | "accessory" | "unknown";

export interface PairingRequest {
  deviceName: string;
  pin: string | null;
  /** ConfirmOnly: Windows accepts on its own and the user taps Pair on the iPhone — tug just waits. */
  confirmOnPhone: boolean;
}

export interface AppName {
  appId: string;
  appName: string;
}

/** A group there are texts from (src-tauri groups). */
export interface TextGroup {
  id: number;
  /** What it's called in Messages, once you or the phone's screen have said. */
  name: string | null;
  /** That, or "Group with Dana; Robin" (`groupTitle` in lib/format makes the words for it). */
  title: string;
  /** Everyone Pickup has seen in it; there can be more. `who` is their number or email, or only a name. */
  members: { who: string; name: string }[];
}

/** How a text to a group went, and why not. */
export interface ToGroup {
  message: SmsMessage;
  why: string | null;
  /** Because nobody unlocked the iPhone. */
  locked: boolean;
  /** You took it back while it waited: it isn't in Pickup any more. */
  takenBack: boolean;
}

/** How far your text to a group is on the iPhone (`Going` in src-tauri groups/send.rs). */
export interface GroupSending {
  /** The text's id. */
  id: number;
  now: "going" | "waiting" | "locked" | "takenBack";
  /** What you have to do on the iPhone, while it waits for that. */
  says: string | null;
}

/** A conversation message from a connector (first: the iPhone over Bluetooth MAP). */
export interface SmsMessage {
  id: number;
  source: string;
  direction: "in" | "out";
  /** Normalised phone number or email. */
  address: string;
  contactName: string | null;
  body: string;
  /** ISO time when the phone reported one: phone-local without a zone, or UTC with Z. */
  sentAt: string | null;
  receivedAt: number;
  /** A received text the phone still had as unread when it handed it over (or since, until it's read). */
  unreadOnPhone?: boolean;
  /**
   * Outgoing: pending → accepted (taken by the iPhone; not proof of delivery) → sent (a MAP
   * SendingSuccess event confirmed it left), or failed. Without live texts a send stops at
   * accepted; the UI shows both accepted and sent as "Sent".
   * Unconfirmed: the whole text went out but the phone never answered, so it may have sent.
   */
  status: "received" | "pending" | "accepted" | "sent" | "failed" | "unconfirmed";
  /**
   * The MAP message type the phone reported (SMS_GSM, SMS_CDMA, MMS, EMAIL, IM), for telling
   * iMessage (IM) from a plain text. Null for history from before tug stored it, and for sends.
   */
  msgType: string | null;
  /**
   * Texts from before this one may be missing: it came in a catch-up where every text the phone
   * listed was new, so older ones from while tug was away may only be on the iPhone.
   */
  gapBefore: boolean;
  /**
   * The group it was written in, if Pickup knows of one (src-tauri groups). `address` is then only who
   * wrote it, and never where an answer goes; it's empty for your own.
   */
  groupId?: number | null;
  /** That group's name, or "Group with Dana; Robin". */
  groupName?: string | null;
  /** Edited on the phone after it was sent (from a backup). */
  edited?: boolean;
  /** Unsent on the phone: the words are gone (from a backup). */
  unsent?: boolean;
  /** Photos, videos and other attachments a backup had for it (absent means none). */
  attachments?: MessageAttachment[];
}

/** One attachment of a text, from an iPhone backup (`messages.rs` `StoredAttachment`). */
export interface MessageAttachment {
  id: number;
  kind: "photo" | "gif" | "sticker" | "video" | "audio" | "contact" | "location" | "file";
  /** The file is on this PC (photos and videos); otherwise only its kind is known. */
  stored: boolean;
  bytes: number | null;
}

/** A stored photo's preview (`backup/files.rs`). */
export interface AttachmentPreview {
  /** A JPEG data URI, when there's a picture to show. */
  dataUri: string | null;
  /** A HEIC photo Windows can't open without HEIF Image Extensions. */
  needsHeif: boolean;
  /** A HEIC photo HEIF Image Extensions opened but can't show without HEVC Video Extensions. */
  needsHevc: boolean;
}

/** One iPhone backup on this PC (`backup/discover.rs`). */
export interface BackupInfo {
  /** Opaque: names the backup back to tug, which keeps the folder itself. */
  id: string;
  deviceName: string;
  /** Apple's model identifier ("iPhone15,2"). */
  model: string | null;
  iosVersion: string | null;
  /** When it was last made (ms since 1970). */
  lastBackup: number | null;
  sizeBytes: number;
  encrypted: boolean;
  problem: "tooOld" | "incomplete" | "unreadable" | null;
}

/** What an import would add (`backup/import.rs` `Scan`). */
export interface BackupScan {
  texts: number;
  already: number;
  conversations: number;
  photos: number;
  videos: number;
  mediaBytes: number;
  /** New texts that carry photos (what "photos only" brings in). */
  photoTexts: number;
  /** Texts in group chats, which aren't brought in. */
  groupTexts: number;
}

/** What an import did (`backup/import.rs` `Summary`). */
export interface BackupSummary {
  texts: number;
  /** Pictures (photos, GIFs, stickers) copied to this PC. */
  photos: number;
  videos: number;
  conversations: number;
  already: number;
  /** Photos the backup listed but didn't have the file for. */
  missing: number;
  /** Texts in group chats, left out. */
  groupTexts: number;
}

export type BackupPhase = "idle" | "unlocking" | "reading" | "ready" | "importing" | "done" | "cancelled" | "failed";
export type BackupProblem =
  | "needsPassword"
  | "wrongPassword"
  | "tooOld"
  | "incomplete"
  | "unreadable"
  | "noMessages"
  | "cantWrite"
  | "failed";

/** The import's status (`backup/mod.rs` `BackupStatus`), sent as `backup-import` events. */
export interface BackupStatus {
  rev: number;
  phase: BackupPhase;
  backup: BackupInfo | null;
  /** 0–1 through the current step, when it can be measured. */
  progress: number | null;
  stage: "texts" | "photos" | null;
  done: number;
  total: number;
  scan: BackupScan | null;
  summary: BackupSummary | null;
  problem: BackupProblem | null;
}

/** What's in tug from a backup now (`backup/import.rs` `Imported`). */
export interface BackupImported {
  texts: number;
  photos: number;
  /** When the backup was made (ms since 1970). */
  backupDate: number | null;
}

export interface Contact {
  address: string;
  name: string;
}

export type CallDirection = "incoming" | "outgoing" | "missed";

/** One call from the phone's Recents (PBAP call history, `map/calls.rs`). */
export interface CallRecord {
  direction: CallDirection;
  /** The name the phone showed, if the caller is a contact. */
  name: string | null;
  /** Normalised like message addresses; null for a withheld number. */
  number: string | null;
  /** ISO time: phone-local without a zone, or UTC with `Z`. */
  at: string | null;
  /** The app it came through ("com.apple.facetime"), when its notification said so clearly. */
  appId?: string | null;
}

/** How calling back went (`return_call.rs`), in a sentence to show. */
export interface CallBackDone {
  /** The phone is calling them. False when it's up to the owner now, on the phone. */
  calling: boolean;
  say: string;
}

/** Universal search results (`search_all`). */
export interface SearchResults {
  people: Contact[];
  messages: SmsMessage[];
  notifications: PhoneNotification[];
}

/**
 * A quiet-hours schedule: during it, pop-ups are held (notifications still collect in the
 * Feed, like Do not disturb). VIPs and calls still come through (see `shouldPopUp`).
 */
export interface QuietHours {
  enabled: boolean;
  /** 24-hour "HH:MM" local time. */
  start: string;
  end: string;
  /** Days the schedule runs, 0 = Sunday … 6 = Saturday. Empty means every day. */
  days: number[];
}

/** A part of the bar at the top of the screen. `words`: the short ones about a change ("Charging"). */
export type NotchPart = "name" | "focus" | "signal" | "wifi" | "battery" | "texts" | "calls" | "words";

/** UI preferences persisted in SQLite under the `ui.` prefix. */
export interface UiSettings {
  toasts: boolean;
  doNotDisturb: boolean;
  /** Apps whose notifications come to this PC, besides messages, calls and sign-ins (`allowed.rs`). */
  allowedApps: string[];
  mutedApps: string[];
  /** A schedule during which pop-ups are held (like Do not disturb). */
  quietHours: QuietHours;
  /** People whose texts and calls pop up even during quiet hours or Do not disturb (normalised addresses). */
  vips: string[];
  /** Hold incoming-call pop-ups too (off by default: calls ring through quiet hours and DND). */
  muteCalls: boolean;
  /** Closing the window keeps tug running in the tray (read by the backend too). */
  closeToTray: boolean;
  /** Real app icons in the Feed, fetched once per app from Apple's App Store. */
  appIcons: boolean;
  /**
   * Album art on the Now Playing card from Apple's public catalog (on by default; read by the
   * backend, `album_art.rs`). Sends only the artist and album name.
   */
  albumArt: boolean;
  /** A pop-up when the iPhone's battery drops to 20% and 10%. */
  lowBattery: boolean;
  /** Pop-ups come with a sound (read by the backend, `toast/mod.rs`). */
  popupSound: boolean;
  /** The bar at the top of the screen (read by the backend, `bar/mod.rs`). */
  alwaysOnNotch: boolean;
  /** What's switched off in that bar. It's all still in its card (read by `bar/mod.rs`). */
  notchHides: NotchPart[];
  /** What the owner calls the phone's lines on the bar's card ("" = what Pickup found; read by `bar/mod.rs`). */
  lineNames: string[];
  /** Where the bar, pop-ups and calls hang from the top edge of the screen. */
  desktopPlace: "middle" | "right";
  /** Experimental Call buttons. Only a successful hands-free check (Settings › iPhone) turns them on. */
  dialing: boolean;
  /** Texts from unknown senders go to their own list in Messages: no badge, no pop-up (codes still pop up). */
  filterUnknown: boolean;
  /** Numbers/emails moved to conversations by hand ("Move to conversations"), normalised. */
  knownSenders: string[];
  /** Code fill: a newly arrived verification code goes on the clipboard (privately, cleared after 2 min). On by default. */
  autoCopyCodes: boolean;
  /** Code fill: a global shortcut types the latest code (read by the backend too, `code_fill/`). On by default. */
  typeCodeHotkey: boolean;
  /** Which shortcut, one of `src/lib/codeHotkeys.json` (read by the backend too). */
  typeCodeKeys: string;
  /** Quick text: a global shortcut opens a small composer from any app (read by the backend too, `quick_text/`). Off by default. */
  quickTextHotkey: boolean;
  /** Which shortcut, one of `src/lib/quickTextHotkeys.json` (read by the backend too). */
  quickTextKeys: string;
  /** One-tap suggested replies on text pop-ups and in Messages (on by default; lib/smartReplies). */
  smartReplies: boolean;
  /** In the message boxes, ":)" becomes 🙂 and ":fire:" 🔥 as you type (on by default; lib/emoji). */
  emojiShortcuts: boolean;
  /** The suggestions for texts no rule matches (at most 3; lib/smartReplies `DEFAULT_REPLIES` unless changed). */
  smartReplyDefaults: string[];
  /** A few texts written in Settings the way you'd send them, one a line: suggested replies sound like them (lib/smartReplies). */
  replyExamples: string;
  /** While the screen is shared or presented, pop-ups and the window hide texts and names (on by default; read by the backend, `share_privacy/`). */
  hidePreviewsWhileSharing: boolean;
  /** Pause music and videos playing on this PC while the iPhone rings (on by default; lib/callPause, `pc_media/`). */
  pauseMediaOnCall: boolean;
  /** This PC takes the iPhone's notifications and codes, and leaves texts and contacts to another one (off by default; `map::service`). */
  notificationsOnly: boolean;
  /** Focus mode: hold pop-ups while you're focused, then one summary (read by the backend too, `focus_mode/`). */
  focus: FocusSettings;
}

/**
 * Settings › Notifications › Focus mode (`focus_mode::FocusSettings`). Off until turned on; then a
 * full-screen app and a meeting count, and coding only if chosen.
 */
export interface FocusSettings {
  enabled: boolean;
  /** A full-screen app, game or presentation is in front. */
  fullScreen: boolean;
  /** Another app is using the microphone or camera. */
  meetings: boolean;
  /** A code editor or terminal is in front. */
  coding: boolean;
}

/**
 * What Pickup's window on the desktop shows (`src-tauri/src/desktop.rs`). The rest of a call is in
 * `calls-now`, as for the notch.
 */
export interface DesktopShown {
  /** A call may show here. Not while Pickup's own window is in front. */
  call: boolean;
  /** The ringing one's notification, for Answer and Decline. */
  ring: PhoneNotification | null;
  /** What an AI tool asks. Not while Pickup's own window is in front, which has the same card. */
  ask: DevToolsConfirm | null;
  /** The pop-ups, oldest first. */
  cards: PopupCard[];
  /** How many more there are than fit. Pressed with the key 0. */
  more: number;
  /** The screen is being shared or presented. */
  hidden: boolean;
  /** Windows is set to light, as its taskbar is, and the accent picked there. */
  light: boolean;
  accent: string;
}

/** Whether the window hangs from the top edge of the screen, on its right side, and how high it may be. */
export interface DesktopPlaced {
  hangs: boolean;
  right: boolean;
  room: number;
  /** It comes out of the bar at the top of the screen, which is this wide. */
  bar: number | null;
}

/** One rounded shape on that page, from its top left corner. */
export interface DesktopShape {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** `line` and `busy` are only a line of words. `failed` says why a press didn't work, `waiting` what to do on the phone now. */
export type PopupWhat = "message" | "app" | "missedCall" | "code" | "info" | "battery" | "summary" | "waiting" | "failed" | "line" | "busy";

/**
 * A pop-up on the desktop (`Card` in `src-tauri/src/toast/list.rs`). All of its text was written by other
 * people: it's shown as text. Who a reply goes to isn't in here.
 */
export interface PopupCard {
  /** The same for as long as it's up. */
  key: number;
  what: PopupWhat;
  /** The person, the app, or what it says. */
  title: string;
  /** An app's own title, who a code is from, or the name in a line's `title`. */
  name: string;
  /** What it says. For texts from one person their last ones, oldest first. */
  lines: string[];
  /** How many texts it stands for. */
  count: number;
  /** "Reminder", on one you set. */
  tag: string;
  /** For its icon; empty when there's none to show. */
  appId: string;
  /** Unix ms. */
  came: number;
  /** A one-time code that may be seen. */
  code: string | null;
  reply: boolean;
  replies: string[];
  /** The number is picked in Pickup. */
  open: boolean;
  markRead: boolean;
  callBack: boolean;
  clear: boolean;
  /** With a button for another try, of the call if it's `callBack` too. */
  again: boolean;
  /** The two people on a group's picture; empty for anything else. */
  faces: string[];
  /** Who wrote each of `lines`, in a group. */
  by: string[];
  /** With "Don't send", for a text that waits. */
  dont: boolean;
}

/** `dismiss` only closes it here. With `text`, a reply that was begun, which goes into the conversation. */
export type PopupPress =
  | { press: "reply"; text: string }
  | { press: "suggested"; index: number }
  | { press: "dismiss"; text?: string }
  | { press: "open" | "read" | "copy" | "callBack" | "clear" | "again" | "dontSend" };

/** A code or a sign-in request, as the window it brings up shows it (`src-tauri/src/sign_in.rs`). */
export interface SignIn {
  /** The notification to answer; null for a text that came without one. */
  notificationId: number | null;
  appId: string;
  appName: string | null;
  from: string;
  text: string;
  /** The digits, and the code as the message writes it. */
  code: string | null;
  shown: string | null;
  /** The phone's names for its two actions, when it offers them. */
  approve: string | null;
  deny: string | null;
  /** The phone offers no actions, but Pickup can press the buttons on its screen (`signInAnswer`). */
  onScreen: boolean;
  /** It could, once the phone's screen is set up. Never for a mail about a sign-in. */
  offerScreen: boolean;
  copied: boolean;
  /** The screen is being shared or presented. */
  hidden: boolean;
  /** This PC's own authenticator codes instead of something from the phone. */
  authenticator: LiveCodes | null;
}

// ---- This PC's own authenticator codes (src-tauri/src/authenticator) ----

/** A saved account. Its key never leaves the backend. */
export interface AuthenticatorAccount {
  id: number;
  name: string;
  sites: string[];
  /** Type the code by itself. */
  fill: boolean;
}

export interface AuthenticatorStatus {
  accounts: AuthenticatorAccount[];
  /** The saved accounts can't be read. They're kept, and nothing can be added until then. */
  unreadable: boolean;
}

export interface LiveCode {
  id: number;
  name: string;
  site: string;
  /** The digits in two halves; null while the iPhone isn't near. */
  shown: string | null;
  /** When the next code starts (Unix ms), and the seconds each one lasts. */
  endsAt: number;
  period: number;
  used: "typed" | "copied" | null;
}

export interface LiveCodes {
  near: boolean;
  /** The AI tool that asked for the code, when one did. */
  tool: string | null;
  codes: LiveCode[];
}

/** How answering on the phone's screen ended (`Answered`). "needsNumber": it wants the digits the browser shows. */
export type SignInAnswered = "approved" | "denied" | "needsNumber";

/** What's being done on the phone's screen meanwhile (`Doing`). */
export type SignInDoing = "opening" | "pressing" | "checking";

/**
 * A pop-up for one phone notification and what it offers (`show_toast`,
 * `src-tauri/src/toast/spec.rs`). The frontend decides whether it shows and what applies.
 */
export interface ToastSpec {
  /** The notification's id: what every button acts on. */
  id: number;
  title: string;
  body: string;
  /** Who it's from, for "Reply to …" and "Sent to …". */
  name: string;
  /** A text from a person tug can answer over message access: the reply box and Send. */
  replyTo: string | null;
  /** A text whose sender's name has several numbers: "Open in tug" (pick the number there) instead of a reply box. */
  open?: boolean;
  /** A conversation: "Mark read". */
  markRead: boolean;
  /** A one-time code: "Copy code". */
  code: string | null;
  /** A missed call still on the phone with its Dial action: "Call back". */
  callBack: boolean;
  /** Clearable on the phone (never a ringing call): "Clear". */
  clear: boolean;
  /**
   * Suggested replies, one button each, sent like a typed reply to `replyTo` (only with a reply
   * box). At most 3, each at most 40 characters.
   */
  replies?: string[];
  /** The app it's from ("Messages"): all the pop-up says while previews are hidden. */
  app: string;
  /** What it is, for the wording while previews are hidden ("New message", "Incoming call"). */
  kind: ToastKind;
  /** You asked to be told about it again. */
  reminder?: boolean;
  /** Its code is on the clipboard already: a plain line says so. */
  copied?: boolean;
  /** For the app's icon. */
  appId?: string;
  /** It was written in a group, whose name `name` is then. A reply goes to all of it. */
  group?: InGroup;
}

export interface InGroup {
  id: number;
  /** The two people on its picture. */
  faces: string[];
  /** Who wrote this one, by first name. */
  by: string;
  /** Pickup can find it on the iPhone. */
  can: boolean;
}

/** What a pop-up is about (`ToastKind` in `toast/spec.rs`); the last three are Pickup's own words, never hidden. */
export type ToastKind = "notification" | "message" | "call" | "missedCall" | "info" | "battery" | "summary";

/** Why previews are hidden (`share_privacy::Reason`); `unknown` when tug couldn't check, so it hides to be safe. */
export type ShareReason = "sharing" | "presenting" | "fullScreen" | "unknown";

/** Whether previews are hidden right now because the screen is shared or presented (`screen-share`, `share_privacy/`). */
export interface ShareState {
  active: boolean;
  reason: ShareReason | null;
}

/** Why Focus mode is holding pop-ups (`focus_mode::Reason`). */
export type FocusReason = "meeting" | "fullScreen" | "coding";

/** Whether Focus mode is holding pop-ups right now (`focus-state`, `focus_state`, `focus_mode/`). */
export interface FocusState {
  active: boolean;
  reason: FocusReason | null;
}

/** A pop-up's body or button was pressed and carried out (`toast-pressed`, `toast/mod.rs`). */
export interface ToastPressed {
  kind: "open" | "read" | "replied" | "copied" | "calledBack" | "draft";
  id: number;
  /** A reply: the text as stored (same row as its `message` events); null for other presses. */
  message: SmsMessage | null;
  /** `draft`: a reply that was begun and not sent. */
  text?: string | null;
}

// --- Code fill (mirrors src-tauri/src/code_fill/mod.rs) ---

/** What a press of the type-the-code shortcut did (`code-filled`). The code itself is never sent. */
export interface CodeFilled {
  /** typed; noCode (none in the last 10 minutes); noTarget (tug's own window, or nothing, in front);
   *  keysHeld (Ctrl, Alt, Shift or Windows still down after the wait, so nothing was typed); failed. */
  outcome: "typed" | "noCode" | "noTarget" | "keysHeld" | "failed";
  /** Who the typed code came from; null unless typed. */
  from: string | null;
}

/**
 * A task from tug's taskbar jump list (`quick_actions::QuickAction`, serialized kebab-case: the
 * same id the task passes as `--action`), taken with `take_quick_actions`. "quick-text" isn't a
 * task: the quick text shortcut (`quick_text`) queues it the same way.
 */
export type QuickAction = "new-message" | "tugboat" | "copy-code" | "settings" | "quick-text";

/** The type-the-code shortcut (`code_hotkey_status`, `set_code_hotkey`); quick text's shortcut
 *  reports the same way (`quick_text_hotkey_status`, `set_quick_text_hotkey`). */
export interface CodeHotkeyStatus {
  /** off (switched off, or not on this PC); on (registered); inUse (another app holds it). */
  state: "off" | "on" | "inUse";
  /** The shortcut it's about, e.g. "ctrl+shift+v". */
  keys: string;
}

// --- Tugboat (src-tauri/src/tugboat/mod.rs, session.rs, qr.rs) ---

/** Off; showing the QR code; a phone has connected; or no network a phone could use. */
export type TugboatPhase = "off" | "waiting" | "connected" | "noNetwork";

/** The QR code as one SVG path in module units (the panel adds the quiet zone). */
export interface TugboatQr {
  size: number;
  path: string;
}

/** A file coming from the phone (in progress, or saved this session). */
export interface TugboatIncoming {
  id: string;
  name: string;
  size: number;
  received: number;
  done: boolean;
  /** Full path once saved, for "Show in folder". */
  path: string | null;
  at: number;
}

/** A file offered to the phone. */
export interface TugboatOffer {
  id: string;
  name: string;
  size: number;
  /** Times the phone fetched the whole file. */
  downloads: number;
}

/** Text the phone sent (it also went on the clipboard). */
export interface TugboatText {
  id: number;
  text: string;
  at: number;
}

/** Everything the Tugboat panel shows; also the "tugboat-status" event. */
export interface TugboatStatus {
  /**
   * Numbers each copy in the order the backend composed it; the store keeps the newest
   * (`lib/ordering`). Always sent; optional for fixtures and the store's own Off placeholder.
   */
  rev?: number;
  phase: TugboatPhase;
  /** The QR link (with the secret), also shown as the manual fallback. */
  url: string | null;
  /** "192.168.1.20:53211". */
  address: string | null;
  qr: TugboatQr | null;
  /** "iPhone", once one has connected. */
  phone: string | null;
  /** The phone's page is open and checking in. */
  phoneActive: boolean;
  /** Where received files go (Pictures\Tugboat, or Downloads\Tugboat when Windows refused Pictures). */
  folder: string | null;
  /**
   * Windows Security (Controlled folder access) refused Pictures: files go to Downloads instead
   * ("fallback"), or can't be saved until tug is allowed ("blocked").
   */
  folderBlock: "fallback" | "blocked" | null;
  incoming: TugboatIncoming[];
  outgoing: TugboatOffer[];
  texts: TugboatText[];
  /** Text currently offered to the phone. */
  sentText: string | null;
  /** The phone is downloading a file from the PC right now. */
  sending: boolean;
  /** A file from the phone is arriving right now (an unfinished one may have been abandoned). */
  receiving: boolean;
  /** Why Tugboat turned itself off. */
  ended: "idle" | "hidden" | null;
  /** The last clipboard sent to the phone: its kind and whether the phone has it, never its contents. */
  clip: TugboatClip | null;
  /** Files `pickup drop` (or an AI tool) is holding for the phone: names and when the hold ends. */
  held: TugboatHeld | null;
}

/** Files held for the phone after Send on tug's card (`tugboat/held.rs` `HeldStatus`). */
export interface TugboatHeld {
  /** What the phone sees them called. */
  names: string[];
  /** When the soonest hold ends (Unix ms). */
  expiresAt: number;
}

/** "tugboat-text": text from the phone went (or failed to go) onto the PC clipboard. */
export interface TugboatTextArrived {
  ok: boolean;
}

// --- Tugboat's shared clipboard (src-tauri/src/tugboat/clip.rs) ---

export type TugboatClipKind = "text" | "image";
/** Waiting for the phone; the phone has it; or no phone took it within 2 minutes (dropped). */
export type TugboatClipState = "waiting" | "delivered" | "expired";

/** The last clipboard sent with "Send clipboard to iPhone" (`ClipStatus`). */
export interface TugboatClip {
  id: number;
  kind: TugboatClipKind;
  state: TugboatClipState;
  /** When a waiting clipboard is dropped (Unix ms). */
  expiresAt: number;
}

/** "tugboat-clip": the clipboard reached the phone, or was dropped (`ClipEvent`). */
export interface TugboatClipEvent {
  kind: TugboatClipKind;
  state: TugboatClipState;
}

/** A file that couldn't be offered to the phone, and why. */
export interface TugboatSkipped {
  name: string;
  reason: "tooBig" | "folder" | "unreadable" | "tooMany";
}

// --- Bluetooth inventory (src-tauri/src/bt_inventory) ---
// A diagnostic of what the iPhone exposes to tug. Privacy-safe by construction: UUIDs, property
// flags, field names, counts, enums, lengths and harmless values only.

/** One part of the inventory: what was found, or why it couldn't be. */
export type Probe<T> = { ok: T } | { unavailable: string };

export type InventoryTrigger = "connect" | "followUp" | "onDemand";

export interface BtGattCharacteristic {
  /** `0x2A19` for SIG UUIDs, the full 128-bit form otherwise. */
  uuid: string;
  name: string | null;
  properties: string[];
  /** For readable characteristics: "N bytes", an error, or why it wasn't read. Never the value. */
  read: string | null;
}

export interface BtGattService {
  uuid: string;
  name: string | null;
  characteristics: Probe<BtGattCharacteristic[]>;
}

export interface BtPnpId {
  vendorIdSource: string;
  vendorId: string;
  vendor: string | null;
  productId: string;
  productVersion: string;
}

export interface BtDeviceInformation {
  manufacturer: string | null;
  modelNumber: string | null;
  serialNumberLength: number | null;
  hardwareRevision: string | null;
  firmwareRevision: string | null;
  softwareRevision: string | null;
  systemIdLength: number | null;
  regulatoryDataLength: number | null;
  pnpId: BtPnpId | null;
  unreadable: Record<string, string>;
}

export interface BtCurrentTime {
  /** The phone's local wall-clock time, `YYYY-MM-DDTHH:MM:SS`. */
  local: string;
  dayOfWeek: string | null;
  fractions256: number;
  adjustReasons: string[];
}

export interface BtLocalTimeInfo {
  timeZoneMinutes: number | null;
  dstOffsetMinutes: number | null;
}

export interface BtReferenceTimeInfo {
  source: string;
  accuracyEighths: number | null;
  accuracy: string;
  daysSinceUpdate: number;
  hoursSinceUpdate: number;
}

export interface BtCurrentTimeReport {
  currentTime: Probe<BtCurrentTime>;
  currentTimeNotifies: boolean;
  localTimeInfo: Probe<BtLocalTimeInfo>;
  referenceTimeInfo: Probe<BtReferenceTimeInfo>;
  utcOffsetMinutes: number | null;
  /** Phone clock minus PC clock in seconds (positive: the phone is ahead). */
  skewSeconds: number | null;
}

export interface BtBatteryReport {
  characteristics: string[];
  level: number | null;
  levelNotifies: boolean;
  powerStateCharacteristic: boolean;
}

/** One AMS attribute read: a harmless value, presence + length, empty, or an error. */
export type BtAmsValue = { value: string } | { present: number } | "empty" | { error: string };

export interface BtAmsReport {
  attributes: { name: string; result: BtAmsValue }[];
  supportedCommands: string[] | null;
}

export interface BtAncsTally {
  added: number;
  modified: number;
  removed: number;
  categories: Record<string, number>;
  flags: Record<string, number>;
  detailsFetched: number;
  attributesPresent: Record<string, number>;
  messageSize: string;
  actionLabels: string[];
}

export interface BtVcardFieldCounts {
  contacts: number;
  /** Standard vCard property names and `X-` names; anything else is counted as "custom". */
  fields: Record<string, number>;
  /** Standard TEL types (and Apple's IPHONE/MAIN/OTHER); anything else is "custom". */
  telTypes: Record<string, number>;
}

export interface BtPbapReport {
  phonebooks: Record<string, { response: string; size: number | null }>;
  /** Why the phonebook size check didn't run (or failed) in this report. */
  phonebooksNote: string | null;
  /** From tug's own contacts pulls only ("contacts", "contacts+photos"). */
  fieldCounts: Record<string, BtVcardFieldCounts>;
  /** What fieldCounts covers: only the fields tug's own pulls ask for. */
  fieldCountsScope: string;
  probedAt: number | null;
}

export interface BtMapReport {
  folders: Probe<string[]>;
  listingTypes: Record<string, number>;
  mnsEvents: Record<string, number>;
  sdpFeatures: string[] | null;
  sdpMessageTypes: string | null;
}

export interface BtSdpRecord {
  serviceClasses: string[];
  profiles: string[];
  protocols: string[];
  supportedFeatures: string | null;
  featureNames: string[];
  details: Record<string, string>;
  attributeIds: string[];
}

export interface BtLinkReport {
  parameters: Probe<{ intervalMs: number; latency: number; supervisionTimeoutMs: number }>;
  phy: Probe<{ transmit: string; receive: string }>;
  maxPduSize: number | null;
}

export interface BtInventory {
  schema: number;
  trigger: InventoryTrigger;
  generatedAt: number;
  gatt: Probe<BtGattService[]>;
  deviceInformation: Probe<BtDeviceInformation>;
  currentTime: Probe<BtCurrentTimeReport>;
  battery: Probe<BtBatteryReport>;
  ams: Probe<BtAmsReport>;
  ancs: BtAncsTally;
  pbap: Probe<BtPbapReport>;
  map: Probe<BtMapReport>;
  classicSdp: Probe<BtSdpRecord[]>;
  link: Probe<BtLinkReport>;
  audioPlayback: Probe<{ candidates: number; iphoneListed: boolean }>;
}

// ---- Developer tools (src-tauri/src/devtools) ----

export type DevToolsPermissionKey =
  | "codes"
  | "search"
  | "dev_notifications"
  | "tugboat_files"
  | "phone_status"
  | "media"
  | "send_text"
  | "tugboat_send"
  | "authenticator_codes"
  | "phone_screen"
  | "phone_use"
  | "phone_no_ask";

/** One switch in Settings › Developer tools (`PermissionState`). */
export interface DevToolsPermission {
  key: DevToolsPermissionKey;
  label: string;
  on: boolean;
}

/** A tool that has used tug (`ClientRecord`). `name` is what it called itself. */
export interface DevToolsClient {
  name: string;
  /** "browser": tug's browser extension, through its native messaging host. */
  kind: "mcp" | "cli" | "browser";
  /** Unix ms. */
  lastUsed: number;
}

/** What the "send this?" card has in common (`ConfirmRequest`). */
interface DevToolsConfirmBase {
  id: number;
  /** Who's asking, as tug names it for the card (`ClientInfo::asker`): "Claude Code (an AI tool)", "An AI tool", "tug command". */
  tool: string;
  /** Unix ms after which it counts as not sent. */
  expiresAt: number;
}

/** "<tool> wants to text <name>" (`Ask::Text`). */
export interface DevToolsConfirmText extends DevToolsConfirmBase {
  kind: "text";
  toName: string;
  toAddress: string;
  message: string;
}

/** One file on the card (`ConfirmFile`): the name the phone will see, its size, and its folder. */
export interface DevToolsConfirmFile {
  name: string;
  size: number;
  /** null for what was piped into `pickup drop -`. */
  folder: string | null;
}

/** "Send report.pdf (2.1 MB) to your iPhone?" (`Ask::Files`). */
export interface DevToolsConfirmFiles extends DevToolsConfirmBase {
  kind: "files";
  files: DevToolsConfirmFile[];
}

/** "Tap "Share" in Notes." One thing on the phone, or several (`Ask::Phone`). */
export interface DevToolsConfirmPhone extends DevToolsConfirmBase {
  kind: "phone";
  /** What the click does, in one sentence. */
  sentence: string;
  /** Exactly what would be typed, when it's typing. */
  text: string | null;
  /** Each of several things, in order, with what would be typed. Empty for one (`ConfirmStep`). */
  steps: Array<{ sentence: string; text: string | null }>;
  /** The phone's screen, as a `data:` address. Empty until it's been taken, and there's no yes before that. */
  image: string;
  /** The part of it that would be touched, in thousandths of its width and height. */
  mark: { x: number; y: number; w: number; h: number } | null;
}

/** The card: a text, files for the phone, or what to do on the phone. */
export type DevToolsConfirm = DevToolsConfirmText | DevToolsConfirmFiles | DevToolsConfirmPhone;

/** One line of the phone screen's setup (`phone_link::setup::Step`). */
export interface PhoneLinkStep {
  key: "engine" | "phone" | "developerMode" | "tools" | "paired" | "wifi";
  label: string;
  state: "done" | "todo" | "unknown";
  /** What to do about it; empty once it's done. */
  help: string;
}

/** Pairing the phone screen without a cable, as it goes (`phone_link::air_pair::AirPairing`). */
export type AirPairing =
  /** `name`: this PC, as the iPhone lists it. `wrong`: how many wrong codes were typed. */
  | { state: "waiting"; name: string; wrong: number }
  | { state: "code"; code: string }
  | { state: "paired"; phone: string }
  | { state: "publicNetwork" }
  | { state: "stopped"; why: string };

/** Settings › Developer tools › Phone screen (`PhoneLinkStatus`). */
export interface PhoneLinkStatus {
  /** Full path of the agent-iphone program, once chosen and still there. */
  engine: string | null;
  /** The iPhone's Wi-Fi address. */
  host: string | null;
  /** Full path of the folder with Apple's screen tools, if it's there. */
  tools: string | null;
  steps: PhoneLinkStep[];
  /** Far enough to answer a group on the screen, without having asked the iPhone. */
  ready: boolean;
  /** Why the phone couldn't be asked, after a check. */
  problem: string | null;
}

/** Everything Settings › Developer tools shows (`DevToolsStatus`). */
export interface DevToolsStatus {
  /** Numbers each copy in the order the backend composed it; the store keeps the newest. Optional for fixtures. */
  rev?: number;
  enabled: boolean;
  permissions: DevToolsPermission[];
  clients: DevToolsClient[];
  /** Full path of the tug command (`...\bin\tug.exe`), or null if it isn't installed. */
  cliPath: string | null;
  cliDir: string | null;
  onPath: boolean;
  bridgeRunning: boolean;
  pending: DevToolsConfirm | null;
}

// ---- Play iPhone audio on this PC (`pc_audio/policy.rs`) ----

/** Whether the iPhone's audio is playing on this PC (`PcAudioState`). */
export type PcAudioState = "off" | "connecting" | "on";

/** Why it's off when it was wanted on (`PcAudioProblem`). */
export type PcAudioProblem = "notFound" | "denied" | "timedOut" | "failed" | "dropped" | "blocked";

/** Everything the PC audio button and Settings row show (`PcAudioStatus`). */
export interface PcAudioStatus {
  /**
   * Counts the changes: a command's answer and the event from the attempt can arrive in either
   * order, so the store keeps the highest (`lib/ordering`). Optional only for fixtures.
   */
  rev?: number;
  /** This version of Windows can do it (Windows 10 version 2004 and later). */
  supported: boolean;
  state: PcAudioState;
  problem: PcAudioProblem | null;
  /** "Turn on automatically when my iPhone connects", for the phone tug uses now. */
  auto: boolean;
}

// ---- Voice typing (`voice/mod.rs`) ----

/** A speech language installed on this PC (`VoiceLanguage`). */
export interface VoiceLanguage {
  /** Windows' language id in hex ("409" is English, United States). */
  id: string;
  /** "English (US)". */
  name: string;
}

/** off; on (shortcut registered); inUse (another app holds it); unavailable (nothing can listen: no Windows speech language, and the accurate engine can't stand in). */
export type VoiceState = "off" | "on" | "inUse" | "unavailable";

/** Voice typing's engine (`voice::engine::EngineChoice`): accurate (whisper.cpp with the English model), mostAccurate (whisper.cpp with the multilingual large-v3-turbo model) or basic (Windows' own recognizer). */
export type VoiceEngine = "accurate" | "mostAccurate" | "basic";

/** One of the downloadable speech models (`voice::model::ModelId`), named for the engine that runs it. */
export type VoiceModelId = "accurate" | "mostAccurate";

/** Where a speech model is (`voice::model::ModelState`). */
export type VoiceModelState = "missing" | "downloading" | "ready";

/** A whisper.cpp engine's speech model (`voice::model::ModelStatus`). */
export interface VoiceModel {
  state: VoiceModelState;
  /** Bytes downloaded so far (a paused download counts). */
  received: number;
  /** The model's size in bytes. */
  total: number;
  /** What went wrong with the last download, or with the model, for the person. */
  error: string | null;
}

/** Voice typing for Settings (`voice_status`, `set_voice_typing`, the `voice-status` event). */
export interface VoiceStatus {
  enabled: boolean;
  state: VoiceState;
  /** The hold-to-talk shortcut, one of `src/lib/voiceHotkeys.json`. */
  keys: string;
  /** The language listened in (an id from `languages`), null when none is installed. */
  language: string | null;
  /** Empty until Settings asks for them. */
  languages: VoiceLanguage[];
  /** Windows' privacy settings keep desktop apps from the microphone. */
  micBlocked: boolean;
  /** Turning it on failed, so it was switched back off: "Voice typing couldn't start: …". */
  startError: string | null;
  /** The engine picked in Settings. */
  engine: VoiceEngine;
  /** The engine a hold would use right now; null when nothing can listen. */
  activeEngine: VoiceEngine | null;
  /** Accurate's speech model. */
  model: VoiceModel;
  /** Most accurate's speech model. */
  mostAccurateModel: VoiceModel;
  /** The language Most accurate listens in: "auto" (detected) or a code from `src/lib/voiceSpokenLanguages.json`. */
  spokenLanguage: string;
  /** Contacts' names help the whisper.cpp engines spell them (on this PC only). */
  contactHints: boolean;
  /** This build has the whisper.cpp engines at all. Without them only Windows' own recognizer listens, and Settings doesn't mention the others. */
  accurateInBuild: boolean;
  /** This processor can run the whisper.cpp engines (AVX2). */
  accurateSupported: boolean;
  /** Offer the one-time "Get voice typing ready now?" card: the first launch after an install or update, voice typing never set up, never offered before. */
  readyPrompt: boolean;
  /** The default microphone is a phone-call (Bluetooth hands-free) headset. */
  phoneMic: boolean;
  /** Why the whisper.cpp engine picked isn't listening although it could: it failed to start on this PC (Basic listens until it's switched on again), there was too little free memory on the last hold (Basic listened), or too little for Most accurate (Accurate listened). */
  accurateProblem: "failed" | "lowMemory" | "lowMemoryUsedAccurate" | null;
}

/** What one hold did (`voice-typed`). The words themselves are never sent. */
export interface VoiceTyped {
  outcome: "typed" | "tooShort" | "nothingHeard" | "micBlocked" | "noMic" | "micBusy" | "noTarget" | "noWindow" | "keysHeld" | "unavailable" | "failed";
}

/** Where automatic updates are (`updater::policy::Phase`). */
export type UpdatePhase =
  | "notConfigured"
  | "idle"
  | "checking"
  | "upToDate"
  | "available"
  | "downloading"
  | "ready"
  | "applying"
  | "failed";

/** Which step failed (`updater::policy::Failure`). */
export type UpdateFailure = "check" | "download" | "apply";

/** What an update restart would cut off (`updater::policy::Blocker`). */
export type UpdateBlocker = "call" | "transfer" | "voice";

/** Automatic updates for the Update button and Settings › About (`update_status`, the `update-status` event). */
export interface UpdateStatus {
  /** Counts the changes; the store keeps the highest (`lib/ordering`). Optional only for fixtures. */
  rev?: number;
  phase: UpdatePhase;
  /** The version running now. */
  current: string;
  /** The newer release found, while there is one. */
  version: string | null;
  /** The release notes' first paragraph. */
  headline: string | null;
  /** Download progress in percent, when the size is known. */
  progress: number | null;
  failure: UpdateFailure | null;
  /** The portable exe: it can only point at the download. */
  portable: boolean;
  /** "Download updates automatically". */
  auto: boolean;
  /** When the last check finished (ms since the epoch). */
  checkedAt: number | null;
}

/** Restart now's answer when it didn't restart (`updater::ApplyAnswer`). */
export interface UpdateApplyAnswer {
  blocked: UpdateBlocker | null;
  status: UpdateStatus;
}
