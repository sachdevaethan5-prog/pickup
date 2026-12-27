// "This is a new text": the one place that decides it, for the notch and the pop-up.
//
// A text reaches Pickup twice: as the iPhone's notification (ANCS) and as the text itself (message
// access). Either can come first, seconds apart, and the iPhone often sends no notification at all
// (the conversation was open there, or many texts came at once). The notification gets a moment
// (`TEXT_WAIT_MS`) to come first, because it can be acted on. Without one the text speaks for
// itself, in the notification's shape, so everything after it (settings, buttons, words) is the
// same. A notification that comes later for a text already told says nothing.

import type { Contact, PhoneNotification, SmsMessage } from "../types/protocol";
import { isAddressLike } from "./address";
import { isUnreadable } from "./attachments";
import { textSender } from "./codeFeed";
import { groupKey, inGroup, isConversation, MESSAGES_APP, notificationTime, threadKey } from "./format";

/** How long a text waits for its notification before it's told without one. */
export const TEXT_WAIT_MS = 3000;
/**
 * A text the phone sent longer ago than this is caught-up history, not news (the slowest look for
 * texts while connected is every 30 s). A notification and a text further apart aren't the same one.
 */
export const TEXT_FRESH_MS = 2 * 60_000;
/**
 * Ids for texts told without a notification (and code texts): the message id plus this, so they
 * never meet a notification's id. Under the ids of Pickup's own pop-ups (2,000,000,000).
 */
export const TEXT_ID_BASE = 1_000_000_000;

const nameFor = (contacts: Contact[]) => new Map(contacts.map((c) => [c.address, c.name]));

/** When the phone says it was sent (phone-local without a zone, read as this PC's), or null. */
function sentTime(m: SmsMessage): number | null {
  const t = m.sentAt ? new Date(m.sentAt).getTime() : NaN;
  return Number.isNaN(t) ? null : t;
}

/** Whether a text that just reached Pickup was also just sent. One without a time counts: nothing says it's old. */
export function isFreshText(m: SmsMessage): boolean {
  const sent = sentTime(m);
  return sent === null || Math.abs(m.receivedAt - sent) < TEXT_FRESH_MS;
}

/** A text without a notification, in a notification's shape. Not on the phone, so nothing clears it there. */
export function textAsNotification(m: SmsMessage, contacts: Contact[]): PhoneNotification {
  const sender = textSender(m, nameFor(contacts));
  return {
    ...(m.groupId != null && { thread: groupKey(m.groupId), from: sender }),
    id: TEXT_ID_BASE + m.id,
    appId: MESSAGES_APP,
    appName: "Messages",
    category: "social",
    title: m.groupId != null ? inGroup(sender, m) : sender,
    subtitle: "",
    message: m.body,
    postedAt: m.sentAt,
    receivedAt: m.receivedAt,
    flags: { silent: false, important: false, preExisting: false, positiveAction: false, negativeAction: false },
    positiveLabel: "",
    negativeLabel: "",
    removedAt: null,
    live: false,
    fresh: true,
  };
}

const squash = (s: string) => s.replace(/\s+/g, " ").trim();

/** Same person, same words, close in time. */
function sameText(n: PhoneNotification, m: SmsMessage, contacts: Contact[]): boolean {
  if (!isConversation(n)) return false;
  const apart = Math.min(
    Math.abs(n.receivedAt - m.receivedAt),
    Math.abs(notificationTime(n).getTime() - (sentTime(m) ?? m.receivedAt)),
  );
  if (apart >= TEXT_FRESH_MS) return false;
  const sender = textSender(m, nameFor(contacts));
  const key = threadKey({ appId: MESSAGES_APP, title: sender });
  const person = threadKey(n) === key;
  // The phone hands some texts over with no readable words; their notification has them.
  if (person && isUnreadable(m.body)) return true;
  if (squash(n.message || n.subtitle) !== squash(m.body)) return false;
  // A number Pickup has no name for yet, while the phone's notification says the name.
  return person || (isAddressLike(sender) && !isAddressLike(n.title));
}

/** Remembers what was told and which notification belongs to which text, one to one ("ok", "ok" are two). */
export class TextNotices {
  /** Texts told without a notification, until theirs comes. */
  private told: SmsMessage[] = [];
  /** Notifications that already stand for a text. */
  private taken = new Set<number>();

  /**
   * A text's wait is over. The notice for it, or null when its notification came (and said it) or
   * it's history.
   */
  text(m: SmsMessage, notifications: PhoneNotification[], contacts: Contact[]): PhoneNotification | null {
    const own = notifications.find((n) => !this.taken.has(n.id) && sameText(n, m, contacts));
    if (own) this.taken.add(own.id);
    if (own || !isFreshText(m)) return null;
    this.told = [...this.told.slice(-99), m];
    return textAsNotification(m, contacts);
  }

  /** A notification just came. True when its text was told already, so it says nothing. */
  alreadyTold(n: PhoneNotification, contacts: Contact[]): boolean {
    const m = this.told.find((x) => sameText(n, x, contacts));
    if (!m) return false;
    this.told = this.told.filter((x) => x !== m);
    this.taken.add(n.id);
    return true;
  }
}
