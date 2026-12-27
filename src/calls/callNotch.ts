// What the notch says about a phone call: who, how long,
// and one strip that says whether it records, with the one button that changes it. Plain functions;
// `useCallNotch` has the timers and the presses, `CallNotch.vue` the look.

import { formatAddress, isNameless } from "../lib/format";
import { notchShow, type NotchShow } from "../lib/notch";
import { firstName, type LiveCall } from "./calls";

/** How long the small shape says why it isn't recording. */
export const QUIET_MS = 20_000;
/** How long the result stays after a call. */
export const RESULT_MS = 8_000;
/** At most this long until it's known what became of the call. */
export const ENDED_MS = 40_000;
/** After the strip changed it ignores clicks, so a double click can't undo what was just done. */
export const DEAF_MS = 500;
/** During a call a fresh code has the notch for this long, then the call is back. It stays in Codes. */
export const CODE_MS = 30_000;

/** What you did with this call in the window. */
export interface Hand {
  open: boolean;
  /** Why it isn't recording was said long enough. */
  quiet: boolean;
}
export const HAND: Hand = { open: false, quiet: false };

/** What's switched on, as far as it changes what a call shows. */
export interface Around {
  /** Without one nothing is recorded, and nothing about it is said. */
  crm: boolean;
  /** A call can be moved to this PC. */
  canPlayHere: boolean;
  /** Two calls are going on at once. */
  two: boolean;
}

export interface Who {
  name: string;
  /** A person's first name, when the CRM says it's a person. */
  first: string | null;
  hidden: boolean;
  /** Under the name. */
  where: string;
  detail: string;
}

export function who(c: LiveCall): Who {
  const number = c.number && formatAddress(c.number);
  const name = c.name ?? number ?? "No Caller ID";
  const hidden = c.number === null && isNameless(name);
  const own = number !== name ? number : null;
  const where = c.place ?? (hidden ? "Hidden number" : c.inCrm === false ? "Not in your CRM" : (own ?? ""));
  return {
    name,
    first: firstName(c),
    hidden,
    where,
    detail: c.place && own ? `${c.place}, ${own}` : where,
  };
}

/** Where a call is. "ended": it's over and what became of it isn't known yet. */
export type Phase = "calling" | "call" | "ended" | "saved" | "waiting" | "failed" | "noted";
/** It's going on. */
export const isLive = (at: Phase) => at === "calling" || at === "call";

/** After a call there's only something to say about a recording or a note. */
export function phase(c: LiveCall, around: Around): Phase | null {
  if (c.otherApp !== null || c.state === "ringing") return null;
  if (c.state === "dialing") return "calling";
  if (c.state !== "over") return "call";
  const a = c.after;
  // Without a CRM there's nowhere for it to go, so nothing to say.
  if (!a?.talked || !(around.crm || a.recorded)) return null;
  if (a.failed) return "failed";
  const note = c.note.trim() !== "";
  if (!a.recorded && !note) return null;
  if (a.saved === null) return "ended";
  if (a.saved === false) return "waiting";
  return a.recorded ? "saved" : "noted";
}

export type StripButton = "stop" | "record" | "again" | "cancel" | "no";
export interface Strip {
  look: "rec" | "off" | "ok" | "wait" | "busy";
  /** Not recorded is the usual case, so it has none. */
  title?: string;
  text?: string;
  /** The words in the small shape, where they differ. */
  sign?: string;
  /** Even small it stays up with its words and its button. */
  question?: boolean;
  buttons: StripButton[];
}

/** The same call for the strip while the screen is shared: its words then name nobody. */
export function unnamed(c: LiveCall): LiveCall {
  return { ...c, person: false, name: null, number: c.number && "" };
}

/** The call's sound is on the iPhone, as far as anybody can tell. */
export const isAway = (c: LiveCall) => c.state === "unknown" || !c.here;

/**
 * The strip: what the recording is doing, in words, with the one button that changes it. `null` without a
 * CRM and nothing else to say.
 */
