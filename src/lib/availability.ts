// What the Messages reply box and the Calls page say when texts or recent calls aren't available.
// Derived from the switches (lib/phoneSwitches), so they agree with the switches card and the
// health rows, and can't say "Connecting…" forever while Settings says texts aren't set up.

import type { DeviceStatus, UiSettings } from "../types/protocol";
import { connectionSentence } from "./connectionStatus";
import { phoneSwitches, type SwitchContext } from "./phoneSwitches";

/** Texts dropped after working with this phone; tug is getting them back. */
export const TEXTS_RECONNECTING = "Reconnecting to your texts…";
/** The same, after several failed attempts: honest rather than "Reconnecting…" forever. */
export const TEXTS_UNREACHABLE = "Can't reach your texts right now. Pickup keeps trying.";

/** Settings › iPhone › "Notifications and codes only" is on. */
export const TEXTS_OFF = "This PC only gets notifications and codes. You can change that in Settings › iPhone.";

/** Calling goes over the other PC too. */
export const CALLS_OFF = "Calling is off while this PC only gets notifications and codes.";

/** Whether Pickup can place calls here: the check passed, and this PC isn't the one that leaves them to another. */
export function dialable(s: Pick<UiSettings, "dialing" | "notificationsOnly">): boolean {
  return s.dialing && !s.notificationsOnly;
}

/** What to say while texts that worked are down: reconnecting, or after a while, unreachable. */
export function textsDownNote(s: Pick<DeviceStatus, "textsUnreachable">): string {
  return s.textsUnreachable ? TEXTS_UNREACHABLE : TEXTS_RECONNECTING;
}

/** The phone's own reasons come mid-sentence ("the iPhone refused…"). */
export const capitalise = (text: string): string => text.charAt(0).toUpperCase() + text.slice(1);

/** Why a reply can't be sent from tug right now, or null when it can. */
export function replyUnavailable(s: DeviceStatus, ctx?: SwitchContext): string | null {
  if (s.textsOff) return TEXTS_OFF;
  if (s.services.messages) return null;
  // The phone's own reason, already plain English (e.g. "turn on Show Notifications").
  if (s.messagesError) return capitalise(s.messagesError);
  // The phone forgot this PC: the same words as the phone panel, whose button is the way on.
  if (s.pairingStale) return connectionSentence(s);
  if (!s.device) return "Set up your iPhone in Settings › iPhone to reply from here.";
  if (s.textsPairing === "missing") return "Replying from Pickup needs texts set up on this PC. See Settings › iPhone.";
  if (s.textsPairing === "broken") return "Texts stopped connecting. Settings › iPhone says how to fix it.";
  // Texts worked with this phone and dropped while it's still connected (the iPhone closes
  // message access now and then): a reconnect, not a setup problem.
  if (s.textsWereConnected && s.connection === "connected") return textsDownNote(s);
  const texts = phoneSwitches(s, ctx).find((x) => x.key === "messages")!;
  if (texts.state === "checking") return "Connecting to your iPhone's messages…";
  if (s.connection !== "connected") return "You can reply once your iPhone reconnects.";
  return "Your iPhone hasn't opened message access yet. Pickup keeps trying.";
}

/** What the empty Calls page says. */
export function callsEmptyHint(s: DeviceStatus, ctx?: SwitchContext): string {
  if (s.textsOff) return TEXTS_OFF;
  if (s.contactsError) return capitalise(s.contactsError);
  if (!s.device) return "Recent calls appear once your iPhone is set up.";
  const contacts = phoneSwitches(s, ctx).find((x) => x.key === "contacts")!;
  switch (contacts.state) {
    case "on":
      return "No recent calls here. New ones show up by themselves.";
    case "off":
      return "Recent calls come with Sync Contacts. Turn it on in your iPhone's Settings › Bluetooth › ⓘ next to this PC.";
    case "checking":
      return "Checking Sync Contacts on your iPhone…";
    default:
      return s.services.messages
        ? "Recent calls appear once your iPhone shares them. Pickup keeps checking."
        : "Recent calls come over the same link as your texts. They'll appear once it's connected.";
  }
}
