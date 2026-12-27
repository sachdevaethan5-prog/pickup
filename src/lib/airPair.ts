// "Pair without a cable": the page's side of phone_link/air_pair.rs. It goes on for as long as its
// panel is open.
import type { AirPairing } from "../types/protocol";
import { api, errorMessage, on } from "./ipc";

/** Start, and show each step. Returns what ends it. */
export function airPair(show: (s: AirPairing) => void): () => void {
  let over = false;
  let unlisten: (() => void) | undefined;
  const tell = (s: AirPairing) => {
    if (!over) show(s);
  };
  // Listening first: its first word comes right after the start.
  on("air-pair", tell)
    .then((off) => {
      if (over) return off();
      unlisten = off;
      return api.airPairStart();
    })
    .catch((e) => tell({ state: "stopped", why: errorMessage(e) }));
  return () => {
    over = true;
    unlisten?.();
    void api.airPairStop().catch(() => undefined);
  };
}

/** As the iPhone groups it, easier to read across. */
export const spaced = (code: string) => `${code.slice(0, 3)} ${code.slice(3)}`;

/** What to do after a wrong code. The third one ends it (WRONG_CODES in air_pair.rs). */
export function wrongCode(wrong: number, pc: string): string {
  if (!wrong) return "";
  if (wrong === 1) return `That was the wrong code. Tap ${pc} again to get a new one.`;
  return `Wrong again. Tap ${pc} for a new code. This is the last try.`;
}
