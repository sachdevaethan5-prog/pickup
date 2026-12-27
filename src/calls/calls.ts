// The iPhone's calls on this PC: who you're talking to, where the sound is and whether it's recorded.
// Everything is decided in Rust (src-tauri/src/calls); this passes on what it says and what you press.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { defineStore } from "pinia";
import { ref } from "vue";
import { formatAddress } from "../lib/format";

export interface LiveCall {
  uuid: string;
  /** "unknown": Bluetooth dropped, so nobody can say. */
  state: "ringing" | "dialing" | "talking" | "held" | "unknown" | "over";
  /** The app of a call that isn't the iPhone's own. */
  otherApp: string | null;
  outgoing: boolean;
  number: string | null;
  name: string | null;
  /** What the CRM said, once it answered. */
  inCrm: boolean | null;
  /** Someone in the CRM: their company, and whether it's a person. */
  place: string | null;
  person: boolean;
  /** Unix ms. Without the line it isn't known for a call out. */
  connectedAt: number | null;
  /** Where its sound is: this PC or the iPhone. `null` without the line. */
  here: boolean | null;
  muted: boolean;
  /** What became of it, once it's over. */
  after: {
    endedAt: number;
    /** Somebody was on it. */
    talked: boolean;
    recorded: boolean;
    /** Not up to the end of the call. */
    stopped: boolean;
    /** Record was pressed, and there's no recording. */
    failed: boolean;
    /** The CRM has it, or it waits because the CRM is closed. `null`: not tried yet. */
    saved: boolean | null;
  } | null;
  recording: boolean;
  /** "Record this call?" is up. It goes away by itself, and no answer is never a yes. */
  asks: boolean;
  /** End was pressed before the iPhone had the call: it's hung up as soon as it's there. */
  ending: boolean;
  /** Record was pressed, and it starts once they answer or the sound is here. */
  armed: boolean;
  /** It should be recording and isn't: the disk, no sound from the call, or the sound stays on the iPhone. */
  problem: "disk" | "sound" | "phone" | null;
  levels: { me: number; them: number | null; meSeconds: number | null; themSeconds: number | null };
  note: string;
}

/** A link from the CRM asks for this call. */
export interface AskedCall {
  number: string;
  name: string | null;
  place: string | null;
  person: boolean;
  inCrm: boolean | null;
}

export interface CallsNow {
  /** Calls on this PC is switched on. */
  on: boolean;
  /** There's a CRM. Without one there's nowhere for a recording to go, so nothing about it shows. */
  crm: boolean;
  line: "off" | "no_phone" | "connecting" | "ready" | "refused";
  /** A call's sound can come to this PC. */
  canPlayHere: boolean;
  card: AskedCall | null;
  calls: LiveCall[];
}
export const NO_CALLS: CallsNow = { on: false, crm: false, line: "off", canPlayHere: false, card: null, calls: [] };

export type CallPress = "record" | "stop" | "end" | "open_crm";

/** A call dialed here comes up open, if it comes up within this time. */
const DIALED_MS = 20_000;

/** A person's first name, when the CRM says it's a person. */
export const firstName = (c: Pick<LiveCall, "person" | "name">) => (c.person && c.name ? c.name.split(" ")[0] : null);

/** "Call Dana at Riverside Bar?" */
export function callQuestion(c: AskedCall): string {
  const who = firstName(c) ?? c.name ?? formatAddress(c.number);
  return `Call ${who}${c.place && c.place !== who ? ` at ${c.place}` : ""}?`;
}

/** The calls as Rust has them, and the way back. Each press answers with what went wrong, or null. */
export const useCallsStore = defineStore("calls", () => {
  const now = ref<CallsNow>(NO_CALLS);
  /** Until when a new call out counts as dialed here. */
  const dialedUntil = ref(0);
  let started = false;
  const ask = (command: string, args?: Record<string, unknown>) =>
    invoke(command, args).then(
      () => null,
      (e) => String(e),
    );

  return {
    now,
    async start() {
      if (started) return;
      started = true;
      await listen<CallsNow>("calls-now", (e) => (now.value = e.payload));
      now.value = await invoke<CallsNow>("calls_status").catch(() => NO_CALLS);
    },
    press: (what: CallPress, uuid: string) => ask(`calls_${what}`, { uuid }),
    here: (uuid: string, on: boolean) => ask("calls_here", { uuid, on }),
    mute: (uuid: string, on: boolean) => ask("calls_mute", { uuid, on }),
    note: (uuid: string, text: string) => ask("calls_note", { uuid, text }),
    /** Call on the card a link brought up, or away with it. */
    card(call: boolean) {
      if (call) dialed();
      return ask("calls_card", { call });
    },
    dialed,
    /** Whether this call out is one that was just dialed here. Once. */
    wasDialed() {
      const yes = Date.now() < dialedUntil.value;
      dialedUntil.value = 0;
      return yes;
    },
  };
  function dialed() {
    dialedUntil.value = Date.now() + DIALED_MS;
  }
});
