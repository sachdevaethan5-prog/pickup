// Ctrl+K actions: a few verbs typed into search, so common things become keystrokes.
// "text zoe running late", "pause", "copy code", "clear all", "new message". Pure, so it's tested.

import type { CallRecord, MediaCommand, PhoneNotification } from "../types/protocol";
import { normalizeAddress, numberTail } from "./address";
import { appLabel, callApp, callTime, PHONE_APP, cleanName, formatAddress, isConversation, missedCallFor, threadKey } from "./format";

export interface Person {
  name: string;
  address: string;
}

/** Everyone "text …" and "call …" can mean, plus the callers the phone named who aren't among them. */
export function withCallers(people: Person[], calls: CallRecord[]): Person[] {
  const known = new Set(people.map((p) => p.address));
  const out = [...people];
  for (const c of calls) {
    if (!c.name || !c.number || known.has(c.number)) continue;
    known.add(c.number);
    out.push({ name: c.name, address: c.number });
  }
  return out;
}

/** An app with notifications still in the feed, so "Show Gmail notifications" can scroll to it. */
export interface AppFeed {
  appId: string;
  label: string;
  /** The newest feed notification for the app, to scroll to and highlight. */
  focusId: number;
}

/**
 * Live context the one-off actions need to describe themselves exactly and run safely.
 * The parse stays pure: the store hands it what's waiting, so a row says what it will do.
 */
export interface ActionContext {
  /** The newest one-time code waiting, and the notifications it came in on. */
  code?: { code: string; from: PhoneNotification[] } | null;
  /** Notifications still on the phone that "clear all" would clear. */
  clearable?: PhoneNotification[];
  /** Whether Do not disturb is on right now. */
  doNotDisturb?: boolean;
  /** How many conversations have unread texts, for "mark all read". */
  unread?: number;
  /** Apps with notifications in the feed, to match a typed app name against. */
  apps?: AppFeed[];
  /** Calling from tug passed its hands-free check, so "call zoe" can dial. */
  canDial?: boolean;
  /** The phone's recent calls, newest first, to say so when dialing isn't how they last called. */
  calls?: CallRecord[];
  /** This PC leaves texts and calls to another one, so there is nothing to turn on. */
  callsOff?: boolean;
  /** Notifications, to find a missed call "call zoe" can call back from without hands-free. */
  notifications?: PhoneNotification[];
  /** Voice typing is switched on (Settings › General). */
  voiceTyping?: boolean;
}

export type Action =
  | { kind: "send"; person: Person; text: string; label: string; detail: string }
  | { kind: "open-chat"; person: Person; label: string; detail: string }
  | { kind: "call"; person: Person; label: string; detail: string }
  /** "call zoe" before calling from tug has been checked: points to where to turn it on. */
  | { kind: "call-setup"; label: string }
  | { kind: "media"; command: MediaCommand; label: string }
  | { kind: "copy-code"; code: string | null; from: PhoneNotification[]; label: string }
  | { kind: "clear-all"; items: PhoneNotification[]; label: string }
  | { kind: "mark-all-read"; count: number; label: string }
  | { kind: "dnd"; enabled: boolean; label: string }
  /** Voice typing on or off: hold a shortcut, talk, and tug types it. */
  | { kind: "voice"; enabled: boolean; label: string }
  | { kind: "show-app"; appId: string; focusId: number; label: string }
  /** Send what's on the PC's clipboard to the phone's Tugboat page. */
  | { kind: "send-clipboard"; label: string }
  | { kind: "open"; target: OpenTarget; label: string };

/** Panels and screens Ctrl+K can open by name. */
export type OpenTarget = "new-message" | "settings" | "tugboat" | "calls" | "codes" | "live";

const MEDIA: Array<[string[], MediaCommand, string]> = [
  [["play", "resume"], "play", "Play"],
  [["pause", "stop"], "pause", "Pause"],
  [["next", "skip", "next track"], "nextTrack", "Next track"],
  [["back", "previous", "prev", "previous track"], "previousTrack", "Previous track"],
  [["louder", "volume up"], "volumeUp", "Volume up"],
  [["quieter", "volume down"], "volumeDown", "Volume down"],
];

const OPEN: Array<[string[], OpenTarget, string]> = [
  [["new message", "new text", "compose"], "new-message", "New message"],
  [["settings", "preferences"], "settings", "Settings"],
  // Tugboat: files and text to and from the phone over Wi-Fi.
  [["tugboat", "pickup drop", "drop", "send files", "send file", "send to phone", "send to iphone", "send to android"], "tugboat", "Wi-Fi Drop"],
  [["calls", "recent calls"], "calls", "Calls"],
  [["codes"], "codes", "Codes"],
  // The live phone: the iPhone's screen in its own window, to see and use from here.
  [["open my iphone", "my iphone", "open iphone", "iphone", "open my phone", "my phone", "phone", "phone screen", "live phone", "mirror"], "live", "Open my iPhone"],
];

