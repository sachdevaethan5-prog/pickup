import { createPinia, setActivePinia } from "pinia";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { addressError, callsValue, helperCard, troubleWords, waitingWords, type CallSettings } from "./callSettings";

const asked: [string, Record<string, unknown> | undefined][] = [];
const answers: Record<string, () => unknown> = {};
let installing = () => {};
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (command: string, args?: Record<string, unknown>) => {
    asked.push([command, args]);
    return answers[command]?.() ?? null;
  },
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, f: () => void) => {
    installing = f;
    return () => (installing = () => {});
  },
}));
const notify = vi.fn();
vi.mock("../stores/tug", () => ({ useTugStore: () => ({ notify }) }));

import { useCallSettingsStore } from "./useCallSettings";

const NEW: CallSettings = {
  on: false,
  crm: null,
  helper: { shipped: true, installed: false, old: false, admin: true },
  troubles: [],
};
const ON: CallSettings = { ...NEW, on: true, helper: { ...NEW.helper, installed: true } };

describe("the words", () => {
  it("say On only when a call can come here", () => {
    expect([null, NEW, { ...NEW, on: true }, ON, { ...ON, troubles: [{ is: "phoneLink" as const }] }].map(callsValue)).toEqual(["", "Off", "Off", "On", "Needs a look"]);
  });

  it("leave out a headset's name that isn't known", () => {
    expect(troubleWords({ is: "headset", name: "Kestrel Buds" }).body[0]).toMatch(/^That's Kestrel Buds\. While/);
    expect(troubleWords({ is: "headset", name: null }).body[0]).toMatch(/^While it's connected/);
    // Unlinking the phone in Phone Link isn't known to be enough.
    expect(troubleWords({ is: "phoneLink" }).body[0]).not.toMatch(/unlink/i);
  });

  it("count the waiting calls, and carry what Windows said", () => {
    expect([3, 1, 0].map((n) => waitingWords(n).split(".")[0])).toEqual(["3 calls are waiting safely on this PC", "1 call is waiting safely on this PC", "Nothing is waiting"]);
    expect(helperCard("failed", true, "no (0x80073CF9)").lines).toEqual(["Windows said: no (0x80073CF9)."]);
    expect(helperCard("failed", true, null).lines).toEqual([]);
    expect(helperCard("waiting", false, null).title).toBe("Windows wants a password");
  });
});

describe("setting it up", () => {
  let calls: ReturnType<typeof useCallSettingsStore>;
  let now: CallSettings;
  const sent = (command: string) => asked.filter(([c]) => c === command).map(([, args]) => args);
  beforeEach(async () => {
    setActivePinia(createPinia());
    asked.length = 0;
    notify.mockClear();
    for (const k of Object.keys(answers)) delete answers[k];
    now = NEW;
    answers.calls_settings = () => now;
    calls = useCallSettingsStore();
    await calls.load();
  });

  it("follows Windows from the question to installed, then switches calls on", async () => {
    const steps: unknown[] = [];
    answers.calls_install = () => {
      steps.push(calls.step);
      installing();
      steps.push(calls.step);
      now = ON;
      return { is: "ok", said: null };
    };
    await calls.install();
    expect(steps).toEqual(["waiting", "installing"]);
    expect(sent("calls_set")).toEqual([{ change: { on: true } }]);
    expect([calls.step, calls.on]).toEqual([null, true]);
  });

  it("switches nothing on after a No or a failure", async () => {
    for (const is of ["declined", "failed"]) {
      answers.calls_install = () => ({ is, said: null });
      await calls.install();
      expect(calls.step).toBe(is);
    }
    answers.calls_install = () => Promise.reject("Finish your call first.");
    await calls.install();
    expect(calls.step).toBe("card");
    expect(notify).toHaveBeenCalledWith("error", "Finish your call first.");
    expect(sent("calls_set")).toEqual([]);
  });

  it("an update leaves the switch alone", async () => {
    answers.calls_install = () => ({ is: "ok", said: null });
    await calls.update();
    expect(sent("calls_set")).toEqual([]);
  });

  it("connects a CRM or says what was wrong, and keeps the address after Disconnect", async () => {
    calls.address = " http://192.0.2.40:8765 ";
    answers.calls_connect_crm = () => ({ is: "notLocal" });
    await calls.connect();
    expect(sent("calls_connect_crm")).toEqual([{ address: "http://192.0.2.40:8765" }]);
    expect(calls.wrong).toBe(addressError({ is: "notLocal" }));
    now = { ...ON, crm: { name: "Corner Desk", address: "http://127.0.0.1:8765", running: true, waiting: 0 } };
    answers.calls_connect_crm = () => ({ is: "connected", name: "Corner Desk" });
    await calls.connect();
    expect([calls.wrong, calls.shown?.crm?.name]).toEqual([null, "Corner Desk"]);
    await calls.disconnect();
    expect(sent("calls_set")).toEqual([{ change: "disconnect" }]);
    expect(calls.address).toBe("http://127.0.0.1:8765");
  });
});
