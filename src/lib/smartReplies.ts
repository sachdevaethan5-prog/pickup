// Suggested replies: up to three one-tap answers to an incoming text ("On my way", "Yes", "👍"),
// picked on this PC from what the text says. No network, no AI service: a few plain rules, in
// order, the first that matches wins. Shown as buttons on a text's pop-up and as chips
// above the composer in Messages; a tap sends through the same path as a typed reply.
//
// Nothing is suggested for automated texts (one-time codes, short codes, "Reply STOP"): answering
// a bank's code or a delivery robot with "👍" is never what anyone meant to do.

import type { SmsMessage } from "../types/protocol";
import { findCode } from "./codes";
import { MESSAGES_APP, type Conversation, type ConversationItem } from "./format";

/** At most this many suggestions, so they fit beside Send and Mark read on a pop-up. */
export const MAX_REPLIES = 3;
/** Longest suggestion (characters). The buttons are narrow, and a reply this long is better typed. Mirrors `REPLY_TEXT_MAX` in `toast/spec.rs`. */
export const REPLY_MAX_CHARS = 40;
/** What a text gets when no rule below matches. Editable in Settings › Messages. */
export const DEFAULT_REPLIES: readonly string[] = ["👍", "OK", "Talk soon"];

export interface ReplyRule {
  /** For tests and Settings' explanation; never logged with a message. */
  name: "call" | "ack" | "eta" | "plan" | "question" | "thanks";
  test: RegExp;
  replies: readonly string[];
}

/**
 * The rules, most specific first: "Can you call me?" is a call request before it's a question,
 * "omw" is them on their way (acknowledged), and "Where are you?" is about where you are before
 * it's a question.
 */
