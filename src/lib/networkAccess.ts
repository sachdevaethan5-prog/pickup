// Drop and "Pair without a cable" need Windows to let the phone reach this PC. Pickup asks first
// with a card of its own (components/NetworkAccess.vue), and one press there brings up Windows'
// permission box once. That press lets devices on the same Wi-Fi reach Pickup, and marks the
// Wi-Fi as a home network ("Private") in Windows if it isn't. The words are here, so they're tested.

import { invoke } from "@tauri-apps/api/core";

export interface NetworkAccess {
  /** Something is still missing: the card shows. */
  needed: boolean;
  /** Windows already lets devices on a home network reach Pickup. */
  rule: boolean;
  /** Windows already has this network as a home network ("Private"). */
  private: boolean;
  /** The Wi-Fi's name, when Windows gives one. */
  network: string | null;
  /** This Windows account is an administrator. Otherwise one has to type a password. */
  admin: boolean;
}
export type AllowAnswer = "ok" | "declined" | "failed";
/** Where the card is. "ok" has no step: the card is gone and the feature goes on. */
export type AccessStep = "asking" | "waiting" | Exclude<AllowAnswer, "ok">;
/** What asks: Drop (any phone) or pairing the screen link (an iPhone). */
export type AccessFor = "drop" | "pair";

export const networkAccess = () => invoke<NetworkAccess>("network_access");
export const allowNetwork = () => invoke<AllowAnswer>("allow_network");

export interface AccessWords {
  title: string;
  body: string;
  /** What comes next, in smaller lines. */
  next: string[];
  button: string;
  /** Windows has its box up: the button waits. */
  waiting: boolean;
  /** Pickup couldn't do it: Windows' own settings are offered too. */
  settings: boolean;
}

/** Windows may not know who made Pickup yet. Said before its box says it. */
export const UNKNOWN_PUBLISHER = "Windows may call the publisher unknown for now. It's still Pickup.";

export function accessWords(access: NetworkAccess, step: AccessStep, what: AccessFor): AccessWords {
  const phone = what === "drop" ? "phone" : "iPhone";
  const plain = { waiting: false, settings: false };
  if (step === "waiting")
    return {
      ...plain,
      title: access.admin ? "Press Yes in Windows' box" : "Windows wants a password",
      body: `${access.admin ? "" : "Somebody who is an administrator on this PC types theirs. "}If you can't see the box, look for a flashing shield on the taskbar.`,
      next: [UNKNOWN_PUBLISHER],
      button: "Waiting for Windows…",
      waiting: true,
    };
  if (step === "declined")
    return {
      ...plain,
      title: "Nothing changed",
      body: `Windows' box was closed without a yes, so your ${phone} still can't reach this PC. Ask again whenever you like.`,
      next: [],
      button: "Ask again",
    };
  if (step === "failed")
    return {
      ...plain,
      title: "Windows couldn't do that",
      body: "Try again. If it keeps happening, set this Wi-Fi to Private in Windows settings yourself.",
      next: [],
      button: "Try again",
      settings: true,
    };
  const reach = "lets devices on this Wi-Fi reach Pickup";
  const home = "a home network (Private) in Windows";
  const does = access.rule ? `One press makes this Wi-Fi ${home}.` : access.private ? `One press ${reach}.` : `One press ${reach} and makes it ${home}.`;
  return {
    ...plain,
    title: `Let your ${phone} reach this PC`,
    body: what === "drop" ? "Drop moves files over your Wi-Fi, so your phone has to find this PC on it." : "Pairing goes over your Wi-Fi, so your iPhone has to find this PC on it.",
    next: [
      does,
      access.admin ? "Windows then asks once if Pickup may do that. Press Yes." : "Windows then asks for an administrator's password, because this account isn't one. Somebody who has it types it once.",
      UNKNOWN_PUBLISHER,
    ],
    button: "Allow on this Wi-Fi",
  };
}

/** What to show when the backend can't say (an older build): the pairing's own "public network". */
export const PUBLIC_NETWORK: NetworkAccess = { needed: true, rule: true, private: false, network: null, admin: true };
