// Made-up calls for the page in a plain browser (lib/devMock): ?call=recording and the names below. The buttons do what they do in Rust.

import { NO_CALLS, type AskedCall, type CallsNow, type LiveCall } from "./calls";
import { type CallSettings, type Installed, type Reached } from "./callSettings";

export function mockCall(over: Partial<LiveCall> = {}): LiveCall {
  return {
    uuid: "call-1",
    state: "talking",
    otherApp: null,
    outgoing: false,
    number: "+15550100142",
    name: "Dana Whitlock",
    inCrm: true,
    place: "Riverside Bar",
    person: true,
    connectedAt: Date.now(),
    here: true,
    muted: false,
    after: null,
    recording: false,
    asks: false,
    ending: false,
    armed: false,
    problem: null,
    levels: { me: 0, them: null, meSeconds: null, themSeconds: null },
    note: "",
    ...over,
  };
}

const stranger = { number: "+15550100177", name: null, inCrm: false, place: null, person: false };
const ago = (s: number) => Date.now() - s * 1000;
const over = (seconds: number, after: Partial<NonNullable<LiveCall["after"]>>): Partial<LiveCall> => ({
  state: "over",
  connectedAt: ago(seconds),
  after: { endedAt: Date.now(), talked: true, recorded: true, stopped: false, failed: false, saved: true, ...after },
});

const SCENES: Record<string, () => Partial<LiveCall>> = {
  recording: () => ({ recording: true, connectedAt: ago(252), note: "Wants the Friday slot, call back Tuesday" }),
  talking: () => ({ connectedAt: ago(42) }),
  off: () => ({ ...stranger, connectedAt: ago(95) }),
  hidden: () => ({ ...stranger, number: null, name: "No Caller ID", inCrm: null, connectedAt: ago(8) }),
  out: () => ({ outgoing: true, recording: true, connectedAt: null }),
  asks: () => ({ asks: true, connectedAt: ago(3) }),
  asksthere: () => ({ asks: true, here: false, connectedAt: ago(3) }),
  phone: () => ({ here: false, connectedAt: ago(8) }),
  starting: () => ({ here: false, armed: true, connectedAt: ago(3) }),
  stays: () => ({ here: false, problem: "phone", connectedAt: ago(8) }),
  muted: () => ({ recording: true, muted: true, connectedAt: ago(252) }),
  nosound: () => ({ problem: "sound", connectedAt: ago(8) }),
  disk: () => ({ problem: "disk", connectedAt: ago(8) }),
  lost: () => ({ state: "unknown", here: null, connectedAt: ago(252) }),
  dialing: () => ({ state: "dialing", outgoing: true, here: true, connectedAt: null }),
  dialthere: () => ({ state: "dialing", outgoing: true, here: false, connectedAt: null }),
  armed: () => ({ state: "dialing", outgoing: true, here: true, connectedAt: null, armed: true }),
  held: () => ({ state: "held", connectedAt: ago(95) }),
  noline: () => ({ here: null, connectedAt: ago(95) }),
  ringing: () => ({ state: "ringing", here: false, connectedAt: null }),
  ended: () => ({ ...over(767, { saved: null }) }),
  saved: () => ({ note: "x", ...over(767, {}) }),
  waiting: () => ({ ...over(767, { saved: false }) }),
  failed: () => ({ ...over(767, { recorded: false, failed: true, saved: null }) }),
  notewaits: () => ({ ...stranger, note: "Asked for a menu", ...over(185, { recorded: false, saved: false }) }),
  noted: () => ({ ...stranger, note: "Asked for a menu", ...over(185, { recorded: false }) }),
};

const CARDS: Record<string, AskedCall | undefined> = {
  card: { number: "+15550100142", name: "Dana Whitlock", place: "Riverside Bar", person: true, inCrm: true },
  newcard: { number: "+15550100177", name: null, place: null, person: false, inCrm: false },
};

const NAME = "Corner Desk";
const HOME = "http://127.0.0.1:8765";
/**
 * Settings › Calls. ?callset=new shows it before it's set up (&no and &installfails are how that can end,
 * &user is an account that isn't an administrator), ?callset=bare is a build without the helper, ?callset=old has a newer helper, headset, phonelink
 * and update are the troubles, closed is a CRM that isn't running. &alone: no CRM.
 */
