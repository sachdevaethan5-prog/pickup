import { defineStore } from "pinia";
import { computed, reactive, ref, watch, type Ref } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import { api, errorMessage, on } from "../lib/ipc";
import type { Screen } from "../lib/update";
import {
  appLabel,
  canClear,
  cleanName,
  formatAddress,
  groupKey,
  inGroup,
  groupConversations,
  isConversation,
  callApp,
  missedCallFor,
  threadKey,
  type Conversation,
} from "../lib/format";
import type { CallRoute } from "../lib/commands";
import { replyAddress, replyReadsConversation, sendOutcome, toastSpec } from "../lib/toastSpec";
import { clearHistory as clearHistoryNow } from "../lib/clearHistory";
import { CALLS_OFF, dialable } from "../lib/availability";
import { useCallsStore } from "../calls/calls";
import { foldChatAppSeen } from "../lib/seen";
import { DEFAULT_REPLIES, parseExamples, parseReplyDefaults } from "../lib/smartReplies";
import { popupDecision, type PopupDecision, type PopupEvent } from "../lib/popup";
import { DEFAULT_FOCUS, FocusSpell, focusSettingsFrom, focusStatus, focusSummary, type HeldSpell } from "../lib/focusMode";
import { isVip, vipIndex } from "../lib/vips";
import { applyZoom, installZoomShortcuts } from "../lib/zoom";
import { ToastLimiter } from "../lib/toastLimiter";
import { TEXT_ID_BASE, TEXT_WAIT_MS, TextNotices, textAsNotification } from "../lib/textNotices";
import { codeIn, findCode } from "../lib/codes";
import { codeEntries, codeToastForMessage, newestCode, type CodeEntry } from "../lib/codeFeed";
import {
  CODE_LIVE_MS,
  DEFAULT_CODE_HOTKEY,
  copiedToastSpec,
  fillFeedback,
  knownHotkey,
  rememberCopied,
  shouldAutoCopy,
} from "../lib/codeFill";
import { DEFAULT_QUICK_TEXT_HOTKEY, knownQuickTextHotkey } from "../lib/quickText";
import { MESSAGES_APP, PHONE_APP } from "../lib/format";
import { toastBody } from "../lib/attachments";
import { connectionSentence } from "../lib/connectionStatus";
import { batteryAlert, restoreBatteryAlerted, saveBatteryAlerted } from "../lib/battery";
import { isAddressLike, normalizeAddress } from "../lib/address";
import { byArrival, missingMessages, RESYNC_LIMIT, settledMessages, shouldResync, warmDue } from "../lib/messageSync";
import { canSeeWindow } from "../lib/attention";
import {
  callsEnded,
  IDLE as CALL_PAUSE_IDLE,
  missedCall,
  nextTick,
  OFFER_AFTER_MS,
  OFFER_TEXT,
  resumePressed,
  ringStarted,
  ringStopped,
  tick as callPauseTick,
  type CallPause,
  type CallPauseNext,
} from "../lib/callPause";
import { arrivedDuringGap, GAP_COLLECT_MS, gapSummaryText, planGapPopups } from "../lib/reconnectPopups";
import type { ToastSpec } from "../types/protocol";
import { isKnownConversation, linksTrusted, outgoingAddresses, senderIndex, senderMayToast } from "../lib/senders";
import type {
  CallRecord,
  CodeFilled,
  CodeHotkeyStatus,
  Contact,
  DeviceStatus,
  SmsMessage,
  GroupSending,
  TextGroup,
  ToGroup,
  DiscoveredDevice,
  FocusState,
  MediaCommand,
  NowPlaying,
  PhoneCalls,
  PairingRequest,
  PhoneNotification,
  SearchResults,
  ShareState,
  ToastPressed,
  NotchPart,
  UiSettings,
} from "../types/protocol";
import { trackLines } from "../lib/playback";
import { nextShowConnect, shouldWatchSwitches } from "../lib/connectFlow";
import {
  CHECKING_MAX_MS,
  phoneSwitches,
  switchCheckDue,
  switchesPending as anySwitchPending,
  type SwitchContext,
} from "../lib/phoneSwitches";
import { notesUpTo, RELEASE_NOTES, whatsNewToShow, type ReleaseNote } from "../lib/whatsNew";
import { coalesce, nextFrame } from "../lib/coalesce";
import { isCurrent, NewestRev, SnapshotGuard } from "../lib/ordering";
import { retryDelay, settleAll, START_FAILED, STILL_LOADING, type StartupRead } from "../lib/startup";
import {
  awaitingShareAnswer,
  NOT_SHARING,
  previewsHidden,
  SHARE_UNKNOWN,
  SHARE_WATCH_START,
  shareBanner,
  type ShareWatch,
  shareWatchAnswered,
  shareWatchAsked,
  stillRevealed,
} from "../lib/sharePrivacy";
import { useTugboatStore } from "./tugboat";
import { useDevToolsStore } from "./devtools";
import { usePickupsStore } from "./pickups";
import type { PickupKind } from "../lib/pickups";
import { reminderTitle, type Reminder } from "../lib/reminders";

const PAGE = 100;

/** A fresh quiet-hours schedule, off, defaulting to a typical overnight window. */
const DEFAULT_QUIET_HOURS = { enabled: false, start: "22:00", end: "07:00", days: [] as number[] };

export type SettingsSection =
  | "home"
  | "iphone"
  | "notifications"
  | "quiet"
  | "messages"
  | "calls"
  | "codes"
  | "voice"
  | "keys"
  | "developer"
  | "privacy"
  | "about";
const SEEN_KEEP = 300;
/** How many cleared-code message ids to remember (they expire from the Feed in minutes anyway). */
const CLEARED_CODES_KEEP = 200;
/** A text and an ANCS notification carry the same code if they're this close: don't pop up twice. */
const CODE_TOAST_WINDOW_MS = 10 * 60 * 1000;
/** The low-battery pop-up's toast id: outside notification and code-text ids, so a press only opens tug. */
const BATTERY_TOAST_ID = 2_000_000_000;
/** The "N more notifications" pop-up (the limiter's overflow): outside notification ids, a press opens tug. */
const OVERFLOW_TOAST_ID = 2_000_000_001;
/** The "arrived while your iPhone was reconnecting" summary pop-up: likewise, a press opens tug. */
const GAP_TOAST_ID = 2_000_000_002;
/** The type-the-code shortcut's small confirmation: one at a time (a new one replaces it); a press opens tug. */
const CODE_FILL_TOAST_ID = 2_000_000_003;
/** Focus mode's "While you were focused" summary: one at a time; a press opens the Feed. */
const FOCUS_TOAST_ID = 2_000_000_004;
/** Reminders whose notification is gone get pop-up ids from here (a thousand, reused in turn). */
const REMINDER_TOAST_BASE = 2_100_000_000;

const EMPTY_STATUS: DeviceStatus = {
  radio: "unknown",
  peripheralSupported: null,
  advertising: "off",
  device: null,
  connection: "noDevice",
  battery: null,
  services: { notifications: false, media: false, battery: false, messages: false },
  lastError: null,
  lastErrorAt: null,
  pairingStale: false,
  awaitingPhoneAllow: false,
  awaitingUnlock: false,
  reconnecting: false,
  messagesError: null,
  contactsError: null,
  contactsShared: false,
  contactsOff: false,
  textsPairing: "unknown",
  textsDevice: null,
  liveTexts: "off",
};

const EMPTY_NOW_PLAYING: NowPlaying = {
  player: null,
  state: "unknown",
  rate: null,
  elapsed: null,
  elapsedAt: null,
  volume: null,
  title: null,
  artist: null,
  album: null,
  duration: null,
  repeat: null,
  available: [],
};

/** A send the iPhone didn't take; the message stays in the conversation with Retry. */
const NOT_SENT = "Your iPhone didn't send that text. Use Retry when it's nearby.";

/** Something was done from the PC instead of the phone: Pickups saved (stores/pickups). */
function savedPickup(kind: PickupKind) {
  void usePickupsStore().count(kind);
}

/** How a send went: "error" means nothing was recorded, so the box keeps the text. */
type SendOutcome = "sent" | "unconfirmed" | "failed" | "error";

