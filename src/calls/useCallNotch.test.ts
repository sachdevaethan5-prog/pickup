import { effectScope, nextTick, ref } from "vue";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NO_CALLS, useCallsStore, type CallsNow, type LiveCall } from "./calls";
import { mockCall } from "./mock";

vi.stubGlobal("window", globalThis);
vi.stubGlobal("document", { visibilityState: "visible", addEventListener: () => {}, removeEventListener: () => {} });

const asked: [string, Record<string, unknown> | undefined][] = [];
let tell: (calls: LiveCall[]) => void = () => {};
const on: Omit<CallsNow, "calls"> = { on: true, crm: true, line: "ready", canPlayHere: true, card: null };
vi.mock("vue", async (vue) => ({ ...(await vue<typeof import("vue")>()), onMounted: (f: () => void) => f() }));
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (command: string, args?: Record<string, unknown>) => {
    asked.push([command, args]);
    return command === "calls_status" ? NO_CALLS : null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, f: (e: { payload: CallsNow }) => void) => {
    tell = (calls) => f({ payload: { ...on, calls } });
    return () => {};
  },
}));
const notify = vi.fn();
const app = { notify, previewsHidden: false, contactPhoto: () => null };
const saved = new Map<string, string>();
vi.stubGlobal("localStorage", { getItem: (k: string) => saved.get(k) ?? null, setItem: (k: string, v: string) => saved.set(k, v) });
const windows: ((e: { key: string; newValue: string }) => void)[] = [];
vi.stubGlobal("addEventListener", (_: string, f: (typeof windows)[number]) => windows.push(f));
vi.stubGlobal("removeEventListener", () => {});

import { useCallNotch } from "./useCallNotch";

const QUIET = { unlock: false, code: false, drop: false, text: false, track: false };
const stranger = { number: "+15550100177", name: null, inCrm: false, place: null, person: false };
const presses = () => asked.map(([c]) => c).filter((c) => c !== "calls_status");