export function strip(c: LiveCall, at: Phase, hand: Hand, around: Around): Strip | null {
  const p = who(c);
  const off = { look: "off", buttons: [] } as const satisfies Strip;
  const away = isAway(c);
  // Its sound can come here. Without the line there's no way to bring it.
  const comes = around.canPlayHere || c.here === true;
  switch (at) {
    case "calling":
      if (!around.crm) return null;
      if (c.armed) return { ...off, title: `Records when ${p.first ?? "they"} answer${p.first ? "s" : ""}`, text: away ? "The call comes to this PC then." : undefined, buttons: ["cancel"] };
      if (!comes) return { ...off, text: "The call is on your iPhone." };
      return { ...off, text: away ? "Record brings the call to this PC when they answer." : "A recording goes to your CRM.", buttons: ["record"] };
    case "ended":
      return { look: "busy", sign: "Saving", title: "Call ended", text: "Saving it to your CRM…", buttons: [] };
    case "saved": {
      const more = c.after?.stopped ? "Up to where it stopped. " : c.note.trim() ? "Your note is in there too. " : "";
      return { look: "ok", title: "Saved to your CRM", text: `${more}The summary is on its way.`, buttons: [] };
    }
    case "waiting":
      return { look: "wait", title: "Waiting for your CRM", text: `It's closed. ${c.after?.recorded ? "The recording" : "Your note"} is safe here and goes over when you open it.`, buttons: [] };
    case "failed":
      return { look: "off", title: "Not recorded", text: "The recording didn't work.", buttons: [] };
    case "noted":
      return { look: "ok", title: "Note saved to your CRM", buttons: [] };
  }
  // Trouble first, then where the call is, then the recording itself.
  if (c.state === "unknown") return { ...off, title: "Lost your iPhone", text: "The call carries on there." };
  if (!around.crm) return null;
  if (around.two) return { ...off, text: "Pickup records one call at a time." };
  if (c.state === "held") return { ...off, text: "The call is on hold." };
  if (c.recording) return { look: "rec", title: "Recording", buttons: ["stop"] };
  if (c.armed) return { look: "busy", sign: "Starting", title: "Starting to record", text: away ? "The call is coming to this PC." : undefined, buttons: [] };
  if (c.asks) return { look: "off", title: "Record this call?", text: away ? "It comes to this PC to record." : undefined, question: true, buttons: ["record", "no"] };
  const why = c.problem && { phone: "The call is on your iPhone.\nIts sound couldn't come to this PC.", sound: "No sound is coming from the call.", disk: "This PC couldn't save it." }[c.problem];
  if (why) return { ...off, title: "Not recording", text: why, question: !hand.quiet, buttons: ["again"] };
  if (c.here === null || !comes) return { ...off, text: "The call is on your iPhone." };
  return { ...off, text: away ? "The call is on your iPhone. Record brings it to this PC." : "A recording goes to your CRM.", buttons: ["record"] };
}

/** How long they've been talking, in seconds. `null` while nobody can know. */
export function talkedFor(c: LiveCall, now: number): number | null {
  if (c.connectedAt === null) return null;
  return Math.max(0, Math.floor(((c.after?.endedAt ?? now) - c.connectedAt) / 1000));
}

/** The call the notch is about: the one going on (the newest, and one on hold last), else the last one with something to say. */
export function current(calls: LiveCall[], says: (c: LiveCall) => boolean): LiveCall | null {
  const mine = calls.filter((c) => c.otherApp === null);
  const on = mine.filter((c) => c.state !== "ringing" && c.state !== "over");
  return on.filter((c) => c.state !== "held").at(-1) ?? on.at(-1) ?? mine.filter((c) => c.state === "over" && says(c)).at(-1) ?? null;
}

/** How a call takes the notch: "quiet" is the small shape with nothing to press at once. */
export type Hold = "open" | "asks" | "quiet" | null;

/**
 * What the notch shows during a call. Unlocking the phone comes first as always, then a fresh code,
 * but not over a card you have open. A new text may lie over the small shape for its 8 seconds. Drop
 * and songs wait until the call is over.
 */
export function withCall(now: Parameters<typeof notchShow>[0], call: Hold): NotchShow | "call" {
  if (call === null) return notchShow(now);
  if (now.unlock) return "unlock";
  if (now.code && call !== "open") return "code";
  return now.text && call === "quiet" ? "text" : "call";
}
