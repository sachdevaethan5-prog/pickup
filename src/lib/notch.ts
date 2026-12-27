// What the notch at the top of the window shows: what is happening right now, one thing at a time,
// the most urgent first. A ringing call comes before all of these and has its own card
// (IncomingCall). How the phone is doing (name, battery, music, switches) is the phone panel's.

import { percent } from "./tugboat";
import type { TugboatStatus } from "../types/protocol";

export type NotchShow = "unlock" | "code" | "drop" | "text" | "track" | "rest";

export function notchShow(now: { unlock: boolean; code: boolean; drop: boolean; text: boolean; track: boolean }): NotchShow {
  // Something waits for it, for half a minute at most.
  if (now.unlock) return "unlock";
  if (now.code) return "code";
  if (now.drop) return "drop";
  if (now.text) return "text";
  return now.track ? "track" : "rest";
}

/** How long a text or a new song stays in the notch before it goes back to rest. */
export const MOMENT_MS = 8000;

/** What Drop is moving, in words, with how far along it is when that's known. */
export function dropLine(
  s: Pick<TugboatStatus, "receiving" | "sending" | "incoming" | "phone">,
): { text: string; percent: number | null } | null {
  const arriving = s.receiving ? s.incoming.filter((f) => !f.done) : [];
  if (arriving.length) {
    const sum = (of: "received" | "size") => arriving.reduce((n, f) => n + f[of], 0);
    return {
      text: arriving.length === 1 ? arriving[0].name : `${arriving.length} files`,
      percent: percent(sum("received"), sum("size")),
    };
  }
  return s.sending ? { text: `Sending to your ${s.phone ?? "phone"}`, percent: null } : null;
}