export const RULES: readonly ReplyRule[] = [
  {
    name: "call",
    test: /\b(call|ring|phone) me\b|\bgive me a (call|ring)\b|\bcan you call\b/i,
    replies: ["Calling you now", "Call you later"],
  },
  {
    // They're on their way: acknowledge it. Offering "On my way" back would be wrong.
    name: "ack",
    test: /\bomw\b|\bon my way\b|\bbe there soon\b/i,
    replies: ["See you soon", "👍", "Drive safe"],
  },
  {
    name: "eta",
    test: /\bwhere (are|r) (you|u)\b|\beta\b|\bhow long\b|\bhow far\b|\bwhen will (you|u) (be|get)\b/i,
    replies: ["On my way", "I'll be there in 5 minutes", "Running late"],
  },
  {
    // They suggest something: a bare "Yes" is short for a plan.
    name: "plan",
    test: /\b(want to|wanna|how about|what about|should we|shall we|let'?s|(are )?(you|u) (down|free|up for)|does .{1,30} work|can (you|u|we) do)\b/i,
    replies: ["Yes, that sounds good", "No, I can't", "Let me check"],
  },
  {
    name: "question",
    test: /\?|\b(are|can|did|do|will|could|would|have) (you|u)\b|\bwhat time\b/i,
    replies: ["Yes", "No", "Let me check"],
  },
  {
    name: "thanks",
    test: /\b(thanks|thank you|thank u|thanx|thx|ty|tysm|cheers|much appreciated|appreciate it)\b/i,
    replies: ["You're welcome", "👍"],
  },
];

/** Wording automated senders use: opt-outs and no-reply notices. */
const AUTOMATED = /\b(reply|text|txt|send)\s+(stop|unstop|help)\b|\bunsubscribe\b|\bopt[- ]?out\b|\b(do not|don't|please don't) reply\b|\bno-?reply\b|\bmsg\s*&\s*data rates\b/i;

/**
 * A short code (a 3–6 digit sender like "72975"), which is a business or a robot, never a person
 * waiting for "On my way". Emails and full numbers aren't.
 */
export function isShortCode(address: string | null | undefined): boolean {
  if (!address || address.includes("@")) return false;
  const t = address.trim();
  if (!/^\+?[\d\s().-]+$/.test(t)) return false;
  const digits = t.replace(/\D/g, "").length;
  return digits > 0 && digits <= 6;
}

/**
 * Whether a text reads as automated: it carries a one-time code (tug's own code detection, the same
 * one behind Copy code), or an opt-out / no-reply line.
 */
export function looksAutomated(text: string): boolean {
  return findCode(text) !== null || AUTOMATED.test(text);
}

/**
 * A suggestion list made safe to show and send: trimmed, no control characters, no blanks, no
 * repeats (ignoring case), each at most {@link REPLY_MAX_CHARS} characters, at most
 * {@link MAX_REPLIES}. Used for the defaults people type in Settings too.
 */
export function cleanReplies(list: readonly unknown[] | null | undefined): string[] {
  const out: string[] = [];
  const seen = new Set<string>();
  for (const raw of list ?? []) {
    if (typeof raw !== "string") continue;
    // Control characters become spaces: a toast's XML would refuse them, and a reply never needs one.
    const text = raw.replace(/[\u0000-\u001f\u007f-\u009f]/g, " ").replace(/\s+/g, " ").trim();
    if (!text || Array.from(text).length > REPLY_MAX_CHARS) continue;
    const key = text.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    out.push(text);
    if (out.length === MAX_REPLIES) break;
  }
  return out;
}

/**
 * The saved default list (`ui.smartReplyDefaults`): never saved means {@link DEFAULT_REPLIES}; a
 * saved list is cleaned (so an emptied list stays empty: no suggestions when no rule matches);
 * anything unreadable falls back to the defaults.
 */
export function parseReplyDefaults(raw: string | null | undefined): string[] {
  if (raw == null || raw === "") return [...DEFAULT_REPLIES];
  try {
    const list: unknown = JSON.parse(raw);
    return Array.isArray(list) ? cleanReplies(list) : [...DEFAULT_REPLIES];
  } catch {
    return [...DEFAULT_REPLIES];
  }
}

/** Texts of yours it takes to know how you write. */
const KNOWS_YOU_AFTER = 5;

/** What people write for the same thing. The one you use most is offered. */
const SAME: Record<string, readonly string[]> = {
  "On my way": ["otw", "omw"],
  Yes: ["yeah", "yea", "yep", "yup", "ya", "yh"],
  No: ["nah", "naw", "nope", "na"],
  OK: ["okay", "k", "kk", "bet", "aight", "alright", "sounds good"],
  "You're welcome": ["np", "no problem", "no worries", "ofc", "of course", "yw", "anytime"],
  "Let me check": ["lemme check", "let me see", "lemme see"],
  "Talk soon": ["ttyl", "talk later"],
  "See you soon": ["see u soon", "cya soon", "see ya soon"],
};

/** How often you wrote it. It counts only at the start ("nah, not tonight"), "otw" anywhere. */
function uses(what: string, sent: readonly string[]): number {
  const start = /^o[mt]w$/.test(what) ? "(^|[^\\w'’])" : "^";
  const at = new RegExp(`${start}${what}(?![\\w'’])`, "i");
  return sent.filter((t) => at.test(t.trim())).length;
}

/**
 * The built-in replies the way you'd write them, going by the texts you sent from this PC and the `examples`
 * you wrote in Settings: your word for it, small letters, no apostrophes or commas if that's how you text.
 * Counted here, nothing is kept.
 */
export function inYourWords(replies: readonly string[], sent: readonly string[], examples: readonly string[] = []): string[] {
  const words = [...examples, ...sent].filter((t) => /\p{L}/u.test(t) && !/^\s*https?:/i.test(t));
  if (!examples.length && words.length < KNOWS_YOU_AFTER) return [...replies];
  const small = words.filter((t) => /^[^\p{L}]*\p{Ll}/u.test(t)).length >= words.length * 0.8;
  const count = (re: RegExp) => words.filter((t) => re.test(t)).length;
  const bare = count(/\b(dont|didnt|cant|wont|im|ive|ill|youre|thats|isnt|doesnt|whats)\b/i) > count(/\w['’](t|m|ve|re|s|ll|d)\b/i);
  return replies.map((r) => {
    let [best, most] = [r, uses(r, words)];
    for (const other of SAME[r] ?? []) {
      const n = uses(other, words);
      if (n > most) [best, most] = [other, n];
    }
    if (bare) best = best.replace(/['’]/g, "");
    if (!count(/,/)) best = best.replace(/,/g, "");
    return small ? best.toLowerCase() : best[0].toUpperCase() + best.slice(1);
  });
}

/** The saved examples (`ui.replyExamples`), one a line. */
export const parseExamples = (raw: string | null | undefined): string[] =>
  (raw ?? "").split("\n").map((t) => t.trim()).filter(Boolean).slice(0, 20);

export interface ReplyOptions {
  /** Settings › Messages › Suggested replies (on by default). */
  enabled: boolean;
  /** The list for texts no rule matches (Settings); {@link DEFAULT_REPLIES} unless changed. */
  defaults: readonly string[];
  /** What you wrote yourself, so they sound like you ({@link inYourWords}). */
  sent?: readonly string[];
  /** A few you wrote in Settings the way you'd text them. */
  examples?: readonly string[];
  /** Who sent it (number or email), to leave short codes out. */
  sender?: string | null;
}

/**
 * Up to three replies for an incoming text, or none: switched off, nothing to read (a photo, or a
 * notification without a preview), or an automated text.
 */
export function suggestReplies(text: string | null | undefined, opts: ReplyOptions): string[] {
  if (!opts.enabled) return [];
  const body = (text ?? "").trim();
  if (!body || isShortCode(opts.sender) || looksAutomated(body)) return [];
  const rule = RULES.find((r) => r.test.test(body));
  // Ones typed in Settings are in your words already.
  const ours = rule ? rule.replies : opts.defaults.join("\n") === DEFAULT_REPLIES.join("\n") ? DEFAULT_REPLIES : null;
  return cleanReplies(ours ? inYourWords(ours, opts.sent ?? [], opts.examples) : opts.defaults);
}

/** Which rule a text falls under ("default" when none), for tests. */
export function ruleFor(text: string): ReplyRule["name"] | "default" {
  return RULES.find((r) => r.test.test(text.trim()))?.name ?? "default";
}

/** An incoming item of a conversation: its text and who sent it. Null for what you sent. */
function incoming(item: ConversationItem, fallbackSender: string | null): { text: string; sender: string | null } | null {
  if (item.kind === "message") {
    const m: SmsMessage = item.m;
    return m.direction === "in" ? { text: m.body, sender: m.address } : null;
  }
  return { text: item.n.message || item.n.subtitle, sender: fallbackSender };
}

/**
 * The chips above the composer in Messages: replies to the conversation's newest item, only while
 * that's a text they sent (once you've answered, or a send of yours is the newest, there are none).
 * Only Messages conversations, the ones tug can reply to.
 */
export function conversationReplies(c: Pick<Conversation, "appId" | "items" | "address" | "groupId"> | null, opts: Omit<ReplyOptions, "sender">): string[] {
  // Not in a group: one press would go to everyone in it.
  if (!c || c.appId !== MESSAGES_APP || c.groupId != null || !opts.enabled) return [];
  const last = c.items[c.items.length - 1];
  if (!last) return [];
  const from = incoming(last, c.address);
  return from ? suggestReplies(from.text, { ...opts, sender: from.sender }) : [];
}