function mockSettings(params: URLSearchParams, emit: (event: string, payload: unknown) => unknown) {
  const what = params.get("callset")?.split(",") ?? [];
  const is = (w: string) => what.includes(w);
  const s: CallSettings = {
    on: what.length > 0 && !is("new") && !is("off"),
    crm: what.length === 0 || is("new") || params.has("alone") ? null : { name: NAME, address: HOME, running: !is("closed"), waiting: Number(params.get("waiting") ?? 3) },
    helper: { shipped: !is("bare"), installed: what.length > 0 && !is("new") && !is("bare"), old: is("old"), admin: !params.has("user") },
    troubles: [
      ...(is("headset") ? [{ is: "headset" as const, name: params.has("noname") ? null : "Kestrel Buds" }] : []),
      ...(is("phonelink") ? [{ is: "phoneLink" as const }] : []),
      ...(is("update") ? [{ is: "windowsUpdate" as const }] : []),
    ],
  };
  const later = <T,>(ms: number, then: () => T) => new Promise<T>((done) => setTimeout(() => done(then()), ms));
  return (command: string, args: Record<string, unknown>): unknown => {
    switch (command) {
      case "calls_settings":
        return structuredClone(s);
      case "calls_set":
        if (args.change === "disconnect") s.crm = null;
        else Object.assign(s, args.change);
        return null;
      case "calls_connect_crm": {
        const url = URL.parse(String(args.address));
        if (url && !["127.0.0.1", "localhost", "[::1]"].includes(url.hostname)) return { is: "notLocal" } satisfies Reached;
        return later(1100, (): Reached => {
          if (url?.port !== "8765") return { is: url?.port === "3000" ? "notACrm" : "noAnswer" };
          s.crm = { name: NAME, address: HOME, running: true, waiting: 0 };
          return { is: "connected", name: NAME };
        });
      }
      case "calls_install":
        return later(1800, () => {
          if (params.has("no")) return { is: "declined", said: null } satisfies Installed;
          void emit("calls-installing", null);
          return later(1800, (): Installed => {
            if (params.has("installfails")) return { is: "failed", said: "the install service didn't answer (0x80073CF9)" };
            Object.assign(s.helper, { installed: true, old: false });
            return { is: "ok", said: null };
          });
        });
    }
    return undefined;
  };
}

/** With &nocrm there's no CRM and so no recording. With &nosound the sound can't come to this PC the first time. */
export function mockCalls(params: URLSearchParams, emit: (event: string, payload: unknown) => unknown) {
  const what = params.get("call") ?? "";
  const crm = !params.has("nocrm");
  let card: AskedCall | null = CARDS[what] ?? null;
  let calls = SCENES[what] ? [mockCall(SCENES[what]())] : [];
  let refuses = params.has("nosound");
  if (what === "two") calls = [mockCall({ connectedAt: ago(400) }), mockCall({ uuid: "call-2", ...stranger, connectedAt: ago(12) })];
  const on = card !== null || calls.length > 0 || params.has("callson");
  const status = (): CallsNow => (on ? { on, crm, line: "ready", canPlayHere: true, card, calls } : NO_CALLS);
  const tell = () => void emit("calls-now", status());
  const set = (to: Partial<LiveCall>) => {
    if (!crm) to = { ...to, recording: false, armed: false };
    calls = calls.map((c, i) => (i === calls.length - 1 ? { ...c, ...to } : c));
    tell();
    return null;
  };
  const saved = (ms: number) =>
    setTimeout(() => {
      const after = calls.at(-1)?.after;
      if (after) set({ after: { ...after, saved: true } });
    }, ms);
  /** The sound comes here first, if it isn't. */
  const record = () => {
    set({ asks: false, armed: true, problem: null });
    setTimeout(() => {
      const c = calls.at(-1);
      if (c?.state !== "talking" || !c.armed) return;
      const comes = c.here === true || !refuses;
      refuses = false;
      set({ armed: false, here: comes, recording: comes, problem: comes ? null : "phone" });
    }, 1200);
    return null;
  };
  if (!crm) {
    calls = calls.map((c) => ({ ...c, inCrm: null, place: null, person: false, recording: false, armed: false, problem: null }));
    if (card) card = { ...card, inCrm: null, place: null, person: false };
  }
  const settings = mockSettings(params, emit);
  /** The answer to one of the commands, or undefined when it isn't one of these. */
  return (command: string, args: Record<string, unknown>): unknown => {
    const c = calls.at(-1);
    switch (command) {
      case "calls_status":
        return status();
      case "calls_record":
        return record();
      case "calls_stop":
        return set({ asks: false, recording: false, armed: false });
      case "calls_here":
        return set({ here: args.on === true, recording: args.on === true && c?.recording === true });
      case "calls_mute":
        return set({ muted: args.on === true });
      case "calls_note":
        set({ note: String(args.text) });
        if (c?.after) saved(600);
        return null;
      case "calls_end": {
        const recorded = c?.recording === true;
        set({ state: "over", recording: false, armed: false, after: { endedAt: Date.now(), talked: c?.state !== "dialing", recorded, stopped: false, failed: c?.problem != null, saved: null } });
        if (recorded) saved(1500);
        return null;
      }
      case "calls_card":
        if (args.call && card) calls = [mockCall({ state: "dialing", outgoing: true, connectedAt: null, number: card.number, name: card.name, place: card.place, person: card.person })];
        card = null;
        tell();
        return null;
      case "calls_open_crm":
        return null;
    }
    return settings(command, args);
  };
}