export const useTugStore = defineStore("pickup", () => {
  const status = ref<DeviceStatus>(EMPTY_STATUS);
  /** The backend's status has arrived; until then `status` is a placeholder that says "noDevice". */
  const statusKnown = ref(false);
  const nowPlaying = ref<NowPlaying>(EMPTY_NOW_PLAYING);
  /** Now Playing updates, applied once per frame (lib/coalesce), so a song change renders once. */
  const nowPlayingUpdates = coalesce<NowPlaying>((np) => applyNowPlaying(np), nextFrame);
  /** The newest Now Playing event so far, so an older one can't take a newer one's place in the frame wait. */
  const nowPlayingRev = new NewestRev();
  /** Only ever replace Now Playing with a copy at least as new (see lib/ordering). */
  function applyNowPlaying(np: NowPlaying) {
    if (isCurrent(np, nowPlaying.value)) nowPlaying.value = np;
  }
  /** Newest first. */
  const notifications = ref<PhoneNotification[]>([]);
  /** Keeps a notification list read from undoing an event that landed while it was in flight. */
  const rowGuard = new SnapshotGuard();
  /** Messages from message access (MAP), oldest first. */
  const messages = ref<SmsMessage[]>([]);
  const contacts = ref<Contact[]>([]);
  /** The phone's recent calls (PBAP call history), newest first. */
  const calls = ref<CallRecord[]>([]);
  const hasMore = ref(true);
  const discovered = ref<DiscoveredDevice[]>([]);
  const pairingRequest = ref<PairingRequest | null>(null);
  const settings = ref<UiSettings>({
    toasts: true,
    doNotDisturb: false,
    allowedApps: [],
    mutedApps: [],
    quietHours: { ...DEFAULT_QUIET_HOURS },
    vips: [],
    muteCalls: false,
    closeToTray: true,
    appIcons: true,
    albumArt: true,
    lowBattery: false,
    popupSound: true,
    alwaysOnNotch: true,
    notchHides: [],
    lineNames: ["", ""],
    desktopPlace: "middle",
    dialing: false,
    filterUnknown: true,
    knownSenders: [],
    autoCopyCodes: true,
    typeCodeHotkey: true,
    typeCodeKeys: DEFAULT_CODE_HOTKEY,
    quickTextHotkey: false,
    quickTextKeys: DEFAULT_QUICK_TEXT_HOTKEY,
    smartReplies: true,
    emojiShortcuts: true,
    smartReplyDefaults: [...DEFAULT_REPLIES],
    replyExamples: "",
    hidePreviewsWhileSharing: true,
    pauseMediaOnCall: true,
    notificationsOnly: false,
    focus: { ...DEFAULT_FOCUS },
  });
  /** The type-the-code shortcut as the backend registered it (Settings shows "in use" from this). */
  const codeHotkey = ref<CodeHotkeyStatus>({ state: "off", keys: DEFAULT_CODE_HOTKEY });
  /** The quick text shortcut as the backend registered it (off until switched on in Settings › Messages). */
  const quickTextHotkey = ref<CodeHotkeyStatus>({ state: "off", keys: DEFAULT_QUICK_TEXT_HOTKEY });

  /** Who is a VIP (always let through), rebuilt when the list or the contacts change. */
  const vips = computed(() => vipIndex(settings.value.vips, contacts.value));
  /** The pop-up policy event for a notification: its app, whether it's a call or a code, and VIP status. */
  function popupEventFor(n: PhoneNotification): PopupEvent {
    const address = n.appId === MESSAGES_APP ? replyAddress(n, messages.value, contacts.value) : null;
    return {
      appId: n.appId,
      isCall: n.category === "incomingCall",
      isVip: isVip(vips.value, { name: n.from ?? n.title, address }),
      isCode: codeIn(n) !== null,
    };
  }

  /** Suggested replies as they're set, and what you wrote yourself, so they sound like you (lib/smartReplies). */
  const replyOptions = computed(() => ({
    enabled: settings.value.smartReplies,
    defaults: settings.value.smartReplyDefaults,
    examples: parseExamples(settings.value.replyExamples),
    sent: messages.value.filter((m) => m.direction === "out").map((m) => m.body),
  }));

  /** Who counts as a known sender (contacts, numbers you've texted, ones you moved), for Filter unknown senders. */
  const senders = computed(() => senderIndex(contacts.value, outgoingAddresses(messages.value), settings.value.knownSenders));
  /** With the filter off, everyone is treated as known, exactly as before it existed. */
  function isKnown(c: Pick<Conversation, "appId" | "contact" | "addresses" | "people">): boolean {
    return !settings.value.filterUnknown || isKnownConversation(c, senders.value);
  }
  /**
   * Whether web links in this conversation or notification may be one click (lib/senders
   * `linksTrusted`): Messages from a contact, a number you've texted or one you moved, whatever
   * Filter unknown senders says. Everything else keeps its links as plain text.
   */
  function trustsLinksFrom(c: Pick<Conversation, "appId" | "contact" | "addresses" | "people">): boolean {
    return linksTrusted(c, senders.value);
  }

  /** App icons as data URIs by app id; null = the App Store has none (initials instead). */
  const appIcons = ref<Record<string, string | null>>({});
  const iconRequests = new Set<string>();
  /** App websites by app id (from the App Store), for "Open" on apps without a known page. */
  const appWebsites = ref<Record<string, string | null>>({});
  const websiteRequests = new Set<string>();
  function websiteFor(appId: string): string | null {
    if (!settings.value.appIcons) return null;
    if (!(appId in appWebsites.value) && !websiteRequests.has(appId)) {
      websiteRequests.add(appId);
      api
        .appWebsite(appId)
        .then((url) => (appWebsites.value = { ...appWebsites.value, [appId]: url }))
        .catch(() => undefined);
    }
    return appWebsites.value[appId] ?? null;
  }

  /** The app's real icon, asked for the first time it's needed (then cached on disk by the backend). */
  function iconFor(appId: string): string | null {
    if (!settings.value.appIcons) return null;
    if (!(appId in appIcons.value) && !iconRequests.has(appId)) {
      iconRequests.add(appId);
      api
        .appIcon(appId)
        .then((uri) => (appIcons.value = { ...appIcons.value, [appId]: uri }))
        // Offline or the lookup failed: initials for now, asked again next launch.
        .catch(() => undefined);
    }
    return appIcons.value[appId] ?? null;
  }

  /** Contact photos as data URIs, keyed by the lookup (a number or a name); null = no photo (initials). */
  const contactPhotos = ref<Record<string, string | null>>({});
  const photoRequests = new Set<string>();
  /**
   * A contact's photo for their avatar, asked the first time it's shown (then cached by the
   * backend). `key` is a phone number or the name on the avatar; the backend resolves either.
   * Returns null until it arrives, and whenever the iPhone shares no photo — the avatar shows
   * initials in the meantime.
   */
  function contactPhoto(key: string | null | undefined): string | null {
    if (!key) return null;
    if (!(key in contactPhotos.value) && !photoRequests.has(key)) {
      photoRequests.add(key);
      api
        .contactPhoto(key)
        .then((uri) => (contactPhotos.value = { ...contactPhotos.value, [key]: uri }))
        // Not shared yet, or the lookup failed: initials for now, asked again on the next sync.
        .catch(() => undefined);
    }
    return contactPhotos.value[key] ?? null;
  }
  const advertiseEnabled = ref(true);
  /** Presses of the visibility switch, so only the newest may put it back. */
  let advertisePresses = 0;
  /** Start with Windows. Mirrors the real autostart registry entry, not a stored setting. */
  const autostartEnabled = ref(false);
  const zoom = ref(1);
  /**
   * The "Connect your iPhone" panel stands in for the Feed while the user sets up their iPhone, and
   * yields once notifications work (lib/connectFlow). The latch only engages when there's no device
   * after the real status is known, so an upgrader whose paired phone is merely reconnecting at
   * launch lands straight on the Feed and never sees it; Start over clears the device and brings it
   * back. Settings › iPhone shows the same panel component regardless of this flag.
   */
  const showConnect = ref(false);
  /** "Skip for now" on the panel's switches: let it yield with optional switches still off. */
  const connectSkipped = ref(false);
  /** Pair again (the iPhone forgot this PC) is under way: its buttons wait, so one press is one removal. */
  const pairingAgain = ref(false);
  /** Why the last Pair / Use on the Connect panel didn't take, in the backend's words (null: it did, or none yet). */
  const pairError = ref<string | null>(null);
  /**
   * tug removed this PC's side of a pairing (Start over, Remove, Pair again) and nothing has been
   * paired since. The iPhone still holds its side until Forget This Device is tapped there, and a
   * fresh pairing can end half-done while it does, so the find step says so up front.
   */
  const removedPairing = ref(false);
  /** Pair or Use: remembers why it failed for the panel, and clears the note above once one takes. */
  async function pairWith(fn: () => Promise<void>): Promise<boolean> {
    pairError.value = null;
    try {
      await fn();
      removedPairing.value = false;
      return true;
    } catch (e) {
      pairError.value = errorMessage(e);
      notify("error", pairError.value);
      return false;
    }
  }
  /** Start over / Pair again: unpair what tug paired, and note that the iPhone's side is still there. */
  async function forgetPhone(): Promise<void> {
    if ((await attempt(() => api.forgetDevice().then(() => true))) === true) removedPairing.value = true;
  }
  watch(
    [statusKnown, status, connectSkipped],
    () => {
      showConnect.value = nextShowConnect(showConnect.value, statusKnown.value, status.value, connectSkipped.value);
      // A new setup (no phone) waits for the switches again.
      if (status.value.device == null) connectSkipped.value = false;
    },
    { immediate: true, deep: true },
  );
  const flash = ref<{ kind: "error" | "info"; text: string; action?: { label: string; run: () => void } } | null>(null);
  let flashTimer: number | undefined;

  // --- What's new -----------------------------------------------------------------------
  /** The running app version (from getVersion), null until read / in a plain-browser dev build. */
  const appVersion = ref<string | null>(null);
  /** The newest version whose "What's new" card the user has seen; null until settings load, and
   *  null again means "fresh install" — the first launch records the version silently. */
  const lastSeenVersion = ref<string | null>(null);
  /** The "What's new" card is open. */
  const whatsNewOpen = ref(false);
  /** The release notes the open card is showing (newest first). */
  const whatsNewEntries = ref<ReleaseNote[]>([]);
  /** Notes waiting to be shown once the Connect panel is out of the way (see maybeShowWhatsNew). */
  const pendingWhatsNew = ref<ReleaseNote[]>([]);

  /** Middle-panel view, and the conversation open in Messages. */
  const viewNow = ref<Screen["view"]>("messages");
  /** Going to a screen also leaves Drop's page, which covers whichever one is behind it, even when it's the same one. */
  const view = computed<Screen["view"]>({
    get: () => viewNow.value,
    set: (v) => {
      viewNow.value = v;
      useTugboatStore().leave();
    },
  });
  const settingsSection = ref<SettingsSection>("home");
  /** Where Settings returns to. */
  let viewBeforeSettings: Exclude<Screen["view"], "settings"> = "messages";
  const selectedThread = ref<string | null>(null);
  /** The conversation Messages really shows: the chosen one, or the newest when none was chosen. */
  const shownThread = ref<string | null>(null);
  /** Is this conversation open in front of you, so a text in it needs no notice in the window? */
  const threadInFront = (key: string) =>
    view.value === "messages" && shownThread.value === key && pageVisible.value && !useTugboatStore().open;
  /** A new conversation being started from the + button, before any message exists. */
  const composeTo = ref<{ address: string; name: string } | null>(null);
  /** The New message picker (+ or Ctrl+N). */
  const pickerOpen = ref(false);
  /** The quick text composer, opened by its global shortcut from any app (lib/quickText). */
  const quickTextOpen = ref(false);
  /** Universal search (Ctrl+K or the search box). */
  const searchOpen = ref(false);
  /** What universal search opens with, once (a Ctrl+K text that couldn't be sent comes back). */
  const searchDraft = ref("");
  /** Ringing calls whose card was answered or hidden here; their Feed row stays until the phone drops them. */
  const callsHandled = ref<number[]>([]);
  /** The call ringing on the phone right now (newest first), for the incoming-call card. */
  const ringing = computed(
    () =>
      notifications.value.find(
        (n) => n.category === "incomingCall" && n.live && n.removedAt == null && !callsHandled.value.includes(n.id),
      ) ?? null,
  );
  /** Something is covering the main view, so whatever is behind it isn't being looked at. */
  const overlayOpen = computed(
    () =>
      searchOpen.value ||
      pickerOpen.value ||
      quickTextOpen.value ||
      whatsNewOpen.value ||
      useTugboatStore().open ||
      !!useDevToolsStore().confirm ||
      !!pairingRequest.value ||
      !!ringing.value,
  );

  function openSettings(section: SettingsSection = "home") {
    if (view.value !== "settings") viewBeforeSettings = view.value;
    settingsSection.value = section;
    view.value = "settings";
  }

  function closeSettings() {
    if (view.value === "settings") view.value = viewBeforeSettings;
  }
  let watchRenew: number | undefined;
  const pageVisible = ref(document.visibilityState === "visible");
  const windowFocused = ref(document.hasFocus());
  /**
   * Someone can see the main view right now: the window is shown, focused and nothing covers it
   * (lib/attention). Marking a conversation seen waits for this, so texts that land while tug sits
   * in the tray on the Messages tab still count as unread (tray, taskbar dot, badge).
   */
  const canSee = computed(() =>
    canSeeWindow({ visibility: pageVisible.value ? "visible" : "hidden", focused: windowFocused.value, overlayOpen: overlayOpen.value }),
  );

  // --- Pause music and videos on this PC while the iPhone rings (lib/callPause decides when; the
  // backend's pc_media/ picks what to pause and plays only what's still as tug left it). ---
  /** The call ringing on the phone, card or not: hiding the card here doesn't stop the ringing. */
  const phoneRinging = computed(
    () => notifications.value.find((n) => n.category === "incomingCall" && n.live && n.removedAt == null)?.id ?? null,
  );
  let callPause: CallPause = CALL_PAUSE_IDLE;
  let callPauseTimer: number | undefined;
  /** Answer (true) or Decline pressed here, by call, so the ringing's end can say how it ended. */
  const callAnswers = new Map<number, boolean>();
  /**
   * Pause, play and let go run one after another: a call declined while the pause is still on its
   * way must play again what that pause held, not find nothing to play. Resolves to how many
   * things tug holds paused.
   */
  let pcMedia: Promise<number> = Promise.resolve(0);
  function queuePcMedia(run: () => Promise<number>) {
    pcMedia = pcMedia.then(run).catch(() => 0);
  }
  /** Resume is waiting for someone to see it. */
  const resumeOffered = ref(false);
  function stepCallPause(next: CallPauseNext) {
    callPause = next.state;
    window.clearTimeout(callPauseTimer);
    callPauseTimer = undefined;
    const at = nextTick(callPause);
    if (at != null) {
      callPauseTimer = window.setTimeout(() => stepCallPause(callPauseTick(callPause, Date.now())), Math.max(0, at - Date.now()));
    }
    if (next.step !== null) resumeOffered.value = false;
    if (next.step === "pause") queuePcMedia(() => api.pcMediaPause());
    else if (next.step === "resume") queuePcMedia(() => api.pcMediaResume().then(() => 0));
    else if (next.step === "release") queuePcMedia(() => api.pcMediaRelease().then(() => 0));
    else if (next.step === "offer") {
      // Only when something was paused, and still on offer by the time the pause has answered.
      // A moment later, so an iPhone that reports the call has said so.
      void pcMedia.then((held) => {
        window.setTimeout(() => {
          if (held > 0 && callPause.phase === "answered") resumeOffered.value = true;
        }, OFFER_AFTER_MS);
      });
    }
  }
  /** A call is going on, as the iPhone says since iOS 27. While Bluetooth is down it stays as it was. */
  const onCall = ref(false);
  function setPhoneCalls(p: PhoneCalls) {
    if (!p.known) return;
    const now = p.calls.some((c) => c.talking);
    const ended = onCall.value && !now;
    onCall.value = now;
    if (ended) stepCallPause(callsEnded(callPause));
  }
  watch(phoneRinging, (now, before) => {
    if (before != null && before !== now) {
      const answered = callAnswers.get(before);
      callAnswers.delete(before);
      const how = answered === undefined ? "unknown" : answered ? "answered" : "declined";
      stepCallPause(ringStopped(callPause, before, how, Date.now()));
    }
    if (now != null && now !== before) stepCallPause(ringStarted(callPause, now, settings.value.pauseMediaOnCall));
  });
  // The offer shows once tug is in front, after anything already on the flash (Answered) has gone.
  // Never during a call the iPhone reports the end of: then it plays again by itself.
  watch([resumeOffered, canSee, flash, onCall], ([offered, seen, showing, talking]) => {
    if (!offered || !seen || showing || talking) return;
    resumeOffered.value = false;
    notify("info", OFFER_TEXT, { label: "Resume", run: () => stepCallPause(resumePressed(callPause)) });
  });

  // --- Hide previews while sharing or presenting (lib/sharePrivacy; the backend's share_privacy/
  // decides, and hides pop-up text itself). One source: the backend's answer plus this setting. ---
  const screenShare = ref<ShareState>(NOT_SHARING);
  /** "Show anyway" for the share in progress; forgotten when sharing stops. */
  const shareRevealed = ref(false);
  /** Which ask of `screen_share_watch` is newest, and whether it has been answered. */
  const shareWatch = ref<ShareWatch>(SHARE_WATCH_START);
  const previewsHiddenNow = computed(() =>
    previewsHidden(
      settings.value.hidePreviewsWhileSharing,
      screenShare.value,
      shareRevealed.value,
      awaitingShareAnswer(shareWatch.value, pageVisible.value, settings.value.hidePreviewsWhileSharing),
    ),
  );
  const shareBannerText = computed(() =>
    shareBanner(settings.value.hidePreviewsWhileSharing, screenShare.value, shareRevealed.value),
  );
  function setScreenShare(s: ShareState) {
    screenShare.value = s;
    shareRevealed.value = stillRevealed(shareRevealed.value, s);
  }
  function showPreviewsAnyway() {
    shareRevealed.value = true;
  }
  function hidePreviewsAgain() {
    shareRevealed.value = false;
  }
  /**
   * The backend looks every 2 s only while the window is on screen (or while hiding is on, until it
   * clears); hidden in the tray with nothing hidden, it doesn't look at all. Tell it when that changes.
   */
  let shareWatching: boolean | null = null;
  function syncShareWatch() {
    const on = pageVisible.value && settings.value.hidePreviewsWhileSharing;
    if (on === shareWatching) return;
    shareWatching = on;
    // Until this ask is answered, previews on screen count as hidden (no flash of an old answer).
    shareWatch.value = shareWatchAsked(shareWatch.value);
    const episode = shareWatch.value.episode;
    void api
      .screenShareWatch(on)
      .then(setScreenShare)
      // No answer at all: stay hidden, and say tug couldn't check (with Show anyway).
      .catch(() => (on ? setScreenShare(SHARE_UNKNOWN) : undefined))
      .finally(() => (shareWatch.value = shareWatchAnswered(shareWatch.value, episode)));
  }
  watch([pageVisible, () => settings.value.hidePreviewsWhileSharing], () => {
    if (started) syncShareWatch();
  });

  /** What's written and not sent yet, by conversation. Only in memory. */
  const drafts = reactive(new Map<string, string>());
  /**
   * The newest text each draft answers, from when it was begun. If that turns out to be a group's, the
   * draft isn't sent to one person.
   */
  const answering = new Map<string, number>();
  function setDraft(key: string, text: string) {
    if (text && !drafts.get(key)) {
      const c = groupConversations([], messages.value, contacts.value).find((x) => x.key === key);
      const newest = c?.items.filter((i) => i.kind === "message" && i.m.direction === "in").at(-1);
      if (newest?.kind === "message") answering.set(key, newest.m.id);
      else answering.delete(key);
    }
    drafts.set(key, text);
  }

  const onWindowBlur = () => {
    windowFocused.value = false;
    leftWindow();
  };
  const onWindowFocus = () => {
    windowFocused.value = true;
    cameBack();
  };
  // Registered in init() and removed in dispose(), so it's torn down with the rest (see teardown).
  const onVisibilityChange = () => {
    pageVisible.value = document.visibilityState === "visible";
    if (document.hidden) leftWindow();
    else {
      // The minute clock skips its ticks while hidden: catch the code rows up now.
      if (clockTimer !== undefined) clock.value = Date.now();
      cameBack();
    }
  };

  /**
   * Since when tug has been out of sight (hidden in the tray, minimized or unfocused); null while
   * it's in front. Coming back after a while re-reads the newest texts and adds any the window
   * never got an event for (lib/messageSync), so a missed event can't leave a text out of its
   * conversation until a restart. Cheap: one local read of RESYNC_LIMIT rows, at most once per return.
   */
  let awaySince: number | null = document.hidden || !document.hasFocus() ? Date.now() : null;
  function leftWindow() {
    awaySince ??= Date.now();
  }
  function cameBack() {
    if (document.hidden) return;
    const due = shouldResync(awaySince, Date.now());
    awaySince = null;
    if (!due || !messagesReady) return;
    void api
      .listMessages(RESYNC_LIMIT)
      .then((list) => addMissingMessages(settledMessages(list, Date.now()), "recent texts"))
      .catch(() => undefined);
    // Notifications too: a missed `notification` or `notification-removed` event would otherwise
    // leave one out of the Feed, or still showing after it was cleared on the phone (removedAt,
    // live), until a restart.
    void refreshLoadedNotifications();
  }
  // The switches get flipped on the phone, with tug on any screen or in the tray. So for the
  // first minutes after launch or pairing, check fast whenever one is still off, too.
  const FRESH_MS = 5 * 60 * 1000;
  const fresh = ref(true);
  let freshTimer = window.setTimeout(() => (fresh.value = false), FRESH_MS);
  watch(
    () => status.value.device?.id,
    (id) => {
      if (!id) return;
      // A fresh connection reopens the fast-check window; the renew interval below owns its own
      // lifecycle (set when watching turns on, cleared on re-run and in dispose), so leave it be.
      fresh.value = true;
      window.clearTimeout(freshTimer);
      freshTimer = window.setTimeout(() => (fresh.value = false), FRESH_MS);
    },
  );
  // When answers about the switches became possible, so "Checking…" is bounded (CHECKING_MAX_MS)
  // and never shows forever. `switchNow` ticks once more at the bound to flip it.
  const connectedSince = ref<number | null>(null);
  const messagesSince = ref<number | null>(null);
  const switchNow = ref(Date.now());
  let switchTimer: number | undefined;
  function markSince(target: typeof connectedSince, up: boolean) {
    if (up === (target.value != null)) return;
    target.value = up ? Date.now() : null;
    switchNow.value = Date.now();
    window.clearTimeout(switchTimer);
    switchTimer = window.setTimeout(() => (switchNow.value = Date.now()), CHECKING_MAX_MS + 250);
  }
  watch(() => status.value.connection === "connected", (up) => markSince(connectedSince, up), { immediate: true });
  watch(() => status.value.services.messages, (up) => markSince(messagesSince, up), { immediate: true });
  const switchContext = computed<SwitchContext>(() => ({
    now: switchNow.value,
    connectedSince: connectedSince.value,
    messagesSince: messagesSince.value,
    savedContacts: contacts.value.length,
  }));
  /** The iPhone's three switches: the one source every surface reads (card, health, nudge, copy). */
  const switches = computed(() => phoneSwitches(status.value, switchContext.value));
  // Not "no contacts saved": names kept from before a re-pair hid a Sync Contacts that was off.
  const switchesPending = computed(() => !!status.value.device && anySwitchPending(switches.value));
  /**
   * Ask the phone about its switches now ("Check again"). At most one per SWITCH_CHECK_GAP_MS.
   * Coming back to tug's window doesn't ask: Sync Contacts is a whole phonebook connection, so the
   * backend checks it on its own schedule, and every few seconds while the switches are on screen.
   */
  let lastSwitchCheck: number | null = null;
  function checkSwitches() {
    if (!status.value.device) return;
    const now = Date.now();
    if (!switchCheckDue(lastSwitchCheck, now)) return;
    lastSwitchCheck = now;
    void api.checkSwitches().catch(() => undefined);
  }
  /**
   * The Connect panel is on screen and tug is visible: the Feed stand-in (showConnect) outside
   * Settings, or Settings › iPhone. The same component shows in both places; watching keys off its
   * visibility so flipping a switch on the phone turns green within a couple of seconds.
   */
  const connectPanelVisible = computed(
    () =>
      pageVisible.value &&
      (view.value === "settings" ? settingsSection.value === "iphone" : showConnect.value),
  );
  // Sync Contacts is checked quickly only while the switches are actually on screen (not during
  // setup's fresh window with tug in the tray): each check is a phonebook connection.
  let switchesRenew: number | undefined;
  watch(
    () => connectPanelVisible.value && !!status.value.device,
    (on) => {
      void api.setSwitchesVisible(on).catch(() => undefined);
      // The backend lets it lapse after 90 s unless renewed, like `setWatching`.
      window.clearInterval(switchesRenew);
      if (on) switchesRenew = window.setInterval(() => void api.setSwitchesVisible(true).catch(() => undefined), 45_000);
    },
    { immediate: true },
  );
  watch(
    () =>
      shouldWatchSwitches({
        panelVisible: connectPanelVisible.value,
        fresh: fresh.value,
        switchesPending: switchesPending.value,
      }),
    (on) => {
      void api.setWatching(on).catch(() => undefined);
      // The backend lets fast checks lapse after 90 s unless renewed, so a missed "off"
      // can't leave the phone polled every 2 s; renew while they're wanted.
      window.clearInterval(watchRenew);
      if (on) watchRenew = window.setInterval(() => void api.setWatching(true).catch(() => undefined), 45_000);
    },
    { immediate: true },
  );

  /**
   * An item to scroll to and highlight after navigating from search: `m<id>` (a text), `n<id>` (a
   * notification) or `c<key>` (a recent call, keyed by `callKeys`).
   */
  const focusItem = ref<string | null>(null);

  /** When each feed entry (conversation or app stack) was last looked at. */
  const seen = ref<Record<string, number>>({});
  /** History from before tug started tracking "seen" never counts as new. */
  const seenSince = ref(Date.now());
  /** Code-text rows the user cleared from the Feed (hidden, not deleted); persisted in `ui.clearedCodes`. */
  const clearedCodes = ref<number[]>([]);
  /**
   * The one-time hint under a conversation ("Texts you send from tug show here…") was dismissed;
   * persisted in `ui.sentHintDismissed`. True until settings load, so it never flashes.
   */
  const sentHintDismissed = ref(true);
  function dismissSentHint() {
    sentHintDismissed.value = true;
    void attempt(() => api.setSetting("ui.sentHintDismissed", "true"));
  }
  /** Ticks each minute so the code Feed drops rows once their texts age out of the recency window. */
  const clock = ref(Date.now());
  let clockTimer: number | undefined;

  /**
   * Verification codes that arrived as texts but never raised a notification, shown in the Feed with
   * a Copy code button. Derived from messages, de-duped against any notification that carried the
   * same code, and filtered by the cleared list — no stored state beyond the handful of cleared ids.
   */
  const codeFeed = computed<CodeEntry[]>(() =>
    codeEntries(messages.value, notifications.value, {
      now: clock.value,
      cleared: clearedCodes.value,
      contacts: contacts.value,
    }),
  );

  const connected = computed(() => status.value.connection === "connected");

  /** A short message at the bottom; with an action (e.g. Undo) it stays a little longer. */
  function notify(kind: "error" | "info", text: string, action?: { label: string; run: () => void }) {
    flash.value = { kind, text, action };
    window.clearTimeout(flashTimer);
    const ms = action ? 8000 : kind === "info" ? 2500 : 5000;
    flashTimer = window.setTimeout(() => (flash.value = null), ms);
  }

  async function attempt<T>(fn: () => Promise<T>): Promise<T | undefined> {
    try {
      return await fn();
    } catch (e) {
      notify("error", errorMessage(e));
      return undefined;
    }
  }

  function upsert(list: PhoneNotification[], n: PhoneNotification): boolean {
    const i = list.findIndex((x) => x.id === n.id);
    if (i >= 0) {
      list[i] = n;
      return false;
    }
    // Ids are monotonic, so newest-first order is id-descending.
    const at = list.findIndex((x) => x.id < n.id);
    list.splice(at < 0 ? list.length : at, 0, n);
    return true;
  }

  /** Returns true when the message is new (so a live code text can pop up; an update doesn't). */
  function upsertMessage(m: SmsMessage): boolean {
    const i = messages.value.findIndex((x) => x.id === m.id);
    if (i >= 0) {
      messages.value[i] = m;
      // Its group became known after it was told: pressing the notch opens the group.
      if (m.groupId != null && newText.value?.id === TEXT_ID_BASE + m.id && !newText.value.thread) {
        newText.value = textAsNotification(m, contacts.value);
      }
      return false;
    }
    messages.value.push(m);
    return true;
  }

  // --- Groups (src-tauri groups). A group's text has its id and name; the list says who is in it. ---
  const textGroups = ref<TextGroup[]>([]);
  function setTextGroups(list: TextGroup[]) {
    textGroups.value = list;
    const titles = new Map(list.map((g) => [g.id, g.title]));
    // New objects only where it changed, so nothing else is drawn again.
    messages.value = messages.value.map((m) => {
      const title = m.groupId == null ? undefined : titles.get(m.groupId);
      return title === undefined || title === m.groupName ? m : { ...m, groupName: title };
    });
  }
  /**
   * Give a group the name it has in Messages. "taken" when another one has it: `together` makes the
   * two one, which can't be undone.
   */
  async function nameTextGroup(group: number, name: string, together = false): Promise<"ok" | "taken" | "error"> {
    try {
      const id = await api.nameTextGroup(group, name, together);
      if (id === null) return "taken";
      if (id !== group && selectedThread.value === groupKey(group)) selectedThread.value = groupKey(id);
      return "ok";
    } catch (e) {
      notify("error", errorMessage(e));
      return "error";
    }
  }
  /** Look on the iPhone's screen who is in this group, and which texts are its. */
  async function readTextGroup(group: number): Promise<string | null> {
    try {
      return (await api.readTextGroup(group)) ? null : "Nobody new.";
    } catch (e) {
      return errorMessage(e);
    }
  }
  /**
   * Whether Pickup may use Messages on the iPhone's screen, the only way to answer a group. Until that's
   * known it counts as yes: the backend looks again before it sends.
   */
  const groupsAnswerable = ref(true);
  async function lookAtPhoneLink() {
    groupsAnswerable.value = (await api.phoneLinkStatus()).ready;
  }
  // It's switched on in Settings.
  watch(
    () => view.value,
    (_, was) => was === "settings" && void lookAtPhoneLink().catch(() => undefined),
  );
  const answerable = () => ({ list: textGroups.value, can: groupsAnswerable.value });

  /** What there is to say about your texts to groups that aren't simply on their way or sent, by text. */
  const groupSending = ref<Record<number, GroupSending>>({});
  function setGroupSending(s: GroupSending) {
    const { [s.id]: _, ...rest } = groupSending.value;
    groupSending.value = s.now === "waiting" || s.now === "locked" ? { ...rest, [s.id]: s } : rest;
    if (s.now === "takenBack") messages.value = messages.value.filter((m) => m.id !== s.id);
  }
  /** "Don't send", while it waits for the iPhone: its words come back into the box. */
  const dontSendToGroup = (id: number) => attempt(() => api.dontSendToGroup(id));
  /** Under what's in the conversation's box already. */
  function backInTheBox(key: string, text: string) {
    setDraft(key, [drafts.get(key), text].filter((t) => t?.trim()).join("\n"));
  }

  /** Answer a group. On the iPhone's screen, or not at all. */
  async function sendToGroup(group: number, text: string): Promise<SendOutcome> {
    return wentToGroup(group, () => api.sendToGroup(group, text));
  }
  async function wentToGroup(group: number, go: () => Promise<ToGroup>): Promise<SendOutcome> {
    try {
      const { message, why, locked, takenBack } = await go();
      if (takenBack) {
        setGroupSending({ id: message.id, now: "takenBack", says: null });
        backInTheBox(groupKey(group), message.body);
        return "error";
      }
      upsertMessage(message);
      const outcome = sendOutcome(message);
      // The conversation says those itself.
      if (why && !((locked || message.status === "unconfirmed") && threadInFront(groupKey(group)))) notify("error", why);
      if (outcome !== "failed") savedPickup("reply");
      if (outcome === "sent") {
        const c = groupConversations(notifications.value, messages.value, contacts.value).find((x) => x.groupId === group);
        if (c) readConversation(c);
      }
      return outcome;
    } catch (e) {
      notify("error", errorMessage(e));
      return "error";
    }
  }

  /**
   * Add any of these stored texts the window doesn't have (never overwriting one it has; see
   * lib/messageSync). Texts normally arrive as `message` events, so finding one missing means an
   * event never reached the window: say so in the log (counts only), next to the backend's account.
   */
  function addMissingMessages(list: SmsMessage[], what: string) {
    const add = missingMessages(messages.value, list);
    if (!add.length) return;
    messages.value = [...messages.value, ...add].sort(byArrival);
    void api.logFrontendError("note", "MissedText", `${what} missing from the window (${add.length}); added`, "").catch(() => undefined);
  }

  // --- New texts (lib/textNotices): the notch and the pop-ups both go by this. ---
  const textNotices = new TextNotices();
  /** The text that came in last: its notification, or the text itself when the phone sent none. */
  const newText = ref<PhoneNotification | null>(null);
  function tellText(n: PhoneNotification) {
    // One that waited for its notification never replaces a newer one.
    if (!newText.value || n.receivedAt >= newText.value.receivedAt) newText.value = n;
  }
  /** A text just came over message access: told without a notification, if none comes in a moment. */
  function awaitNotification(m: SmsMessage) {
    // A code has its own place in the notch and its own pop-up (maybeToastMessage).
    if (m.direction !== "in" || findCode(m.body)) return;
    window.setTimeout(async () => {
      await ready;
      // As it is now: its group may have become known meanwhile.
      const now = messages.value.find((x) => x.id === m.id) ?? m;
      const n = textNotices.text(now, notifications.value, contacts.value);
      if (!n) return;
      tellText(n);
      // Pickup in front: the notch says it. Read on the phone before it got here: no pop-up either.
      if ((pageVisible.value && windowFocused.value) || m.unreadOnPhone === false) return;
      void maybeToast(n);
    }, TEXT_WAIT_MS);
  }

  const toasts = new ToastLimiter();
  let toastSummary: number | undefined;
  /**
   * Resolves once the saved settings and contacts are loaded. Listeners go in before the startup
   * reads (so no event is lost), which left a notification arriving in the first moments of a
   * launch judged against the defaults: muted apps, quiet hours, VIPs and known senders not yet
   * known. Every pop-up decision waits for this.
   */
  let markReady: () => void = () => undefined;
  let ready = new Promise<void>((resolve) => (markReady = resolve));
  /** What the settings and Focus mode do with a pop-up right now, for a given event (see lib/popup). */
  const popupDecisionFor = (event: PopupEvent): PopupDecision =>
    popupDecision(event, settings.value, new Date(), focusState.value.active);
  const popupAllowed = (event: PopupEvent) => popupDecisionFor(event) === "show";

  // --- Focus mode (lib/focusMode; the backend's focus_mode/ says when a focus starts and ends).
  // While focused, pop-ups are held (lib/popup), and the end of the focus sums them up in one. ---
  const focusState = ref<FocusState>({ active: false, reason: null });
  const focusSpell = new FocusSpell();
  /** Settings' line while pop-ups are held ("Holding pop-ups now: …"), or null. */
  const focusStatusText = computed(() => focusStatus(settings.value.focus, focusState.value));
  function setFocusState(s: FocusState) {
    const was = focusState.value.active;
    focusState.value = s;
    if (s.active) focusSpell.start(Date.now());
    if (was && !s.active) {
      const spell = focusSpell.end(Date.now());
      if (spell) void showFocusSummary(spell);
    }
  }
  /**
   * The focus ended: one pop-up for what it held, if anything still waits (seen in tug or cleared
   * on the phone since doesn't count). The summary is a pop-up like any other: pop-ups off,
   * Do not disturb and quiet hours hold it too, and everything is in the Feed regardless.
   */
  async function showFocusSummary(spell: HeldSpell) {
    await ready;
    const summary = focusSummary({
      spell,
      now: Date.now(),
      // Held texts without a notification count too.
      notifications: [
        ...notifications.value,
        ...messages.value.filter((m) => spell.held.includes(TEXT_ID_BASE + m.id)).map((m) => textAsNotification(m, contacts.value)),
      ],
      messages: messages.value,
      contacts: contacts.value,
      seenAt: (key) => seen.value[key] ?? seenSince.value,
      isKnown,
      clearedCodes: clearedCodes.value,
    });
    if (!summary || !popupAllowed({ appId: "", isCall: false, isVip: false })) return;
    showInfoToast(FOCUS_TOAST_ID, summary.title, summary.body, "summary");
  }

  // Low phone battery: one pop-up at 20% and one at 10% per discharge (see lib/battery). The mark
  // is saved (ui.batteryAlerted), so restarting tug mid-discharge doesn't announce 20% again.
  let batteryAlerted: number | null = null;
  function setBatteryAlerted(alerted: number | null) {
    if (alerted === batteryAlerted) return;
    batteryAlerted = alerted;
    void api.setSetting("ui.batteryAlerted", saveBatteryAlerted(alerted, Date.now())).catch(() => undefined);
  }
  async function checkBattery(level: number | null) {
    await ready;
    const r = batteryAlert(level, batteryAlerted);
    // An alert that couldn't be shown (switch off, Do not disturb…) isn't used up: it comes
    // when it can. Only a shown alert (or a charge, which resets it) moves the mark.
    if (r.alert == null) {
      setBatteryAlerted(r.alerted);
      return;
    }
    // A low-battery alert is a system pop-up (no app, no VIP): held by pop-ups off, DND,
    // quiet hours or Focus mode, like any other (and shown at the next reading once it can be).
    if (!settings.value.lowBattery) return;
    if (!popupAllowed({ appId: "", isCall: false, isVip: false })) return;
    setBatteryAlerted(r.alerted);
    // Its id sits outside notification ids, so pressing it
    // just opens tug.
    const spec: ToastSpec = {
      id: BATTERY_TOAST_ID,
      title: "iPhone battery low",
      body: `${level}% left. Time to charge it.`,
      name: "",
      replyTo: null,
      markRead: false,
      code: null,
      callBack: false,
      clear: false,
      app: "",
      kind: "battery",
    };
    void api.showToast(spec).catch(() => undefined);
  }

  /**
   * One of tug's own pop-ups (`info`, never hidden while the screen is shared), held like any other
   * by pop-ups off, Do not disturb and quiet hours. A press opens tug. False when it was held.
   */
  async function popInfo(id: number, title: string, body: string): Promise<boolean> {
    await ready; // Do not disturb, quiet hours and Focus mode are loaded by then
    if (!popupAllowed({ appId: "", isCall: false, isVip: false })) return false;
    const spec: ToastSpec = {
      id,
      title,
      body,
      name: "",
      replyTo: null,
      markRead: false,
      code: null,
      callBack: false,
      clear: false,
      app: "",
      kind: "info",
    };
    void api.showToast(spec).catch(() => undefined);
    return true;
  }

  // A one-time code shouldn't pop up twice when it arrives on both an ANCS notification and a MAP
  // text: whichever fires first records the code here and the other stands down for the window.
  const codeToastedAt = new Map<string, number>();
  function recentlyCodeToasted(code: string, now = Date.now()): boolean {
    const last = codeToastedAt.get(code);
    return last !== undefined && now - last < CODE_TOAST_WINDOW_MS;
  }
  function markCodeToasted(code: string, now = Date.now()) {
    codeToastedAt.set(code, now);
    for (const [c, at] of codeToastedAt) if (now - at > CODE_TOAST_WINDOW_MS) codeToastedAt.delete(c);
  }

  // Code fill: codes put on the clipboard automatically, so the same code (notification, then
  // text) is copied once and never clobbers what the person copied in between (lib/codeFill).
  const codesCopiedAt = new Map<string, number>();
  /**
   * Put a freshly arrived code on the clipboard if Settings › Notifications › Copy codes
   * automatically is on and the code qualifies (live, fresh, not copied yet). The backend keeps
   * it out of clipboard history and clears it after 2 minutes. True if it's now on the clipboard.
   * Independent of the pop-up policy: Do not disturb holds the pop-up, not the copy.
   */
  async function autoCopyCode(code: string | null, receivedAt: number, opts: { replayed?: boolean; liveMs?: number } = {}) {
    if (!settings.value.autoCopyCodes || code === null) return false;
    const now = Date.now();
    if (!shouldAutoCopy({ code, receivedAt, now, replayed: opts.replayed ?? false, copied: codesCopiedAt, liveMs: opts.liveMs })) return false;
    // Claimed before the await, so the notification and the text for one code can't both copy it.
    rememberCopied(codesCopiedAt, code, now);
    try {
      // Native only: the webview's clipboard would put the code in Win+V history.
      await api.copyCodePrivately(code);
      return true;
    } catch {
      codesCopiedAt.delete(code);
      return false;
    }
  }

  /** The type-the-code shortcut was pressed: a small pop-up says what happened (never the code). */
  function onCodeFilled(e: CodeFilled) {
    if (e.outcome === "typed") savedPickup("code");
    // Feedback for a key the person just pressed, so Do not disturb doesn't hold it; turning
    // pop-ups off does.
    if (!settings.value.toasts) return;
    const { title, body } = fillFeedback(e, codeHotkey.value.keys);
    showInfoToast(CODE_FILL_TOAST_ID, title, body);
  }

  /**
   * A global shortcut's switch and picker in Settings: turn it on or off, or pick another; the
   * backend says if it's taken. Type-the-code and quick text each get one, with their own settings,
   * status and presses.
   */
  function shortcutSwitch(o: {
    on: "typeCodeHotkey" | "quickTextHotkey";
    keys: "typeCodeKeys" | "quickTextKeys";
    status: Ref<CodeHotkeyStatus>;
    known: (id: string) => string;
    register: (enabled: boolean, keys: string) => Promise<CodeHotkeyStatus>;
  }) {
    /** Presses of the switch and shortcut picker, so only the newest may put them back. */
    let presses = 0;
    const put = (enabled: boolean, keys: string) => {
      const next = { ...settings.value };
      next[o.on] = enabled;
      next[o.keys] = keys;
      settings.value = next;
    };
    return async (enabled: boolean, keys: string) => {
      const press = ++presses;
      const id = o.known(keys);
      const before = { enabled: settings.value[o.on], keys: settings.value[o.keys] };
      const beforeStatus = o.status.value;
      put(enabled, id);
      // Still the newest choice? A later press owns the switch; an older failure mustn't undo it.
      // By press, not by value: on → off → on shows this press's value again after two newer ones.
      const stillMine = () => press === presses && settings.value[o.on] === enabled && settings.value[o.keys] === id;
      const revert = () => {
        if (stillMine()) put(before.enabled, before.keys);
      };
      // Register first: if Windows' side fails outright, nothing was saved and the switch goes back
      // (a shortcut another app holds isn't a failure; it comes back as "inUse" and Settings says so).
      const s = await attempt(() => o.register(enabled, id));
      if (!s) return revert();
      if (stillMine()) o.status.value = s;
      const saved =
        (await attempt(() => api.setSetting(`ui.${o.on}`, JSON.stringify(enabled)).then(() => true))) === true &&
        (await attempt(() => api.setSetting(`ui.${o.keys}`, id).then(() => true))) === true;
      if (saved || !stillMine()) return;
      // Not saved, so it wouldn't survive a restart: put the shortcut back as it was, quietly. (No
      // newer press happened during the saves: `stillMine` said so just above.)
      revert();
      const back = await o.register(before.enabled, before.keys).catch(() => null);
      // A press during that call owns the shortcut and its status now.
      if (press === presses) o.status.value = back ?? beforeStatus;
    };
  }

  /** Settings › Notifications: the type-the-code shortcut. */
  const setCodeHotkey = shortcutSwitch({
    on: "typeCodeHotkey",
    keys: "typeCodeKeys",
    status: codeHotkey,
    known: (id) => knownHotkey(id),
    register: (enabled, keys) => api.setCodeHotkey(enabled, keys),
  });
  /** Settings › Messages: the quick text shortcut. */
  const setQuickTextHotkey = shortcutSwitch({
    on: "quickTextHotkey",
    keys: "quickTextKeys",
    status: quickTextHotkey,
    known: knownQuickTextHotkey,
    register: (enabled, keys) => api.setQuickTextHotkey(enabled, keys),
  });

  /** The quick text shortcut was pressed (Rust has brought tug forward): open the composer. */
  function openQuickText() {
    searchOpen.value = false;
    pickerOpen.value = false;
    quickTextOpen.value = true;
  }

  /**
   * The quick text composer closed. `giveBack` (sent, or cancelled): the app the shortcut was
   * pressed in gets the keyboard back, if tug wasn't already in front then. Without it tug stays,
   * showing why a text didn't go.
   */
  function closeQuickText(giveBack: boolean) {
    if (!quickTextOpen.value) return;
    quickTextOpen.value = false;
    void api.quickTextDone(giveBack).catch(() => undefined);
  }

  /** Calls always ring through; everything else is rate-limited and the overflow summed up once. */
  function admitToast(isCall: boolean): boolean {
    if (isCall || toasts.admit(Date.now())) return true;
    if (toastSummary === undefined) {
      toastSummary = window.setTimeout(() => {
        toastSummary = undefined;
        const held = toasts.takeHeld();
        if (held > 0) showInfoToast(OVERFLOW_TOAST_ID, "Pickup", `${held} more notification${held === 1 ? "" : "s"}`, "summary");
      }, toasts.windowMs);
    }
    return false;
  }

  /** Pop-ups shown for reminders whose notification is gone: what pressing them opens. */
  const reminderToasts = new Map<number, Reminder>();
  let reminderToastSeq = 0;

  /** Show what a reminder is about: the conversation, or the notification in the Feed. */
  function openReminder(r: Reminder) {
    searchOpen.value = false;
    pickerOpen.value = false;
    closeSettings();
    if (r.threadKey) {
      openThread(r.threadKey);
    } else if (r.notificationId !== null && notifications.value.some((n) => n.id === r.notificationId)) {
      view.value = "feed";
      focusItem.value = `n${r.notificationId}`;
    }
  }

  /**
   * A reminder came due (stores/reminders): a note in the window, and a pop-up unless
   * pop-ups are off. While the notification is still in tug the pop-up is its own, buttons and
   * all, titled as a reminder; otherwise a plain one that opens the conversation. Quiet hours and
   * Do not disturb don't hold it back: the person asked for it. Hiding previews while the screen
   * is shared still applies (the pop-up's kind is never `info`).
   */
  async function showReminder(r: Reminder) {
    const title = reminderTitle(r, Date.now());
    notify("info", title, { label: "Open", run: () => openReminder(r) });
    if (!settings.value.toasts) return;
    const n = r.notificationId !== null ? notifications.value.find((x) => x.id === r.notificationId) : undefined;
    let spec: ToastSpec;
    if (n) {
      spec = {
        ...toastSpec(n, messages.value, contacts.value, replyOptions.value, answerable()),
        title,
        reminder: true,
      };
    } else {
      const id = REMINDER_TOAST_BASE + (reminderToastSeq++ % 1000);
      reminderToasts.set(id, r);
      spec = {
        id,
        title,
        body: r.body,
        name: r.title,
        replyTo: null,
        markRead: false,
        code: null,
        callBack: false,
        clear: false,
        app: r.title,
        kind: r.threadKey ? "message" : "notification",
        reminder: true,
      };
    }
    void api.showToast(spec).catch(() => undefined);
  }

  /** A pop-up that only says something; pressing it opens tug (its id matches no notification). */
  function showInfoToast(id: number, title: string, body: string, kind: ToastSpec["kind"] = "info") {
    const spec: ToastSpec = { id, title, body, name: "", replyTo: null, markRead: false, code: null, callBack: false, clear: false, app: "", kind };
    void api.showToast(spec).catch(() => undefined);
  }

  /**
   * What the settings do with this notification's pop-up (sender filter, muted apps, DND, quiet
   * hours, VIPs, Focus mode). One held for Focus mode is noted for its summary.
   */
  function notificationPopup(n: PhoneNotification): PopupDecision {
    if (n.flags.silent) return "held";
    // Unknown senders wait quietly in their own list, unless the text carries a one-time code.
    if (settings.value.filterUnknown && !senderMayToast(n, senders.value)) return "held";
    // Settings policy: muted apps, Do not disturb, quiet hours, VIP let-through, call handling, focus.
    const decision = popupDecisionFor(popupEventFor(n));
    if (decision === "focus") focusSpell.hold(n);
    return decision;
  }
  const popupEligible = (n: PhoneNotification) => notificationPopup(n) === "show";

  /**
   * Since when the iPhone link has been lost (set when a connection drops, kept through the
   * reconnect); null until an outage is seen this launch. Replayed notifications new to tug and
   * posted after it arrived during the gap and may pop up (lib/reconnectPopups).
   */
  let linkLostAt: number | null = null;
  let gapQueue: PhoneNotification[] = [];
  let gapTimer: number | undefined;
  /** Collect the replay's gap arrivals briefly, then pop up a few one by one or sum many up once. */
  function queueGapPopup(n: PhoneNotification) {
    gapQueue.push(n);
    if (gapTimer !== undefined) return;
    gapTimer = window.setTimeout(async () => {
      gapTimer = undefined;
      await ready;
      const items = gapQueue.filter(popupEligible);
      gapQueue = [];
      const plan = planGapPopups(items);
      if (plan.kind === "each") {
        for (const x of plan.items) void maybeToast(x, { replayed: true });
        return;
      }
      showInfoToast(GAP_TOAST_ID, "Pickup", gapSummaryText(plan.count), "summary");
    }, GAP_COLLECT_MS);
  }

  async function maybeToast(n: PhoneNotification, { replayed = false } = {}) {
    await ready;
    // Pre-existing is backlog, except a gap arrival replayed after a reconnect (queueGapPopup).
    if (n.flags.preExisting && !replayed) return;
    const code = codeIn(n)?.code ?? null;
    // Code fill copies before the pop-up policy: Do not disturb and muted apps hold pop-ups only.
    // A replay (reconnect backlog) is never copied.
    const copied = await autoCopyCode(code, n.receivedAt, { replayed });
    if (!popupEligible(n)) return;
    const event = popupEventFor(n);
    if (code !== null && recentlyCodeToasted(code)) return; // a text pop-up already carried this code
    // Claim the code before awaiting: the notification and the text for one code can arrive in the
    // same tick, and both would pass the check above if the claim came after the await.
    if (code !== null) markCodeToasted(code);
    if (!admitToast(event.isCall)) return;
    // With buttons for what applies (reply, mark read, copy code, call back, clear).
    // A text from a person also gets up to three suggested replies (Settings, lib/smartReplies).
    let spec = toastSpec(n, messages.value, contacts.value, replyOptions.value, answerable());
    // A photo text says "📷 Photo" and where to see it, not "Attachment: 1 Photo" (lib/attachments).
    if (n.appId === MESSAGES_APP) spec = { ...spec, body: toastBody(spec.body) };
    // Already on the clipboard: "482193 copied, from Chase", no Copy button.
    if (copied && code !== null) spec = copiedToastSpec(spec, code, spec.name || appLabel(n));
    void api.showToast(spec).catch(() => undefined);
  }

  /**
   * A call is going on that didn't bring up its window by ringing (you called, or it was answered before
   * Pickup heard of it): it comes up by the rule a ringing one does (src-tauri/src/desktop.rs).
   */
  watch(
    () => useCallsStore().now.calls.filter((c) => c.otherApp === null && c.state !== "ringing" && c.state !== "over").at(-1)?.uuid,
    async (uuid) => {
      if (!uuid) return;
      await ready;
      const c = useCallsStore().now.calls.find((x) => x.uuid === uuid);
      if (!c || !popupAllowed({ appId: PHONE_APP, isCall: true, isVip: isVip(vips.value, { name: c.name, address: c.number }) })) return;
      void api.desktopAsk().catch(() => undefined);
    },
  );

  /**
   * A text just arrived live (not startup backlog) carrying a code, and no ANCS notification popped
   * it: raise a pop-up with Copy code, respecting the toast settings, Do-not-disturb and the limiter.
   * The toast's id is the message id offset into its own range, so a press has no notification to act
   * on — the backend copies the code itself, and a code text has nothing to clear in the Feed.
   */
  async function maybeToastMessage(m: SmsMessage) {
    await ready;
    // Code fill: a live text's code goes on the clipboard even if a notification already showed it
    // (the copy is de-duped by code, so it's never copied twice).
    const found = m.direction === "in" ? (findCode(m.body)?.code ?? null) : null;
    const copied = await autoCopyCode(found, m.receivedAt, { liveMs: CODE_LIVE_MS });
    const code = codeToastForMessage(m, notifications.value, { contacts: contacts.value });
    if (code === null || recentlyCodeToasted(code)) return;
    // A code text obeys the same policy as a notification carrying a code (Messages app, no call).
    const event: PopupEvent = {
      appId: MESSAGES_APP,
      isCall: false,
      isVip: isVip(vips.value, { name: m.contactName, address: m.address }),
      isCode: true,
    };
    if (!popupAllowed(event)) return;
    markCodeToasted(code);
    if (!admitToast(false)) return;
    const known = m.contactName ?? contacts.value.find((c) => c.address === m.address)?.name;
    const sender = known && !isAddressLike(known) ? cleanName(known) : formatAddress(m.address);
    const name = m.groupId != null ? inGroup(sender, m) : sender;
    const plain: ToastSpec = {
      id: TEXT_ID_BASE + m.id,
      title: ["Messages", name].filter(Boolean).join(" · "),
      body: m.body,
      name,
      replyTo: null,
      markRead: false,
      code,
      callBack: false,
      clear: false,
      app: "Messages",
      kind: "message",
    };
    const spec = copied && code === found ? copiedToastSpec(plain, code, name) : plain;
    void api.showToast(spec).catch(() => undefined);
  }

  /**
   * A pop-up's button or body was pressed and the backend has done its part (sent the
   * reply, copied the code, asked the phone to call back). Bring tug's own state along,
   * the same way the in-app buttons do.
   */
  function onToastPressed({ kind, id, message, text: begun }: ToastPressed) {
    if ([FOCUS_TOAST_ID, OVERFLOW_TOAST_ID, GAP_TOAST_ID].includes(id)) {
      // "While you were focused" and the like: what it sums up is in the Feed.
      if (kind === "open") {
        searchOpen.value = false;
        pickerOpen.value = false;
        closeSettings();
        view.value = "feed";
      }
      return;
    }
    const reminder = reminderToasts.get(id);
    if (reminder) {
      if (kind === "open") openReminder(reminder);
      return;
    }
    // A reply carries the text as stored: the conversation shows it even if its events never came.
    if (message) addMissingMessages([message], "pop-up reply");
    // A reply the phone didn't take (failed, or not confirmed) leaves the conversation unread.
    if (kind === "replied" && !replyReadsConversation(message)) return;
    if (kind === "replied") savedPickup("reply");
    else if (kind === "copied") savedPickup("code");
    else if (kind === "calledBack") savedPickup("call");
    // A text told without a notification: its conversation is what a press is about.
    const text = messages.value.find((m) => TEXT_ID_BASE + m.id === id);
    const n = notifications.value.find((x) => x.id === id) ?? (text && textAsNotification(text, contacts.value));
    if (!n) return;
    if (kind === "draft") {
      // Closed with words in its reply box, or they couldn't be sent: they wait in the conversation.
      const key = conversationOf(n)?.key ?? threadKey(n);
      if (begun) backInTheBox(key, begun);
      return;
    }
    if (kind === "open") {
      // tug is already in front; show the notification that was clicked.
      searchOpen.value = false;
      pickerOpen.value = false;
      closeSettings();
      if (codeIn(n)) {
        view.value = "codes";
      } else if (isConversation(n)) {
        openThread(conversationOf(n)?.key ?? threadKey(n));
      } else if (n.category === "missedCall") {
        view.value = "calls";
      } else if (n.category !== "incomingCall") {
        view.value = "feed";
        focusItem.value = `n${n.id}`;
      }
    } else if (kind === "read" || kind === "replied") {
      // Seen here, read and cleared on the phone.
      const c = conversationOf(n);
      markSeen(c?.key ?? threadKey(n));
      if (c) readConversation(c);
      else viewConversation([n]);
    } else if (kind === "copied" && !text) {
      // Same as Copy in tug: the code's notification has done its job on the phone.
      void clearItems([n], { quiet: true });
    } else if (kind === "calledBack") {
      // The phone logs the call a moment later; show it in Calls without waiting.
      window.setTimeout(() => void api.refreshCalls().catch(() => undefined), 6000);
    }
  }

  /** The conversation a notification is in: the phone's own for a group's text has only the sender's name. */
  function conversationOf(n: PhoneNotification): Conversation | undefined {
    const all = groupConversations(notifications.value, messages.value, contacts.value);
    return all.find((c) => c.groupId != null && c.notifications.includes(n)) ?? all.find((c) => c.key === threadKey(n));
  }

  function isNew(key: string, n: PhoneNotification): boolean {
    // Cleared on the phone or watch means it was already read there.
    return n.removedAt == null && n.receivedAt > (seen.value[key] ?? seenSince.value);
  }

  /** New texts across conversations: the Messages tab badge, the tray and the taskbar dot. Unknown senders don't count. */
  const unreadTexts = computed(() => unreadConversations.value.reduce((sum, c) => sum + newCount(c.key, c.notifications), 0));
  /** Conversations with new texts, newest first. */
  const unreadConversations = computed(() => {
    const unread = messages.value.filter((m) => m.direction === "in" && m.unreadOnPhone !== false);
    return groupConversations(notifications.value, unread, contacts.value).filter(
      (c) => isKnown(c) && newCount(c.key, c.notifications) > 0,
    );
  });
  watch(unreadTexts, (n) => void api.setUnread(n).catch(() => undefined), { immediate: true });

  function newCount(key: string, items: PhoneNotification[]): number {
    return items.reduce((c, n) => c + (isNew(key, n) ? 1 : 0), 0);
  }

  function markSeen(key: string) {
    // Keep the most recently opened conversations only, so the saved setting can't grow forever.
    const kept = Object.entries(seen.value)
      .filter(([k]) => k !== key)
      .sort((a, b) => b[1] - a[1])
      .slice(0, SEEN_KEEP - 1);
    seen.value = { ...Object.fromEntries(kept), [key]: Date.now() };
    void attempt(() => api.setSetting("ui.seen", JSON.stringify(seen.value)));
  }

  /** Clear every notification in a row that's still on the phone and clearable. */
  async function clearItems(items: PhoneNotification[], { quiet = false } = {}) {
    const clearable = items.filter(canClear);
    let failure: unknown = null;
    // One that's already gone from the phone mustn't stop the rest from clearing.
    for (const n of clearable) {
      try {
        await api.performAction(n.id, false);
      } catch (e) {
        failure ??= e;
      }
    }
    // Automatic clears (opening a conversation) shouldn't nag; the ✕ button does, once.
    if (failure && !quiet) notify("error", errorMessage(failure));
  }

  /**
   * Delete a conversation from tug: its notifications and texts disappear here (Feed,
   * Messages, search) but nothing changes on the phone. Undo is offered for a few seconds;
   * a new text from them starts the conversation again.
   */
  async function deleteConversation(c: Pick<Conversation, "key" | "contact" | "addresses" | "notifications" | "groupId">) {
    // The backend hides the whole conversation by sender and address, not just the rows loaded
    // here (the newest pages), so its older part can't come back in Feed scroll or search.
    const senders = [...new Map(c.notifications.map((n) => [`${n.appId}\u0000${n.title}`, [n.appId, n.title] as [string, string]])).values()];
    const keys = new Set(c.notifications.map(threadKey));
    const group = c.groupId;
    // A group's texts only, whoever wrote them; a person's without what they wrote in groups.
    const removedNotifications = notifications.value.filter((n) => (group == null ? keys.has(threadKey(n)) : c.notifications.includes(n)));
    const removedMessages = messages.value.filter((m) =>
      group == null ? m.groupId == null && c.addresses.includes(m.address) : m.groupId === group,
    );
    const hide = (undoAt: number | null) =>
      group == null ? api.setConversationHidden(senders, c.addresses, undoAt) : api.setGroupHidden(group, undoAt);
    let at: number;
    try {
      at = await hide(null);
    } catch (e) {
      notify("error", errorMessage(e));
      return;
    }
    const gone = new Set(removedNotifications.map((n) => n.id));
    const hiddenMessages = new Set(removedMessages.map((m) => m.id));
    // A list read already under way mustn't bring them back.
    for (const id of gone) rowGuard.touched(id);
    notifications.value = notifications.value.filter((n) => !gone.has(n.id));
    messages.value = messages.value.filter((m) => !hiddenMessages.has(m.id));
    if (selectedThread.value === c.key) selectedThread.value = null;
    notify("info", `Deleted ${c.contact}`, {
      label: "Undo",
      run: () => {
        flash.value = null;
        void attempt(async () => {
          await hide(at);
          for (const n of removedNotifications) {
            rowGuard.touched(n.id);
            upsert(notifications.value, n);
          }
          for (const m of removedMessages) upsertMessage(m);
          messages.value.sort(byArrival);
          selectedThread.value = c.key;
        });
      },
    });
  }

  /** Copy a one-time code; once it's used, its notification has done its job on the phone too. */
  /** The code copied last, so the notch can stop offering it whichever way it was copied. */
  const lastCopied = ref("");
  async function copyCode(code: string, from: PhoneNotification[] = []): Promise<boolean> {
    // The same private path as auto-copy: kept out of Win+V clipboard history and cloud sync, and
    // taken off again after 2 minutes if it's still there.
    const copied = await api.copyCodePrivately(code).then(
      () => true,
      () => false,
    );
    if (!copied) {
      notify("error", "Couldn't copy to the clipboard.");
      return false;
    }
    lastCopied.value = code;
    notify("info", `Copied ${code}`);
    savedPickup("code");
    void clearItems(from, { quiet: true });
    return true;
  }

  /**
   * Copy the newest code (Ctrl+Shift+C, the taskbar's Copy latest code). With none in the last
   * 10 minutes, say so rather than do nothing.
   */
  async function copyLatestCode(): Promise<boolean> {
    const latest = latestCode();
    if (!latest) {
      notify("info", "No code in the last 10 minutes");
      return false;
    }
    return copyCode(latest.code, latest.from);
  }

  /** The newest code that arrived in the last few minutes, from a notification or a text. */
  function latestCode(maxAgeMs = 10 * 60 * 1000): { code: string; from: PhoneNotification[] } | null {
    return newestCode(notifications.value, messages.value, { maxAgeMs });
  }

  /** Hide a code-text row from the Feed (every text behind it); the texts stay in Messages. */
  function clearCode(entry: CodeEntry) {
    const next = [...new Set([...clearedCodes.value, ...entry.messageIds])].slice(-CLEARED_CODES_KEEP);
    clearedCodes.value = next;
    void attempt(() => api.setSetting("ui.clearedCodes", JSON.stringify(next)));
  }

  /**
   * A conversation is open in front of the user: clear its notifications on the phone, which also
   * takes them off the Feed. Its texts stay unread there. Marking them read makes the iPhone tell
   * the sender when read receipts are on, and looking at a text here mustn't do that.
   */
  function viewConversation(notifications: PhoneNotification[]) {
    void clearItems(notifications, { quiet: true });
  }

  /**
   * The user marked a conversation read or answered it: clear its notifications and mark its texts
   * read on the phone, so a read receipt goes out if those are on. Nothing else may do this. It
   * only touches what's still unread, so repeats are free.
   */
  function readConversation(c: Conversation) {
    viewConversation(c.notifications);
    const theirs = (m: SmsMessage) =>
      c.groupId != null ? m.groupId === c.groupId : m.groupId == null && c.addresses.includes(m.address);
    const ids = messages.value.filter((m) => m.direction === "in" && theirs(m)).map((m) => m.id);
    if (ids.length) api.markRead(ids).catch(() => undefined);
  }

  /**
   * The user is typing a text: have message access open by the time they press Send, so the send
   * doesn't wait on a reconnect. At most every WARM_GAP_MS; the backend ignores it when it's open.
   */
  let lastWarm: number | null = null;
  function warmTexts() {
    const now = Date.now();
    if (!status.value.device || !warmDue(lastWarm, now)) return;
    lastWarm = now;
    void api.warmTexts().catch(() => undefined);
  }

  /**
   * Mark everything read at once: every conversation counts as seen in tug, and its texts
   * are marked read and its notifications cleared on the phone.
   */
  function markAllRead() {
    for (const c of groupConversations(notifications.value, messages.value, contacts.value)) {
      markSeen(c.key);
      readConversation(c);
    }
  }

  /** Take the ringing card down here; the phone keeps ringing (and the Feed row stays). */
  function hideCall(id: number) {
    if (!callsHandled.value.includes(id)) callsHandled.value = [...callsHandled.value.slice(-20), id];
  }

  /**
   * Answer or decline on the phone (ANCS positive/negative action). The card goes once the
   * phone takes it; answering doesn't always remove the notification right away, so it's
   * taken down here too. The call's audio stays on the iPhone.
   */
  async function respondToCall(n: PhoneNotification, answer: boolean, record = false): Promise<boolean> {
    // Before asking: the phone can drop the ringing call before the answer comes back.
    callAnswers.set(n.id, answer);
    const ok = await attempt(() => api.performAction(n.id, answer, record).then(() => true));
    if (!ok) {
      callAnswers.delete(n.id);
      return false;
    }
    // The phone may keep the ringing notification a while after answering: don't wait for it.
    stepCallPause(ringStopped(callPause, n.id, answer ? "answered" : "declined", Date.now()));
    hideCall(n.id);
    savedPickup("call");
    // With Record the notch says where the call is, and whether it records.
    if (answer && !record) notify("info", "Answered. Talk on your iPhone.");
    return true;
  }

  /** The number being dialed, while the iPhone sets the call up. */
  const calling = ref<string | null>(null);
  /**
   * Calling from tug can work here: the iPhone's line is on this PC (Settings › Calls), or the older
   * hands-free check passed here once. Anything that offers a Call action (rows, Ctrl+K) shows it only then.
   */
  const canDial = computed(() => overLine.value || dialable(settings.value));
  const overLine = computed(() => useCallsStore().now.line === "ready" && !settings.value.notificationsOnly);

  /**
   * Place a call. Over the line you talk here and the call has the notch, else on the phone.
   * `name` defaults to the contact's name for that number. Refuses (with a message) unless
   * `canDial`, and a failure always says why: it never fails silently.
   */
  async function call(number: string, name?: string): Promise<boolean> {
    name ??= contacts.value.find((c) => c.address === number)?.name ?? formatAddress(number);
    if (!canDial.value) {
      notify("error", settings.value.notificationsOnly ? CALLS_OFF : callsOff("Pickup can't call from here yet."));
      return false;
    }
    if (calling.value) return false;
    calling.value = number;
    // Before it's asked for: the call can be up before the answer is.
    const here = overLine.value;
    if (here) useCallsStore().dialed();
    else notify("info", `Calling ${name} on your iPhone…`);
    try {
      await api.dial(number);
      if (!here) notify("info", `Calling ${name}. Talk on your iPhone.`);
      savedPickup("call");
      return true;
    } catch (e) {
      notify("error", `Couldn't call ${name}: ${errorMessage(e)}`);
      return false;
    } finally {
      calling.value = null;
    }
  }

  /** Names with numbers tug knows (contacts, recent calls): a missed call matches a name only if it's unique here. */
  const knownPeople = computed(() => [...contacts.value, ...calls.value.map((c) => ({ name: c.name, address: c.number }))]);
  /** A missed call from this person still on the phone, to call back from (no hands-free needed). */
  function missedCallFrom(name: string | null, address: string | null, appId?: string | null): PhoneNotification | null {
    return missedCallFor(notifications.value, { name, address }, knownPeople.value, appId);
  }

  /** How tug can call this person right now (`from`: about this call of theirs), or not yet. */
  function callRoute(name: string | null, address: string | null, from?: CallRecord): CallRoute {
    if (missedCallFrom(name, address, from?.appId)) return "back";
    if (callApp(from)) return "app";
    return canDial.value && address ? "dial" : null;
  }

  /**
   * Call back the way they called: from a missed call's notification, or from a call in the list that
   * came through an app. The backend says how it went, and does nothing else instead.
   */
  async function callBack(from: { id: number } | { call: CallRecord }, address: string | null = null): Promise<boolean> {
    if (calling.value) return false;
    calling.value = address ?? "";
    const done = await attempt(() => api.callBack(from));
    calling.value = null;
    if (!done) return false;
    notify("info", done.say);
    if (!done.calling) return false;
    savedPickup("call");
    // The phone logs the call a moment later; show it in Calls without waiting.
    window.setTimeout(() => void api.refreshCalls().catch(() => undefined), 6000);
    return true;
  }

  /**
   * Call someone from tug, the same way everywhere (Ctrl+K, Calls tab, Feed): back from their missed
   * call if the phone still has one (works today, no hands-free link), else dial over hands-free when
   * that check has passed, else say why not. A call that came through an app (`from`) goes back
   * through that app or not at all, never as a normal call. Never fails silently.
   */
  async function callPerson(name: string, address: string | null, from?: CallRecord): Promise<boolean> {
    const missed = missedCallFrom(name, address, from?.appId);
    if (missed) return callBack({ id: missed.id }, address);
    if (from && callApp(from)) return callBack({ call: from }, address);
    if (canDial.value && address) return call(address, name);
    notify(
      "error",
      settings.value.notificationsOnly
        ? CALLS_OFF
        : !connected.value
          ? connectionSentence(status.value)
          : `${callsOff(`Pickup can't call ${cleanName(name)} yet.`)} Missed calls still on your phone can be called back.`,
    );
    return false;
  }

  /** Why there's no line to call over, and where to go for it. */
  function callsOff(start: string): string {
    return `${start} ${useCallsStore().now.on ? "Settings › Calls says why." : "Turn on Calls on this PC in Settings › Calls."}`;
  }

  /** Display name for a bundle id, from the history tug has seen. */
  function appNameFor(appId: string): string {
    const n = notifications.value.find((x) => x.appId === appId);
    return n ? appLabel(n) : appLabel({ appId, appName: null });
  }

  function startConversation(address: string, name: string) {
    composeTo.value = { address, name };
    selectedThread.value = threadKey({ appId: "com.apple.MobileSMS", title: name });
    view.value = "messages";
  }

  function openThread(key: string) {
    composeTo.value = null;
    selectedThread.value = key;
    view.value = "messages";
    markSeen(key);
  }

  /**
   * Clicking the tray (or its Open) with unread texts: open the newest conversation that
   * has unread, as if it were clicked, so it's read and cleared normally. The backend only
   * emits this when there are unread; if nothing's unread by the time it arrives, do nothing
   * and leave the user where they were. An overlay or Settings would hide the conversation,
   * so close those first (but not a pairing dialog, which needs an answer).
   */
  function openLatestConversation() {
    const key = unreadConversations.value[0]?.key;
    if (!key) return;
    searchOpen.value = false;
    pickerOpen.value = false;
    closeSettings();
    openThread(key);
  }

  async function loadSettings() {
    const raw = await api.getSettings();
    zoom.value = Number(raw["ui.zoom"]) || 1;
    applyZoom(zoom.value);
    const storedSeen = raw["ui.seen"] ? (JSON.parse(raw["ui.seen"]) as Record<string, number>) : {};
    // Once, after the upgrade that moved other chat apps out of Messages: their per-person times
    // become their Feed stack's, so those stacks don't all show as new (lib/seen).
    const foldedSeen = foldChatAppSeen(storedSeen);
    seen.value = foldedSeen ?? storedSeen;
    if (foldedSeen) void attempt(() => api.setSetting("ui.seen", JSON.stringify(foldedSeen)));
    if (raw["ui.seenSince"]) {
      seenSince.value = Number(raw["ui.seenSince"]);
    } else {
      await api.setSetting("ui.seenSince", String(seenSince.value));
    }
    advertiseEnabled.value = raw.advertise !== "false";
    // The autostart registry entry is the source of truth, not a stored setting.
    autostartEnabled.value = (await attempt(api.getAutostart)) ?? false;
    settings.value = {
      toasts: raw["ui.toasts"] !== "false",
      doNotDisturb: raw["ui.doNotDisturb"] === "true",
      allowedApps: raw["ui.allowedApps"] ? (JSON.parse(raw["ui.allowedApps"]) as string[]) : [],
      mutedApps: raw["ui.mutedApps"] ? (JSON.parse(raw["ui.mutedApps"]) as string[]) : [],
      quietHours: raw["ui.quietHours"]
        ? { ...DEFAULT_QUIET_HOURS, ...(JSON.parse(raw["ui.quietHours"]) as Partial<UiSettings["quietHours"]>) }
        : { ...DEFAULT_QUIET_HOURS },
      vips: raw["ui.vips"] ? (JSON.parse(raw["ui.vips"]) as string[]) : [],
      muteCalls: raw["ui.muteCalls"] === "true",
      closeToTray: raw["ui.closeToTray"] !== "false",
      lowBattery: raw["ui.lowBattery"] === "true",
      popupSound: raw["ui.popupSound"] !== "false",
      alwaysOnNotch: raw["ui.alwaysOnNotch"] !== "false",
      notchHides: raw["ui.notchHides"] ? (JSON.parse(raw["ui.notchHides"]) as NotchPart[]) : [],
      lineNames: raw["ui.lineNames"] ? (JSON.parse(raw["ui.lineNames"]) as string[]) : ["", ""],
      desktopPlace: raw["ui.desktopPlace"] === "right" ? "right" : "middle",
      appIcons: raw["ui.appIcons"] !== "false",
      albumArt: raw["ui.albumArt"] !== "false",
      dialing: raw["ui.dialing"] === "true",
      filterUnknown: raw["ui.filterUnknown"] !== "false",
      knownSenders: raw["ui.knownSenders"] ? (JSON.parse(raw["ui.knownSenders"]) as string[]) : [],
      autoCopyCodes: raw["ui.autoCopyCodes"] !== "false",
      typeCodeHotkey: raw["ui.typeCodeHotkey"] !== "false",
      typeCodeKeys: knownHotkey(raw["ui.typeCodeKeys"]),
      quickTextHotkey: raw["ui.quickTextHotkey"] === "true",
      quickTextKeys: knownQuickTextHotkey(raw["ui.quickTextKeys"]),
      smartReplies: raw["ui.smartReplies"] !== "false",
      emojiShortcuts: raw["ui.emojiShortcuts"] !== "false",
      smartReplyDefaults: parseReplyDefaults(raw["ui.smartReplyDefaults"]),
      replyExamples: raw["ui.replyExamples"] ?? "",
      hidePreviewsWhileSharing: raw["ui.hidePreviewsWhileSharing"] !== "false",
      pauseMediaOnCall: raw["ui.pauseMediaOnCall"] !== "false",
      notificationsOnly: raw["ui.notificationsOnly"] === "true",
      focus: focusSettingsFrom(raw["ui.focus"]),
    };
    clearedCodes.value = raw["ui.clearedCodes"] ? (JSON.parse(raw["ui.clearedCodes"]) as number[]) : [];
    batteryAlerted = restoreBatteryAlerted(raw["ui.batteryAlerted"], Date.now());
    sentHintDismissed.value = raw["ui.sentHintDismissed"] === "true";
    // A missing key is a fresh install: null (not ""), so the first launch records the version
    // silently instead of greeting a brand-new user with a card about changes they never saw.
    // Before 0.5.9 nothing recorded a seen version. Someone who finished the old setup wizard
    // ("ui.onboarded") is updating, not installing fresh: treat them as having seen 0.5.8 so
    // the 0.5.9 card greets them instead of being skipped as a first install.
    lastSeenVersion.value =
      "ui.lastSeenVersion" in raw ? raw["ui.lastSeenVersion"] : raw["ui.onboarded"] === "1" ? "0.5.8" : null;
  }

  /** Remember the version whose card the user has now seen, so it doesn't show again. */
  async function recordSeenVersion(version: string) {
    lastSeenVersion.value = version;
    await attempt(() => api.setSetting("ui.lastSeenVersion", version));
  }

  /** Open the card on these notes and mark the current version seen (so launch won't repeat it). */
  function showWhatsNew(entries: ReleaseNote[]) {
    if (entries.length === 0) return;
    whatsNewEntries.value = entries;
    whatsNewOpen.value = true;
    if (appVersion.value) void recordSeenVersion(appVersion.value);
  }

  /**
   * After an update, show the "What's new" card once — but not while the Connect panel owns the
   * main area (a fresh install or Start over). In that case the notes wait and the watcher below
   * shows them the moment setup is done, so the card never interrupts connecting. A fresh install
   * has no last-seen version, so it records silently here and shows nothing at all.
   */
  async function checkWhatsNew() {
    appVersion.value = await getVersion().catch(() => null);
    const version = appVersion.value;
    if (!version) return; // plain-browser dev build: no native version to compare against
    if (lastSeenVersion.value === null) {
      await recordSeenVersion(version); // fresh install: record quietly, don't greet with a card
      return;
    }
    const entries = whatsNewToShow(RELEASE_NOTES, version, lastSeenVersion.value);
    if (entries.length === 0) return;
    if (showConnect.value) pendingWhatsNew.value = entries;
    else showWhatsNew(entries);
  }

  // Held-back notes (fresh install / Start over) show once the Connect panel yields to the Feed.
  watch(showConnect, (connecting) => {
    if (!connecting && pendingWhatsNew.value.length && !whatsNewOpen.value) {
      const entries = pendingWhatsNew.value;
      pendingWhatsNew.value = [];
      showWhatsNew(entries);
    }
  });

  /** Settings › About: reopen the card any time, showing every release up to the current version. */
  function openWhatsNew() {
    const notes = appVersion.value ? notesUpTo(RELEASE_NOTES, appVersion.value) : RELEASE_NOTES;
    whatsNewEntries.value = notes.length ? notes : RELEASE_NOTES;
    whatsNewOpen.value = true;
  }

  // Listeners and shortcuts are installed once and torn down by dispose(), so a
  // remount (or dev hot-reload) can't double every toast and keypress.
  let teardown: Array<UnlistenFn | (() => void)> = [];
  let started = false;
  /** True once the startup backlog has loaded, so a live code text can pop up but backlog can't. */
  let messagesReady = false;

  const hiddenAtStart = async () => {
    try {
      return !(await getCurrentWindow().isVisible());
    } catch {
      return false;
    }
  };

  async function init() {
    if (started) return;
    started = true;
    document.addEventListener("visibilitychange", onVisibilityChange);
    window.addEventListener("blur", onWindowBlur);
    window.addEventListener("focus", onWindowFocus);
    // Started into the tray, the page can say it has the keyboard, and then coming up is no news to it. A
    // press in it is.
    window.addEventListener("pointerdown", onWindowFocus);
    void hiddenAtStart().then((hidden) => hidden && onWindowBlur());
    teardown.push(() => {
      window.removeEventListener("pointerdown", onWindowFocus);
      document.removeEventListener("visibilitychange", onVisibilityChange);
      window.removeEventListener("blur", onWindowBlur);
      window.removeEventListener("focus", onWindowFocus);
    });
    teardown.push(
      installZoomShortcuts(
        () => zoom.value,
        (z) => {
          zoom.value = z;
          notify("info", `Zoom ${Math.round(z * 100)}%`);
          void attempt(() => api.setSetting("ui.zoom", String(z)));
        },
      ),
    );
    const listeners = await Promise.allSettled([
      on("device-status", (s) => applyStatus(s, true)),
      // A song change arrives as several updates a few ms apart: one render per frame, not each.
      on("phone-calls", setPhoneCalls),
      on("now-playing", (np) => {
        if (nowPlayingRev.accept(np)) nowPlayingUpdates.push(np);
      }),
      on("notification", (n) => {
        rowGuard.touched(n.id);
        const added = upsert(notifications.value, n);
        // Seen only if someone is looking (MessageThreads marks the one on screen on coming back).
        if (canSee.value && view.value === "messages" && selectedThread.value === threadKey(n)) markSeen(threadKey(n));
        // Its text was told already (the notch, a pop-up): not a second time.
        if (added && textNotices.alreadyTold(n, contacts.value)) return;
        if (added && isConversation(n) && !n.flags.preExisting) tellText(n);
        // The phone repeats a call only while it rings: one that did when the connection dropped is news again.
        const ringsStill = added && n.category === "incomingCall" && n.flags.preExisting && n.live;
        if (ringsStill) void maybeToast(n, { replayed: true });
        else if (added && arrivedDuringGap(n, linkLostAt, Date.now())) queueGapPopup(n);
        else if (added) void maybeToast(n);
        // A missed call: nobody is talking, so what was paused for it can play again.
        if (added && n.category === "missedCall" && !n.flags.preExisting) stepCallPause(missedCall(callPause, Date.now()));
      }),
      on("notification-removed", (id) => {
        const at = Date.now();
        rowGuard.removed(id, at);
        const n = notifications.value.find((x) => x.id === id);
        if (n) Object.assign(n, { removedAt: at, live: false });
      }),
      on("app-name", ({ appId, appName }) => {
        for (const n of notifications.value) if (n.appId === appId) n.appName = appName;
      }),
      on("discovered-devices", (list) => (discovered.value = list)),
      on("message", (m) => {
        const added = upsertMessage(m);
        // Only live arrivals pop up; the startup backlog (loaded below) must stay quiet.
        if (!added || !messagesReady) return;
        void maybeToastMessage(m);
        awaitNotification(m);
      }),
      on("messages-read", (ids) => {
        const read = new Set(ids);
        messages.value = messages.value.map((m) => (read.has(m.id) ? { ...m, unreadOnPhone: false } : m));
      }),
      on("text-groups", setTextGroups),
      on("group-sending", setGroupSending),
      on("contacts", (list) => {
        contacts.value = list;
        // A resync may have added, changed or removed photos: drop the cache so avatars re-ask.
        contactPhotos.value = {};
        photoRequests.clear();
        // Names are joined into messages server-side; re-read them for what's loaded.
        void refreshLoadedMessageNames();
        // Notifications under a contact's old name come back under the new one.
        void refreshLoadedNotifications();
      }),
      on("calls", (list) => (calls.value = list)),
      on("pairing-request", (req) => (pairingRequest.value = req)),
      on("pairing-request-closed", () => (pairingRequest.value = null)),
      on("open-latest-conversation", openLatestConversation),
      on("open-settings", (part) => openSettings(part ?? undefined)),
      on("open-iphone", () => (view.value = "phone")),
      on("toast-pressed", onToastPressed),
      on("call-back-doing", (say) => notify("info", say)),
      on("code-filled", onCodeFilled),
      on("screen-share", setScreenShare),
      on("focus-state", setFocusState),
    ]);
    for (const r of listeners) if (r.status === "fulfilled") teardown.push(r.value);
    // Without its listeners the window would never hear about anything again: say so plainly.
    if (listeners.some((r) => r.status === "rejected")) notify("error", START_FAILED);
    try {
      // Each read applies itself, so one failing doesn't throw away the others; what failed is
      // read again shortly (lib/startup), and nothing below waits on it.
      const failed = await settleAll(startupReads);
      if (failed.length) retryStartup(failed, 0);
      // The backlog is in (or being retried); from here a newly delivered code text is a live
      // arrival that may pop up.
      messagesReady = true;
      // Let code rows age out of the Feed's recency window even when nothing else changes. Not
      // while tug is hidden (nobody sees the Feed); coming back catches up at once.
      window.clearInterval(clockTimer);
      clockTimer = window.setInterval(() => {
        if (!document.hidden) clock.value = Date.now();
      }, 60_000);
      await attempt(loadSettings);
      // Settings are in: start (or skip) the sharing check for the window (lib/sharePrivacy).
      syncShareWatch();
      // A focus already under way (tug's window reloaded mid-meeting) holds pop-ups from now.
      const focus = await attempt(api.focusState);
      if (focus) setFocusState(focus);
      void lookAtPhoneLink().catch(() => undefined);
      // The backend registered the type-the-code shortcut at startup; Settings shows how that went.
      const hotkey = await attempt(api.codeHotkeyStatus);
      if (hotkey) codeHotkey.value = hotkey;
      // The same for quick text's (registered at startup only if it was switched on).
      const quickHotkey = await attempt(api.quickTextHotkeyStatus);
      if (quickHotkey) quickTextHotkey.value = quickHotkey;
    } finally {
      // Settings and contacts are in (or couldn't be read): pop-ups held since the listeners went
      // in are judged now. Always, or every pop-up would wait forever.
      markReady();
    }
    // Settings are in (so lastSeenVersion is known): decide whether to greet with "What's new".
    void checkWhatsNew();
    // A phone that's already low when tug starts gets its alert now, not one step later:
    // device-status only checks when the level changes, and the startup read sets it silently.
    void checkBattery(status.value.battery);
  }

  /**
   * Take a device status, from an event (`live`) or a read, unless it's older than the one shown
   * (events and reads can arrive out of order; see lib/ordering).
   */
  function applyStatus(s: DeviceStatus, live: boolean) {
    if (!isCurrent(s, status.value)) return;
    const wasConnected = status.value.connection === "connected";
    const lost = wasConnected && s.connection !== "connected";
    // The start of an outage: what's posted after it and replayed on reconnect is a gap arrival.
    if (lost) linkLostAt = Date.now();
    if (live && s.battery !== status.value.battery) void checkBattery(s.battery);
    status.value = s;
    // Notification UIDs die with the connection, so nothing stays actionable.
    if (lost) {
      rowGuard.allDead();
      for (const n of notifications.value) n.live = false;
    }
    statusKnown.value = true;
  }

  /** Read a list of notifications and merge it in, without undoing events that land meanwhile. */
  async function mergeNotificationRead(read: () => Promise<PhoneNotification[]>): Promise<PhoneNotification[]> {
    const token = rowGuard.begin();
    try {
      const rows = await read();
      const has = (id: number) => notifications.value.some((x) => x.id === id);
      for (const n of rowGuard.merge(rows, token, has)) upsert(notifications.value, n);
      return rows;
    } finally {
      rowGuard.end(token);
    }
  }

  /**
   * What the window reads at startup. Listeners go in first, so each read is merged with what
   * events already brought (never replacing something newer), and each can be retried alone.
   */
  const startupReads: StartupRead[] = [
    async () => applyStatus(await api.getStatus(), false),
    async () => {
      const np = await api.getNowPlaying();
      // Any update that came in while this loaded lands first, as it would have without the frame wait.
      nowPlayingUpdates.flush();
      applyNowPlaying(np);
    },
    async () => {
      const first = await mergeNotificationRead(() => api.listNotifications(PAGE));
      hasMore.value = first.length === PAGE;
    },
    async () => {
      const msgs = await api.listMessages(2000);
      messages.value = [...missingMessages(messages.value, msgs), ...messages.value].sort(byArrival);
    },
    async () => {
      const people = await api.getContacts();
      if (contacts.value.length === 0) contacts.value = people;
    },
    async () => setTextGroups(await api.textGroups()),
    async () => {
      const recent = await api.getCalls();
      if (calls.value.length === 0) calls.value = recent;
    },
  ];

  /** Startup reads that failed are read again on their own, until they work or tug unmounts. */
  let startupRetry: number | undefined;
  let startupGeneration = 0;
  function retryStartup(failed: StartupRead[], tries: number) {
    const generation = startupGeneration;
    window.clearTimeout(startupRetry);
    startupRetry = window.setTimeout(() => {
      void settleAll(failed).then((still) => {
        if (generation !== startupGeneration || !still.length) return;
        // Once, when a retry fails too: something is really in the way, so don't pretend.
        if (tries === 0) notify("error", STILL_LOADING);
        retryStartup(still, tries + 1);
      });
    }, retryDelay(tries));
  }

  function dispose() {
    for (const off of teardown) off();
    teardown = [];
    // Everything with a lifetime gets cleared here, so init() can be called again cleanly (a
    // remount or dev hot-reload) without a leaked timer firing or an interval double-polling.
    window.clearTimeout(toastSummary);
    window.clearTimeout(startupRetry);
    startupRetry = undefined;
    startupGeneration++;
    window.clearTimeout(gapTimer);
    gapTimer = undefined;
    gapQueue = [];
    window.clearTimeout(freshTimer);
    window.clearTimeout(flashTimer);
    window.clearTimeout(callPauseTimer);
    callPauseTimer = undefined;
    // Let go of what Rust holds too: a reloaded window has lost the call it was paused for, and a
    // later call ending mustn't play it again hours on.
    if (callPause.phase !== "idle") void api.pcMediaRelease().catch(() => undefined);
    callPause = CALL_PAUSE_IDLE;
    window.clearInterval(watchRenew);
    window.clearInterval(switchesRenew);
    switchesRenew = undefined;
    window.clearInterval(clockTimer);
    nowPlayingUpdates.cancel();
    window.clearTimeout(switchTimer);
    lastSwitchCheck = null;
    toastSummary = undefined;
    watchRenew = undefined;
    clockTimer = undefined;
    messagesReady = false;
    shareWatching = null;
    ready = new Promise<void>((resolve) => (markReady = resolve));
    started = false;
  }

  /**
   * The next page of older notifications. One page at a time: a second call while one is out
   * waits for that one instead of asking for the same page again. True if a page came in. The
   * page is merged like any list read (events that land meanwhile win, lib/ordering).
   */
  let loadingMore: Promise<boolean> | null = null;
  function loadMore(): Promise<boolean> {
    if (loadingMore) return loadingMore;
    if (!hasMore.value) return Promise.resolve(false);
    loadingMore = (async () => {
      const list = notifications.value;
      const last = list.at(-1);
      let replaced = false;
      const page = await attempt(() =>
        mergeNotificationRead(async () => {
          const rows = await api.listNotifications(PAGE, last?.id);
          // The list was replaced meanwhile (history cleared): this page belongs to the old one.
          replaced = list !== notifications.value;
          return replaced ? [] : rows;
        }),
      );
      if (!page || replaced) return false;
      hasMore.value = page.length === PAGE;
      return true;
    })().finally(() => (loadingMore = null));
    return loadingMore;
  }

  /** Re-read what's loaded (names are resolved server-side, e.g. after a contact is renamed). */
  /**
   * Take each loaded text's name from the server, which knows the whole story: the contact's
   * name when there is one, else the name the iPhone sent with the text. Guessing from the
   * contacts list alone wiped phone-sent names and brought deleted contacts back on restart.
   */
  async function refreshLoadedMessageNames() {
    const fresh = await api.listMessages(Math.max(messages.value.length, 2000)).catch(() => null);
    if (!fresh) return;
    const names = new Map(fresh.map((m) => [m.id, m.contactName]));
    for (const m of messages.value) if (names.has(m.id)) m.contactName = names.get(m.id) ?? null;
  }

  /**
   * Re-read what's loaded. A removal or update that lands while this is in flight wins over the
   * read's older copy (lib/ordering), so a cleared notification can't come back.
   */
  async function refreshLoadedNotifications() {
    const count = Math.min(Math.max(notifications.value.length, PAGE), 500);
    await mergeNotificationRead(() => api.listNotifications(count)).catch(() => null);
  }

  /** Universal search: people, texts and notifications. */
  async function searchAll(query: string): Promise<SearchResults | undefined> {
    return attempt(() => api.searchAll(query, 30));
  }

  /** Presses per setting, so only the newest press on a switch may put it back. */
  const settingPresses = new Map<keyof UiSettings, number>();

  /** Show the change at once; if it can't be saved, the switch goes back (the error says why). */
  async function setSetting<K extends keyof UiSettings>(key: K, value: UiSettings[K]): Promise<boolean> {
    const press = (settingPresses.get(key) ?? 0) + 1;
    settingPresses.set(key, press);
    const previous = settings.value[key];
    settings.value = { ...settings.value, [key]: value };
    const raw = typeof value === "string" ? value : JSON.stringify(value);
    const ok = (await attempt(() => api.setSetting(`ui.${key}`, raw).then(() => true))) === true;
    // Only the newest press puts it back: comparing values isn't enough, because on → off → on
    // shows the first press's value again, and its late failure would undo the third.
    // Compared as saved: a list or an object read back from the store isn't the same object.
    if (!ok && settingPresses.get(key) === press && JSON.stringify(settings.value[key]) === JSON.stringify(value)) {
      settings.value = { ...settings.value, [key]: previous };
    }
    return ok;
  }

  /** Open a page of Windows' own settings; says why if Windows won't. */
  function openWindowsSettings(page: Parameters<typeof api.openWindowsSettings>[0]) {
    void attempt(() => api.openWindowsSettings(page));
  }

  /** App zoom from Settings (Ctrl +/−/0 does the same from anywhere). */
  function setZoom(factor: number) {
    zoom.value = factor;
    applyZoom(factor);
    void attempt(() => api.setSetting("ui.zoom", String(factor)));
  }

  /** "Move to conversations": these numbers count as known from now on (saved in `ui.knownSenders`). */
  function moveToConversations(c: Pick<Conversation, "contact" | "addresses">) {
    const add = c.addresses.length ? c.addresses : [c.contact];
    const next = [...new Set([...settings.value.knownSenders, ...add.map(normalizeAddress)])];
    void setSetting("knownSenders", next);
    notify("info", `Moved ${c.contact} to your conversations`);
  }

  /** Let an app's notifications come to this PC, or keep them on the phone. */
  function toggleAllowed(appId: string) {
    const allowed = settings.value.allowedApps;
    void setSetting("allowedApps", allowed.includes(appId) ? allowed.filter((a) => a !== appId) : [...allowed, appId]);
  }

  function toggleMuted(appId: string) {
    const muted = settings.value.mutedApps;
    void setSetting("mutedApps", muted.includes(appId) ? muted.filter((a) => a !== appId) : [...muted, appId]);
  }

  /** Add someone to "Always let through" (VIPs), by their normalised address. No-op if already there. */
  function addVip(address: string) {
    const a = normalizeAddress(address);
    if (!a || settings.value.vips.includes(a)) return;
    void setSetting("vips", [...settings.value.vips, a]);
  }

  function removeVip(address: string) {
    void setSetting("vips", settings.value.vips.filter((v) => v !== normalizeAddress(address)));
  }

  /** The song as it should read (see lib/playback). */
  const trackView = computed(() => trackLines(nowPlaying.value));

  return {
    replyOptions,
    sentHintDismissed,
    dismissSentHint,
    status,
    statusKnown,
    switches,
    switchContext,
    checkSwitches,
    nowPlaying,
    newText,
    /** tug's page is on screen (not hidden in the tray or minimised). */
    pageVisible,
    trackView,
    notifications,
    messages,
    contacts,
    calls,
    calling,
    canDial,
    overLine,
    call,
    /** Recent calls are on screen: ask the phone again (the backend throttles it). */
    refreshCalls: () => void api.refreshCalls().catch(() => undefined),
    missedCallFrom,
    callRoute,
    callPerson,
    hasMore,
    discovered,
    pairingRequest,
    settings,
    iconFor,
    websiteFor,
    contactPhoto,
    advertiseEnabled,
    autostartEnabled,
    flash,
    view,
    selectedThread,
    shownThread,
    threadInFront,
    composeTo,
    pickerOpen,
    quickTextOpen,
    openQuickText,
    closeQuickText,
    searchOpen,
    searchDraft,
    unreadTexts,
    textGroups,
    nameTextGroup,
    readTextGroup,
    sendToGroup,
    groupsAnswerable,
    groupSending,
    dontSendToGroup,
    ringing,
    hideCall,
    respondToCall,
    overlayOpen,
    canSee,
    screenShare,
    previewsHidden: previewsHiddenNow,
    shareBanner: shareBannerText,
    focusState,
    focusStatus: focusStatusText,
    showPreviewsAnyway,
    hidePreviewsAgain,
    settingsSection,
    openSettings,
    closeSettings,
    zoom,
    setZoom,
    windowFocused,
    drafts,
    setDraft,
    answering,
    popupEligible,
    openWindowsSettings,
    showConnect,
    connectSkipped,
    pairingAgain,
    pairError,
    removedPairing,
    // What's new
    appVersion,
    whatsNewOpen,
    whatsNewEntries,
    openWhatsNew,
    focusItem,
    seen,
    seenSince,
    connected,
    init,
    dispose,
    loadMore,
    searchAll,
    setSetting,
    codeHotkey,
    setCodeHotkey,
    quickTextHotkey,
    setQuickTextHotkey,
    toggleAllowed,
    toggleMuted,
    addVip,
    removeVip,
    isKnown,
    moveToConversations,
    notify,
    isNew,
    newCount,
    markSeen,
    openThread,
    startConversation,
    openLatestConversation,
    clearItems,
    viewConversation,
    warmTexts,
    markAllRead,
    copyCode,
    copyLatestCode,
    showReminder,
    popInfo,
    openReminder,
    trustsLinksFrom,
    latestCode,
    codeFeed,
    clearedCodes,
    lastCopied,
    clearCode,
    deleteConversation,
    appNameFor,
    /**
     * Send through the iPhone. The pending message appears via the `message` event. "sent" means
     * the phone took it (the same rule as a pop-up reply, `replyReadsConversation`); "unconfirmed"
     * means it may have sent but the phone never said, shown as "May have sent"; "failed" means
     * it's shown as "Not sent" with Retry. For all three the composer shouldn't keep the text too;
     * "error" means nothing was recorded, so the composer keeps the text.
     * `answering`: the text it answers. One that turned out to be a group's is never answered to one person.
     */
    async sendMessage(address: string, text: string, answering: number | null = null): Promise<SendOutcome> {
      try {
        const outcome = sendOutcome(await api.sendMessage(address, text, answering));
        if (outcome === "failed") notify("error", NOT_SENT);
        else savedPickup("reply");
        if (outcome === "sent") {
          // An answer reads the conversation, as it does on the phone.
          const c = groupConversations(notifications.value, messages.value, contacts.value).find((x) => x.addresses.includes(address));
          if (c) readConversation(c);
        }
        return outcome;
      } catch (e) {
        notify("error", errorMessage(e));
        return "error";
      }
    },
    /**
     * Try a failed send again: the same message, to the number it was meant for. True only when
     * the phone took it; an unconfirmed retry ("May have sent") is false, like a failed one.
     */
    async retryMessage(id: number): Promise<boolean> {
      const group = messages.value.find((m) => m.id === id)?.groupId;
      if (group != null) return (await wentToGroup(group, () => api.retryToGroup(id))) === "sent";
      try {
        const outcome = sendOutcome(await api.retryMessage(id));
        if (outcome !== "failed") return outcome === "sent";
        notify("error", NOT_SENT);
      } catch (e) {
        notify("error", errorMessage(e));
      }
      return false;
    },
    performAction: async (id: number, positive: boolean) => {
      const back = positive && notifications.value.find((n) => n.id === id)?.category === "missedCall";
      await (back ? callBack({ id }) : attempt(() => api.performAction(id, positive)));
    },
    /** Open a notification's web link in the default browser. Never clears the notification. */
    openUrl: (url: string) => attempt(() => api.openUrl(url)),
    /** True once the phone accepted the write (which isn't the player acting on it). */
    async media(command: MediaCommand): Promise<boolean> {
      const ok = (await attempt(() => api.mediaCommand(command).then(() => true))) === true;
      if (ok) savedPickup("music");
      return ok;
    },
    startDiscovery: () => attempt(api.startDiscovery),
    stopDiscovery: () => {
      discovered.value = [];
      return attempt(api.stopDiscovery);
    },
    /**
     * Re-inquire for the iPhone (the find step calls this every ~15 s). An unpaired-Classic AEP
     * watcher only inquires once, so a phone made discoverable later never appears without this.
     * Quiet on failure — it's a background nicety, not something to toast about.
     */
    rescan: () => void api.rescanDiscovery().catch(() => undefined),
    /** Remove a leftover Windows pairing (both the LE and Classic bonds), then keep scanning. */
    async removePairing(id: string) {
      if ((await attempt(() => api.removePairing(id).then(() => true))) === true) removedPairing.value = true;
    },
    async pair(id: string) {
      const ok = await pairWith(() => api.pairDevice(id));
      // The Connect panel shows this itself; a toast over it would just cover the screen.
      if (ok && !showConnect.value) notify("info", "Paired. Connecting to your iPhone…");
      return ok;
    },
    useDevice: (id: string) => pairWith(() => api.useDevice(id)),
    forget: forgetPhone,
    /**
     * The iPhone forgot this PC: remove the dead Windows pairing (the bonds tug made, the same as
     * Start over) and go back to the Connect panel to pair fresh. One press, one removal: presses
     * while it runs are ignored.
     */
    async pairAgain() {
      if (pairingAgain.value) return;
      pairingAgain.value = true;
      try {
        await forgetPhone();
        // Show the pairing steps: Settings › iPhone has them; anywhere else in Settings would hide
        // the Connect panel that now stands in for the Feed.
        if (view.value === "settings" && settingsSection.value !== "iphone") closeSettings();
      } finally {
        pairingAgain.value = false;
      }
    },
    /** Pair the iPhone's Classic (texts) side from inside tug; true on success. */
    async pairTexts(): Promise<boolean> {
      const ok = await attempt(() => api.pairTexts().then(() => true));
      return ok === true;
    },
    async setAdvertising(enabled: boolean) {
      const press = ++advertisePresses;
      const previous = advertiseEnabled.value;
      advertiseEnabled.value = enabled;
      const ok = await attempt(() => api.setAdvertising(enabled).then(() => true));
      // Didn't take: the switch goes back rather than claim tug is (or isn't) visible. Only for
      // the newest press: an older one failing late mustn't undo what was pressed since.
      if (ok !== true && press === advertisePresses && advertiseEnabled.value === enabled) {
        advertiseEnabled.value = previous;
      }
    },
    async setAutostart(enabled: boolean) {
      // Show the change at once, then confirm against what the registry actually holds, so a
      // failure doesn't leave the switch lying about whether tug starts with Windows.
      autostartEnabled.value = enabled;
      const ok = await attempt(() => api.setAutostart(enabled).then(() => true));
      if (ok !== true) {
        autostartEnabled.value = (await attempt(api.getAutostart)) ?? false;
      }
    },
    async confirmPairing(accept: boolean) {
      pairingRequest.value = null;
      await attempt(() => api.confirmPairing(accept));
    },
    /** Settings › Clear history; true only if it worked (lists emptied, "History cleared"). */
    async clearHistory(): Promise<boolean> {
      const emptyLists = () => {
        notifications.value = [];
        messages.value = [];
        calls.value = [];
        hasMore.value = false;
      };
      return clearHistoryNow(() => api.clearHistory(), { emptyLists, say: notify }, errorMessage);
    },
  };
});