describe("a call in the notch", () => {
  let scope = effectScope();
  const now = ref({ ...QUIET });
  const code = ref<string | null>(null);
  let call: ReturnType<typeof useCallNotch>;
  const set = async (over: Partial<LiveCall>) => {
    tell([mockCall(over)]);
    await nextTick();
  };
  const wait = async (ms: number) => {
    await vi.advanceTimersByTimeAsync(ms);
    await nextTick();
  };

  beforeEach(async () => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    asked.length = 0;
    saved.clear();
    windows.length = 0;
    notify.mockClear();
    now.value = { ...QUIET };
    code.value = null;
    scope = effectScope();
    void useCallsStore().start();
    call = scope.run(() => useCallNotch(() => now.value, () => code.value, app))!;
    await wait(0);
  });
  afterEach(() => {
    scope.stop();
    vi.useRealTimers();
  });

  it("isn't there without a call", () => {
    expect(call.decide()).toBe("rest");
  });

  it("says for 20 seconds why it isn't recording, and again after Try again", async () => {
    await set({ here: false, problem: "phone" });
    await wait(19_900);
    expect(call.view.value?.strip?.question).toBe(true);
    await wait(200);
    expect(call.view.value?.strip).toMatchObject({ question: false, buttons: ["again"] });
    expect(presses()).toEqual([]);
    await wait(600);
    call.strike("again");
    expect(presses()).toEqual(["calls_record"]);
    expect(call.view.value?.strip?.question).toBe(true);
  });

  it("asks to record until it's answered, and Not now records nothing", async () => {
    await set({ asks: true });
    await wait(25_000);
    expect(call.view.value?.strip?.question).toBe(true);
    expect(presses()).toEqual([]);
    call.strike("no");
    expect(presses()).toEqual(["calls_stop"]);
    await set({ asks: true });
    call.strike("record");
    expect(presses()).toEqual(["calls_stop", "calls_record"]);
    // Trouble after it is still said for its 20 seconds.
    await set({ here: false, problem: "phone" });
    expect(call.view.value?.strip?.question).toBe(true);
  });

  it("goes by what was done in the other window", async () => {
    await set({ problem: "sound" });
    await wait(20_100);
    call.open(true);
    const other = scope.run(() => useCallNotch(() => now.value, () => code.value, app))!;
    expect(other.view.value).toMatchObject({ open: true, strip: { question: false } });
    // And the other way, while both are there.
    other.open(false);
    for (const w of windows) w({ key: "tug.calls", newValue: saved.get("tug.calls")! });
    expect(call.view.value).toMatchObject({ open: false, strip: { question: false } });
  });

  it("lets go of a call the other window has, and counts nothing down meanwhile", async () => {
    const there = ref(false);
    const mine = scope.run(() => useCallNotch(() => now.value, () => code.value, app, () => there.value))!;
    call = mine;
    await set({});
    expect(mine.decide()).toBe("call");
    there.value = true;
    now.value = { ...QUIET, code: true };
    expect(mine.decide()).toBe("code");
    there.value = false;
    now.value = { ...QUIET };
    expect(mine.decide()).toBe("call");
  });

  it("ignores a second click for half a second after the strip changed", async () => {
    await set({ recording: true });
    await wait(600);
    call.strike("stop");
    await set({ recording: false });
    call.strike("record");
    expect(presses()).toEqual(["calls_stop"]);
    await wait(400);
    call.strike("record");
    expect(presses()).toHaveLength(1);
    await wait(200);
    call.strike("record");
    expect(presses()).toEqual(["calls_stop", "calls_record"]);
  });

  it("stays small or open the way you left it, through the end of the call", async () => {
    await set({ recording: true });
    expect(call.view.value?.open).toBe(false);
    call.open(true);
    await set({ recording: false });
    expect(call.view.value?.open).toBe(true);
    await set({ state: "over", after: { endedAt: 1, talked: true, recorded: true, stopped: true, failed: false, saved: true } });
    expect(call.view.value).toMatchObject({ open: true, phase: "saved" });
  });

  it("opens a call you just dialed here, and no other", async () => {
    await set({ state: "dialing", outgoing: true });
    expect(call.view.value?.open).toBe(false);
    useCallsStore().dialed();
    tell([mockCall({ uuid: "call-2", state: "dialing", outgoing: true })]);
    expect(call.view.value?.open).toBe(true);
    tell([mockCall({ uuid: "call-3", state: "dialing", outgoing: true })]);
    expect(call.view.value?.open).toBe(false);
  });

  it("moves a call and mutes it, and says so when that didn't work", async () => {
    await set({ here: true });
    call.here(true);
    expect(presses()).toEqual([]);
    call.mute();
    call.here(false);
    expect(asked.slice(-2)).toEqual([
      ["calls_mute", { uuid: "call-1", on: true }],
      ["calls_here", { uuid: "call-1", on: false }],
    ]);
  });

  it("sends the note while you type and what is left of it when the call ends", async () => {
    await set({ recording: true });
    call.type("Friday");
    call.type("Friday slot");
    await wait(500);
    expect(asked.at(-1)).toEqual(["calls_note", { uuid: "call-1", text: "Friday slot" }]);
    call.type("Friday slot, 6 people");
    await set({ state: "over", after: { endedAt: 1, talked: true, recorded: true, stopped: false, failed: false, saved: null } });
    expect(asked.at(-1)).toEqual(["calls_note", { uuid: "call-1", text: "Friday slot, 6 people" }]);
    expect(presses()).toHaveLength(2);
  });

  const gone = (over: Partial<NonNullable<LiveCall["after"]>> = {}) => ({ state: "over", after: { endedAt: 1, talked: true, recorded: true, stopped: false, failed: false, saved: true, ...over } }) as const;

  it("keeps the result 8 seconds, and longer while it's pointed at or typed in", async () => {
    await set(gone());
    await wait(7_000);
    call.point(true);
    await wait(60_000);
    expect(call.decide()).toBe("call");
    call.point(false);
    call.typing(true);
    await wait(60_000);
    expect(call.decide()).toBe("call");
    call.typing(false);
    await wait(8_100);
    expect(call.decide()).toBe("rest");
  });

  it("comes back small to say Saved once a closed CRM has it", async () => {
    await set(gone({ saved: false }));
    call.open(true);
    await wait(8_100);
    expect(call.decide()).toBe("rest");
    await set(gone());
    expect(call.decide()).toBe("call");
    expect(call.view.value).toMatchObject({ open: false, phase: "saved" });
  });

  it("says nothing after a call without a recording", async () => {
    await set({ recording: false });
    await set({ ...stranger, ...gone({ recorded: false, saved: null }) });
    expect(call.decide()).toBe("rest");
    expect(presses()).toEqual([]);
  });

  it("gives a code 30 seconds, then the call is back, and what it has to say waits its full time after that", async () => {
    await set({ problem: "sound" });
    await wait(15_000);
    now.value = { ...QUIET, code: true };
    code.value = "code-1";
    await nextTick();
    expect(call.decide()).toBe("code");
    await wait(29_000);
    expect(call.decide()).toBe("code");
    await wait(1_100);
    expect(call.decide()).toBe("call");
    await wait(19_000);
    expect(call.view.value?.strip?.question).toBe(true);
    await wait(1_100);
    expect(call.view.value?.strip?.question).toBeFalsy();
    // Another code counts as new.
    code.value = "code-2";
    await nextTick();
    expect(call.decide()).toBe("code");
  });
});
