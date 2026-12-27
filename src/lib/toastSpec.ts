// What a pop-up offers for one phone notification: a reply box for a text from a
// person tug can answer, Mark read for Messages conversations, Copy code, Call back for a missed
// call, Clear for anything clearable. Other chat apps (WhatsApp, Teams…) get no reply box, no
// suggestions and no Mark read: tug can't send to them, and they aren't Messages conversations.
// Whether it pops up at all is decided by the store (settings, mute, do-not-disturb, rate
// limit); the backend builds and handles the toast.

import type { Contact, InGroup, PhoneNotification, SmsMessage, TextGroup, ToastSpec } from "../types/protocol";
import { appLabel, canClear, cleanName, firstName, formatAddress, groupConversations, groupTitle, isConversation, threadKey } from "./format";
import { groupFaces } from "./groups";
import { codeIn } from "./codes";
import { suggestReplies, type ReplyOptions } from "./smartReplies";
import { toastKind } from "./sharePrivacy";
import { TEXT_ID_BASE } from "./textNotices";

/** iOS names a sender it has no contact for by their number or email. */
function addressInTitle(title: string): string | null {
  const t = cleanName(title);
  const digits = t.replace(/\D/g, "");
  if (/^\+?[\d\s().-]+$/.test(t) && digits.length >= 7) return t;
  if (/^[^\s@]+@[^\s@]+\.[^\s@]+$/.test(t)) return t;
  return null;
}

/**
 * Whether a reply sent from a pop-up reads the conversation (seen here, read and cleared on the
 * phone), as replying on the phone would. Only a reply the phone took: a failed or unconfirmed one
 * leaves the conversation unread, with the notification still there to come back to. No stored
 * row (an older backend) keeps the old behaviour.
 */
export function replyReadsConversation(message: SmsMessage | null | undefined): boolean {
  return !message || message.status === "accepted" || message.status === "sent";
}

/**
 * How a send from tug's composer went, by the same rule: "sent" only when the phone took it (the
 * conversation's notifications can be cleared), "unconfirmed" when it may have sent but the phone
 * never said ("May have sent"), "failed" for "Not sent" with Retry.
 */
export function sendOutcome(message: SmsMessage): "sent" | "unconfirmed" | "failed" {
  if (message.status === "failed") return "failed";
  return replyReadsConversation(message) ? "sent" : "unconfirmed";
}

/**
 * Where a reply to this Messages notification goes. A pop-up's reply box doesn't show which
 * number it sends to, so it only gets one when there's exactly one: the conversation's only
 * number, or the number/email iOS shows for an unknown sender. When the name has several numbers
 * (two people with the same name, or one person with two phones) `to` is null and `ambiguous`
 * is set: the pop-up offers "Open in tug" instead, where the number is shown and can be picked.
 * A text Pickup told itself always has one: the number it came from.
 */
export function replyTarget(
  n: PhoneNotification,
  messages: SmsMessage[],
  contacts: Contact[],
): { to: string | null; ambiguous: boolean } {
  // Only the Messages app: WhatsApp, Teams and every other app can't be answered from tug.
  if (!isConversation(n)) return { to: null, ambiguous: false };
  const text = isOwnText(n) ? messages.find((m) => TEXT_ID_BASE + m.id === n.id) : undefined;
  if (text && !n.thread && text.groupId == null) return { to: text.address, ambiguous: false };
  const key = threadKey(n);
  const all = groupConversations([n], messages, contacts);
  // A group has no number: a reply goes to all of it (`writtenIn`), never to one of them.
  if (n.thread || (!isOwnText(n) && all.some((c) => c.groupId != null && c.notifications.includes(n)))) return { to: null, ambiguous: true };
  const conversation = all.find((c) => c.key === key);
  if (conversation && conversation.addresses.length > 1) return { to: null, ambiguous: true };
  return { to: conversation?.address ?? addressInTitle(n.title), ambiguous: false };
}

/** The one number a reply to this notification would go to, or null (see `replyTarget`). */
export function replyAddress(n: PhoneNotification, messages: SmsMessage[], contacts: Contact[]): string | null {
  return replyTarget(n, messages, contacts).to;
}

/** The groups there are, and whether Pickup can answer one on the iPhone's screen. */
export interface Groups {
  list: TextGroup[];
  can: boolean;
}

/** Pickup made it from the text itself, so its `thread` says for sure whether that was in a group. */
const isOwnText = (n: PhoneNotification) => n.id >= TEXT_ID_BASE;

/** The group this was written in, and who wrote it. */
function writtenIn(n: PhoneNotification, messages: SmsMessage[], contacts: Contact[], groups: Groups) {
  if (!isConversation(n) || !messages.some((m) => m.groupId != null)) return null;
  const all = groupConversations([n], messages, contacts).filter((c) => c.groupId != null);
  const c = all.find((x) => (isOwnText(n) ? x.key === n.thread : x.notifications.includes(n)));
  if (!c) return null;
  const g = groups.list.find((x) => x.id === c.groupId);
  const words = (n.message || n.subtitle).trim();
  const text = c.items.filter((i) => i.kind === "message" && i.m.direction === "in" && i.body.trim() === words).at(-1);
  const by = n.from ?? (text?.kind === "message" ? cleanName(text.m.contactName ?? formatAddress(text.m.address)) : cleanName(n.title));
  // The iPhone's notification doesn't say, and the same words came directly too: nobody can tell which it is.
  const either = !isOwnText(n) && messages.some((m) => m.groupId == null && m.direction === "in" && m.body.trim() === words);
  const group: InGroup = { id: c.groupId!, faces: g ? groupFaces(g) : [by], by: firstName(by), can: groups.can && g?.name != null && !either };
  return { group, name: groupTitle(g?.title ?? c.contact) };
}

/** Suggested replies are off unless the caller passes the settings (lib/smartReplies). */
const NO_REPLIES: Omit<ReplyOptions, "sender"> = { enabled: false, defaults: [] };

export function toastSpec(
  n: PhoneNotification,
  messages: SmsMessage[],
  contacts: Contact[],
  replyOptions: Omit<ReplyOptions, "sender"> = NO_REPLIES,
  groups: Groups = { list: [], can: false },
): ToastSpec {
  const conversation = isConversation(n);
  const ringing = n.category === "incomingCall";
  const reply = ringing ? { to: null, ambiguous: false } : replyTarget(n, messages, contacts);
  const code = codeIn(n)?.code ?? null;
  // A code is somebody's text before it's a group's.
  const inOne = ringing || code !== null ? null : writtenIn(n, messages, contacts, groups);
  return {
    id: n.id,
    title: [appLabel(n), inOne?.name ?? n.title].filter(Boolean).join(" · "),
    body: inOne ? n.message || n.subtitle : [n.subtitle, n.message].filter(Boolean).join("\n"),
    name: inOne?.name ?? cleanName(n.title),
    ...(inOne && { group: inOne.group }),
    replyTo: reply.to,
    open: inOne ? !inOne.group.can : reply.ambiguous,
    markRead: conversation && !ringing,
    code,
    callBack: n.category === "missedCall" && n.live && n.removedAt == null && n.flags.positiveAction,
    clear: canClear(n),
    appId: n.appId,
    // Only where a typed reply could go: no reply box (a group, a ringing call, an unknown
    // address) means no suggestions either. Short codes and code texts get none (smartReplies).
    replies: reply.to ? suggestReplies(n.message || n.subtitle, { ...replyOptions, sender: reply.to }) : [],
    // While the screen is shared, the backend shows only these (lib/sharePrivacy).
    app: appLabel(n),
    kind: toastKind(n),
  };
}