// Exact phrases only, so "clear" or "code" inside a longer search never fire a one-off action.
const COPY_CODE = ["copy code", "code"];
const CLEAR_ALL = ["clear all", "clear everything", "clear all notifications"];
const MARK_READ = ["mark all read", "mark all as read", "mark everything read"];
const SEND_CLIPBOARD = [
  "clipboard",
  "send clipboard",
  "send clipboard to iphone",
  "send clipboard to phone",
  "share clipboard",
  "paste to iphone",
  "paste to phone",
  "copy to iphone",
  "copy to phone",
];
const DND = /^(?:do not disturb|dnd)(?:\s+(on|off))?$/i;
const VOICE = /^(?:voice typing|voice to code|voice|dictation)(?:\s+(on|off))?$/i;

const SEND = /^(?:text|msg|message|tell|send)\s+(.+)$/i;
const CALL = /^(?:call|ring|phone)\s+(.+)$/i;

/** Lowercase, drop emoji/symbols, collapse spaces: "zoe 💜" → "zoe". */
function key(s: string): string {
  return cleanName(s)
    .toLowerCase()
    .replace(/[^\p{L}\p{N}' ]+/gu, " ")
    .replace(/\s+/g, " ")
    .trim();
}

/** The ways someone might be typed: full name, and first name. */
function keys(p: Person): string[] {
  const full = key(p.name);
  const first = full.split(" ")[0];
  return [...new Set([full, first].filter(Boolean))];
}

export function parseActions(query: string, people: Person[], ctx: ActionContext = {}): Action[] {
  const q = query.trim().replace(/\s+/g, " ");
  if (!q) return [];
  const lower = q.toLowerCase();
  const out: Action[] = [];

  for (const [words, command, label] of MEDIA) {
    if (words.includes(lower)) out.push({ kind: "media", command, label });
  }
  for (const [words, target, label] of OPEN) {
    if (words.includes(lower)) out.push({ kind: "open", target, label });
  }
  if (COPY_CODE.includes(lower)) out.push(copyCodeAction(ctx));
  if (CLEAR_ALL.includes(lower)) out.push(clearAllAction(ctx));
  if (MARK_READ.includes(lower)) out.push(markReadAction(ctx));
  if (SEND_CLIPBOARD.includes(lower)) out.push({ kind: "send-clipboard", label: "Send clipboard to iPhone" });
  const dnd = DND.exec(lower);
  if (dnd) out.push(dndAction(dnd[1], ctx));
  const voice = VOICE.exec(lower);
  if (voice) out.push(voiceAction(voice[1], ctx));
  // Bare "phone" opens the live phone, and the search for the word comes right under it. "phon"
  // still offers the Phone app's notifications.
  if (!out.some((x) => x.kind === "open" && x.target === "live")) out.push(...appActions(q, ctx));

  const m = SEND.exec(q);
  if (m) out.push(...sendActions(m[1], people));
  const c = CALL.exec(q);
  if (c) out.push(...callActions(c[1], people, ctx));
  return out;
}

/**
 * "call zoe": the iPhone calls a person (or a typed number). Only the whole name counts,
 * nothing after it. Back from their missed call when the phone has one (no hands-free needed),
 * else by dialing when this PC can; otherwise a row says why it can't.
 */
function callActions(rest: string, people: Person[], ctx: ActionContext): Action[] {
  const found = findPeople(rest, people).filter((m) => m.text === "");
  return found.map(({ person }): Action => {
    const name = cleanName(person.name);
    const missed = missedCallFor(ctx.notifications ?? [], person);
    if (missed) {
      const app = callApp(missed) ? ` ${appLabel(missed)}` : "";
      return { kind: "call", person, label: `Call ${name} back`, detail: `From their missed${app} call` };
    }
    if (ctx.canDial) {
      // Dialing is always a normal call. If their last one came through an app, or nobody knows, it says so.
      const last = ctx.calls?.find((c) => c.number === person.address);
      const number = formatAddress(person.address);
      const detail = last && last.appId !== PHONE_APP ? `Normal phone call to ${number}` : number;
      return { kind: "call", person, label: `Call ${name}`, detail };
    }
    if (ctx.callsOff) return { kind: "call-setup", label: `Can't call ${name}: this PC only gets notifications and codes` };
    return { kind: "call-setup", label: `Can't call ${name} yet: turn on Settings › Calls › Calls on this PC` };
  });
}

/** Copy the newest one-time code; with none waiting the row says so and does nothing. */
function copyCodeAction(ctx: ActionContext): Action {
  const found = ctx.code ?? null;
  return found
    ? { kind: "copy-code", code: found.code, from: found.from, label: `Copy code ${found.code}` }
    : { kind: "copy-code", code: null, from: [], label: "No recent code to copy" };
}

/** Clear every clearable notification on the phone; the row names the exact count. */
function clearAllAction(ctx: ActionContext): Action {
  const items = ctx.clearable ?? [];
  const label = items.length
    ? `Clear ${items.length} notification${items.length === 1 ? "" : "s"} on your iPhone`
    : "Nothing to clear on your iPhone";
  return { kind: "clear-all", items, label };
}

/** Mark every conversation seen in tug and its texts read on the phone. */
function markReadAction(ctx: ActionContext): Action {
  const count = ctx.unread ?? 0;
  const label = count
    ? `Mark ${count} conversation${count === 1 ? "" : "s"} read`
    : "Everything's already read";
  return { kind: "mark-all-read", count, label };
}

/** Toggle Do not disturb, or set it outright with "on"/"off"; the row shows the result. */
function dndAction(explicit: string | undefined, ctx: ActionContext): Action {
  const enabled = explicit ? explicit.toLowerCase() === "on" : !(ctx.doNotDisturb ?? false);
  return { kind: "dnd", enabled, label: `Turn ${enabled ? "on" : "off"} Do not disturb` };
}

/** Turn voice typing on or off, or set it outright with "on"/"off"; the row shows the result. */
function voiceAction(explicit: string | undefined, ctx: ActionContext): Action {
  const enabled = explicit ? explicit.toLowerCase() === "on" : !(ctx.voiceTyping ?? false);
  return { kind: "voice", enabled, label: `Turn ${enabled ? "on" : "off"} voice typing` };
}

/** Typing an app's name offers to jump the feed to its notifications. Only apps that have some. */
function appActions(query: string, ctx: ActionContext): Action[] {
  const qk = key(query);
  if (qk.length < 2) return []; // a single letter would match too much to be a choice
  return (ctx.apps ?? [])
    .filter((app) => key(app.label).startsWith(qk))
    .slice(0, 4)
    .map((app) => ({ kind: "show-app", appId: app.appId, focusId: app.focusId, label: `Show ${app.label} notifications` }));
}

function sendActions(rest: string, people: Person[]): Action[] {
  return findPeople(rest, people).map(({ person, text }) => build(person, text));
}

/** Who "rest" starts with (and what follows the name), or a number typed directly. */
function findPeople(rest: string, people: Person[]): Array<{ person: Person; text: string }> {
  const lowerRest = rest.toLowerCase();
  // A number typed directly: "text 302 555 0100 on my way".
  const num = /^(\+?[\d\s().-]{7,}\d)(?:\s+(.*))?$/.exec(rest);
  if (num) {
    const address = num[1].replace(/[^\d+]/g, "");
    const person = { name: formatAddress(address.length === 10 ? `+1${address}` : address), address };
    return [{ person, text: (num[2] ?? "").trim() }];
  }
  // The longest name that starts what was typed wins; ties (two "Jo"s) all show, so
  // the right person is picked on purpose, never guessed.
  let best = 0;
  let matches: Array<{ person: Person; text: string }> = [];
  for (const p of people) {
    for (const k of keys(p)) {
      if (lowerRest !== k && !lowerRest.startsWith(`${k} `)) continue;
      if (k.length < best) continue;
      const text = rest.slice(k.length).trim();
      if (k.length > best) {
        best = k.length;
        matches = [];
      }
      if (!matches.some((x) => x.person.address === p.address)) matches.push({ person: p, text });
    }
  }
  return matches.slice(0, 4);
}

function build(person: Person, text: string): Action {
  const detail = formatAddress(person.address);
  return text
    ? { kind: "send", person, text, label: `Send “${text}” to ${cleanName(person.name)}`, detail }
    : { kind: "open-chat", person, label: `Message ${cleanName(person.name)}`, detail };
}

/**
 * What happens after Ctrl+K sent a text. "sent", "unconfirmed" (in the conversation as May have
 * sent) and "failed" (in the conversation as Not sent, with Retry) open the conversation; "error"
 * means nothing was recorded, so the palette comes back with what was typed rather than lose it
 * (the composer keeps its text the same way).
 */
export function afterPaletteSend(
  result: "sent" | "unconfirmed" | "failed" | "error",
): "open-conversation" | "restore-query" {
  return result === "error" ? "restore-query" : "open-conversation";
}

/**
 * Where a notification picked from Ctrl+K's results opens. A Messages notification opens its
 * conversation; every other app's, WhatsApp and Teams included, opens its row in the Feed, never a
 * Messages thread tug couldn't reply in. One already cleared from the Feed shows in full in place.
 */
export function notificationPick(
  n: Pick<PhoneNotification, "appId" | "title" | "removedAt">,
): { open: "messages"; thread: string } | { open: "feed" } | { open: "here" } {
  if (isConversation(n)) return { open: "messages", thread: threadKey(n) };
  return n.removedAt == null ? { open: "feed" } : { open: "here" };
}

/** At most this many recent calls under Calls in Ctrl+K. */
export const CALL_RESULTS = 5;

/** "missed", "missed calls", "missed calls from zoe": missed calls only, from whoever follows. */
const MISSED = /^missed(?:\s+calls?)?(?:\s+from)?(?:\s+(.+))?$/i;
/** A typed phone number, or part of one: "0142", "(302) 555-0142", "+44 7700 900123". */
const NUMBERISH = /^\+?[\d\s().-]+$/;

/**
 * The phone's recent calls that match what was typed in Ctrl+K, newest first, at most `limit`.
 * A name matches when each typed word starts a word of the caller's name: the contact's name for
 * that number now (`nameFor`, as the Calls list shows it) or the name the phone gave the call. Part
 * of a number matches its digits (3 or more, like People), and a whole number typed another way
 * (`07700 900123` for `+447700900123`) its last 10. "missed" lists missed calls, of anyone or of
 * whoever follows ("missed zoe", "missed calls from 0142").
 */
export function matchCalls(
  query: string,
  calls: CallRecord[],
  nameFor: Map<string, string>,
  limit = CALL_RESULTS,
): CallRecord[] {
  const q = query.trim().replace(/\s+/g, " ");
  if (!q) return [];
  const missed = MISSED.exec(q);
  const matches = callMatcher(missed ? (missed[1] ?? "") : q, nameFor);
  if (!matches) return [];
  return calls
    .filter((c) => (!missed || c.direction === "missed") && matches(c))
    .sort(newestCallFirst)
    .slice(0, limit);
}

/** Who `who` means among calls: anyone (nothing typed), a number, or a name; null when it can't match. */
function callMatcher(who: string, nameFor: Map<string, string>): ((c: CallRecord) => boolean) | null {
  if (!who) return () => true;
  if (NUMBERISH.test(who)) {
    const digits = who.replace(/\D/g, "");
    // Fewer than 3 digits would match almost every number.
    if (digits.length < 3) return null;
    const tail = numberTail(normalizeAddress(who));
    return (c) =>
      !!c.number && (c.number.replace(/\D/g, "").includes(digits) || (tail !== null && numberTail(c.number) === tail));
  }
  const words = key(who).split(" ").filter(Boolean);
  if (!words.length) return null;
  const starts = (name: string | null | undefined) => {
    if (!name) return false;
    const parts = key(name).split(" ");
    return words.every((w) => parts.some((p) => p.startsWith(w)));
  };
  return (c) => starts(c.number ? nameFor.get(c.number) : null) || starts(c.name);
}

/** Newest first; calls without a time can't be placed, so they go last (in the order they came). */
function newestCallFirst(a: CallRecord, b: CallRecord): number {
  const x = callTime(a)?.getTime();
  const y = callTime(b)?.getTime();
  if (x === undefined || y === undefined) return x === undefined ? (y === undefined ? 0 : 1) : -1;
  return y - x;
}

/**
 * How Pickup can call someone: back from their missed call, back through the app they called with (on
 * the phone's screen), a normal call by dialing, or not yet.
 */
export type CallRoute = "back" | "app" | "dial" | null;

/**
 * What the button on a call in Calls says it does, before it's pressed: the tooltip, and the shorter
 * text for a screen reader. `app` is the app the call came through, if that isn't Phone. Dialing is
 * always a normal call, so when nobody knows how they called, it says that.
 */
export function callLabels(name: string, call: Pick<CallRecord, "appId">, route: CallRoute, app: string | null) {
  if (route === "dial" && !call.appId) {
    const text = `Call ${name} on your iPhone as a normal phone call`;
    return { title: text, spoken: text };
  }
  const spoken = `Call ${name}${route === "back" || route === "app" ? " back" : ""}${app ? ` with ${app}` : ""}`;
  return { title: `${spoken} on your iPhone`, spoken };
}

/**
 * What picking a call in Ctrl+K does, and the words its row shows for it. Never a call: a search
 * result is picked with Enter, often by reflex (typing "missed" puts the newest missed call first
 * and selected), and a call placed by accident reaches a real person. When tug can call them
 * (`route`, the store's `callRoute`) it opens Calls on that call, its Call back button one click
 * away; "call zoe" in Ctrl+K still calls on purpose. When it can't, their conversation, to text
 * them instead. A withheld number has no one to call or text: Calls, on that call.
 */
export function callPick(
  c: Pick<CallRecord, "direction" | "number">,
  route: CallRoute,
): { open: "message" | "calls"; label: string } {
  if (!c.number || route) return { open: "calls", label: "Show in Calls" };
  return { open: "message", label: "Message" };
}
