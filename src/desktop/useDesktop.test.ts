import { effectScope, nextTick } from "vue";
import { createPinia, setActivePinia } from "pinia";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useCallsStore, type LiveCall } from "../calls/calls";
import { mockCall } from "../calls/mock";
import { SEND_ARM_MS } from "../lib/devtools";
import type { DesktopShown, DevToolsConfirm, PhoneNotification, PopupCard } from "../types/protocol";

vi.stubGlobal("window", globalThis);
vi.stubGlobal("document", { visibilityState: "visible", addEventListener: () => {}, removeEventListener: () => {} });
vi.stubGlobal("addEventListener", () => {});
vi.stubGlobal("removeEventListener", () => {});
vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {} });

const asked: [string, ...unknown[]][] = [];
const heard = new Map<string, (payload: never) => void>();
let showing: DesktopShown;
let refuses = false;
/** How long it takes until it hears of the calls. */
let late = 0;
vi.mock("vue", async (vue) => ({ ...(await vue<typeof import("vue")>()), onMounted: (f: () => void) => f() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: async () => (late && (await new Promise((r) => setTimeout(r, late))), useCallsStore().now) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: async () => () => {} }));
vi.mock("../lib/ipc", () => ({
  api: {
    desktopShowing: async () => showing,
    desktopDismiss: async () => void asked.push(["dismiss"]),
    desktopTyping: async (...args: unknown[]) => void asked.push(["typing", ...args]),
    desktopKeyboard: async (...args: unknown[]) => void asked.push(["keyboard", ...args]),
    desktopPress: async (...args: unknown[]) => {
      asked.push(["press", ...args]);
      if (refuses) throw "That isn't there any more.";
    },
    devtoolsConfirm: async (...args: unknown[]) => {
      asked.push(["ask", ...args]);
      if (refuses) throw "Pickup couldn't pass that on.";
    },
    performAction: async (...args: unknown[]) => {
      asked.push(["act", ...args]);
      if (refuses) throw "Your iPhone isn't connected.";
    },
  },
  on: async (event: string, f: (payload: never) => void) => (heard.set(event, f), () => {}),
  errorMessage: String,
}));

import { ARMED_MS, useDesktop } from "./useDesktop";

const RING = { id: 7, title: "Dana Miller", appId: "com.apple.mobilephone", appName: "Phone" } as PhoneNotification;
const NOTHING: DesktopShown = { call: true, ring: null, ask: null, cards: [], more: 0, hidden: false, light: false, accent: "#35efff" };
const text = (key: number) => ({ key, what: "message", title: "Dana Miller", reply: true, replies: ["Ok"] }) as unknown as PopupCard;
const TAP: DevToolsConfirm = { id: 5, kind: "phone", tool: "Some tool", sentence: 'Tap "Share".', text: null, steps: [], image: "", mark: null, expiresAt: 120_000 };
const TEXT: DevToolsConfirm = { id: 6, kind: "text", tool: "Some tool", toName: "Dana Miller", toAddress: "+15550100142", message: "On my way", expiresAt: 120_000 };
const ended = (talked: boolean) => ({ state: "over", after: { endedAt: 1, talked, recorded: talked, stopped: false, failed: false, saved: true } }) as const;

describe("the call window", () => {
  let scope = effectScope();
  let win: ReturnType<typeof useDesktop>;
  const wait = async (ms: number) => {
    await vi.advanceTimersByTimeAsync(ms);
    await nextTick();
  };
  const calls = async (...list: Partial<LiveCall>[]) => {
    useCallsStore().now = { on: true, crm: true, line: "ready", canPlayHere: true, card: null, calls: list.map(mockCall) };
    await nextTick();
  };
  const tell = async (w: DesktopShown) => {
    heard.get("desktop")!(w as never);
    await nextTick();
  };
  async function open(w: Partial<DesktopShown> = {}) {
    showing = { ...NOTHING, ...w };
    win = scope.run(useDesktop)!;
    await wait(0);
  }
  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    asked.length = 0;
    refuses = false;
    late = 0;
    scope = effectScope();
  });
  afterEach(() => {
    scope.stop();
    vi.useRealTimers();
  });

  it("answers what rings, but not with a click in its first moment", async () => {
    await open({ ring: RING });
    await calls({ state: "ringing", here: false, connectedAt: null });
    expect(win.shows.value).toBe("rings");
    await win.respond(true);
    expect(asked).toEqual([]);
    await wait(ARMED_MS);
    await win.respond(true);
    await win.respond(true);
    expect(asked).toEqual([["act", 7, true, false]]);
    // Between the ring and the call there's nothing to show, and it isn't through.
    await tell(NOTHING);
    await calls({ recording: true });
    expect(win.shows.value).toBe("call");
    expect(asked).toHaveLength(1);
  });

  it("says why when that didn't work, and can be pressed again", async () => {
    refuses = true;
    await open({ ring: RING });
    await wait(ARMED_MS);
    await win.respond(false);
    expect(win.problem.value).toBe("Your iPhone isn't connected.");
    expect(win.busy.value).toBeNull();
    refuses = false;
    await win.respond(false);
    await nextTick();
    expect(asked).toEqual([["act", 7, false, false], ["act", 7, false, false], ["dismiss"]]);
  });

  it("closes itself after the result, and at once when there's none", async () => {
    await calls({ recording: true });
    await open();
    await calls(ended(true));
    expect(win.shows.value).toBe("call");
    expect(asked).toEqual([]);
    await wait(8_100);
    expect(asked).toEqual([["dismiss"]]);
    asked.length = 0;
    await calls({ uuid: "call-2", state: "dialing" });
    await calls({ uuid: "call-2", ...ended(false) });
    expect(asked).toEqual([["dismiss"]]);
  });

  it("keeps what it showed until the window has left, and not a moment longer", async () => {
    await open({ ring: RING });
    await wait(ARMED_MS);
    await win.respond(false);
    await nextTick();
    expect(asked.at(-1)).toEqual(["dismiss"]);
    // As it was pressed, and it can't be pressed again.
    expect([win.shows.value, win.ring.value?.id, win.busy.value]).toEqual(["rings", 7, "decline"]);
    await win.respond(true);
    expect(asked).toHaveLength(2);
    heard.get("desktop-leaves")!(true as never);
    expect([win.shows.value, win.leaving.value]).toEqual(["rings", "up"]);
    await tell({ ...NOTHING, call: false });
    expect([win.shows.value, win.leaving.value]).toEqual([null, null]);

    // The same for what became of a call.
    await calls({ recording: true });
    await tell(NOTHING);
    await calls(ended(true));
    const look = win.look.value;
    await wait(8_100);
    expect([win.shows.value, win.look.value]).toEqual(["call", look]);
    // One that rings meanwhile is a new one, and nothing of the last is left on it.
    await tell({ ...NOTHING, ring: { ...RING, id: 8 } });
    expect([win.ring.value?.id, win.busy.value, win.leaving.value]).toEqual([8, null, null]);
    await tell({ ...NOTHING, call: false });
    expect(win.shows.value).toBeNull();
  });

  it("stays small until it's said what became of the call", async () => {
    await calls({ recording: true });
    await open();
    const after = ended(true).after;
    await calls({ state: "over", after: { ...after, saved: null } });
    await wait(1500);
    expect(win.call.view.value).toMatchObject({ open: false, phase: "ended" });
    await calls({ state: "over", after });
    await wait(7_500);
    expect(win.call.view.value?.phase).toBe("saved");
    expect(asked).toEqual([]);
    await wait(600);
    expect(asked).toEqual([["dismiss"]]);
  });

  it("shows a second call that rings over the one going on, and then that one again", async () => {
    await open({ ring: RING });
    await calls({ recording: true });
    expect(win.shows.value).toBe("rings");
    await wait(ARMED_MS);
    await win.respond(false);
    await nextTick();
    expect(win.shows.value).toBe("call");
    expect(asked).toEqual([["act", 7, false, false]]);
  });

  it("covers names until it knows nobody else is watching, and when sharing starts", async () => {
    showing = { ...NOTHING, ring: RING };
    win = scope.run(useDesktop)!;
    expect(win.hidden.value).toBe(true);
    await wait(0);
    expect(win.hidden.value).toBe(false);
    heard.get("screen-share")!({ active: true, reason: null } as never);
    expect(win.hidden.value).toBe(true);
  });

  it("leaves the call alone while Pickup's own window has it", async () => {
    await calls({ recording: true });
    await open({ call: false, cards: [text(1)] });
    expect(win.shows.value).toBeNull();
    expect(asked).toEqual([]);
    await tell({ ...NOTHING, cards: [text(1)] });
    expect(win.shows.value).toBe("call");
  });

  it("doesn't close a call it was opened for before it has heard of it", async () => {
    late = 50;
    await open();
    await tell(NOTHING);
    expect(asked).toEqual([]);
    await calls({ state: "dialing" });
    await wait(50);
    expect(win.shows.value).toBe("call");
    expect(asked).toEqual([]);
  });

  it("keeps a half-written reply through everything, and tells Rust only that there is one", async () => {
    await open({ cards: [text(1)] });
    win.write(1, "on");
    win.write(1, "on my way");
    expect(asked.filter(([a]) => a === "typing")).toEqual([["typing", 1, true]]);
    // A call rings, the screen is shared, a film covers everything.
    await tell({ ...NOTHING, ring: RING, cards: [{ ...text(1), reply: false }, text(2)], hidden: true });
    await tell({ ...NOTHING, cards: [] });
    await tell({ ...NOTHING, cards: [text(1)] });
    expect(win.drafts.get(1)).toBe("on my way");
    win.write(1, " ");
    expect(asked.at(-1)).toEqual(["typing", 1, false]);
  });

  it("sends a reply once, and has it back in the box if it didn't go", async () => {
    await open({ cards: [text(1)] });
    await win.keyboard(1);
    win.write(1, " on my way ");
    refuses = true;
    await Promise.all([win.send(1), win.send(1)]);
    expect(asked.filter(([a]) => a === "press")).toEqual([["press", 1, { press: "reply", text: "on my way" }]]);
    expect(win.drafts.get(1)).toBe("on my way");
    expect(win.wrong.value).toEqual({ key: 1, text: "That isn't there any more." });
    refuses = false;
    await win.send(1);
    expect(asked.at(-1)).toEqual(["keyboard", false]);
    expect(win.drafts.size).toBe(0);
    await win.send(1);
    expect(asked.filter(([a]) => a === "press")).toHaveLength(2);
  });

  it("closed with words in the box, they go along into the conversation", async () => {
    await open({ call: false, cards: [text(1)] });
    await wait(ARMED_MS);
    win.write(1, "I'll be");
    await win.press(1, { press: "dismiss" });
    expect(asked.at(-1)).toEqual(["press", 1, { press: "dismiss", text: "I'll be" }]);
    expect(win.drafts.size).toBe(0);
  });

  it("gives the keyboard back when the row it's in goes, or only its box, and not for another one", async () => {
    await open({ call: false, cards: [text(1), text(2)] });
    const keyboard = () => asked.filter(([a]) => a === "keyboard").map(([, on]) => on);
    await win.keyboard(1);
    await tell({ ...NOTHING, call: false, cards: [text(1), text(3)] });
    expect(keyboard()).toEqual([true]);
    await tell({ ...NOTHING, call: false, cards: [text(3)] });
    expect(keyboard()).toEqual([true, false]);
    await win.keyboard(3);
    await tell({ ...NOTHING, call: false, cards: [{ ...text(3), reply: false }], hidden: true });
    expect(keyboard()).toEqual([true, false, true, false]);
  });

  it("takes no click for what just moved under the mouse", async () => {
    await open({ call: false, cards: [text(1)] });
    await wait(ARMED_MS);
    await tell({ ...NOTHING, call: false, cards: [text(1), text(2)] });
    await win.press(1, { press: "suggested", index: 0 });
    expect(asked).toEqual([]);
    await wait(ARMED_MS);
    await win.press(1, { press: "suggested", index: 0 });
    expect(asked).toEqual([["press", 1, { press: "suggested", index: 0 }]]);
  });

  const answers = () => asked.filter(([a]) => a === "ask");

  it("takes no yes to a question before all of it has been there a moment, and its picture is drawn", async () => {
    await open({ call: false, ask: TAP });
    await wait(SEND_ARM_MS * 2);
    await win.answer(5, true);
    // The picture has come, and isn't on the screen yet.
    await tell({ ...NOTHING, call: false, ask: { ...TAP, image: "data:," } });
    await wait(SEND_ARM_MS * 2);
    await win.answer(5, true);
    win.drawn.value = "data:,";
    await wait(SEND_ARM_MS - 1);
    await win.answer(5, true);
    expect([answers(), win.sure.value]).toEqual([[], false]);
    await wait(1);
    await win.answer(5, true);
    expect(answers()).toEqual([["ask", 5, true]]);
  });

  it("starts that moment again when something above the question comes or goes", async () => {
    await open({ ask: TEXT });
    await wait(SEND_ARM_MS - 100);
    await tell({ ...NOTHING, ask: TEXT, ring: RING });
    await wait(100);
    expect(win.sure.value).toBe(false);
    await wait(SEND_ARM_MS);
    expect(win.sure.value).toBe(true);
    await tell({ ...NOTHING, ask: TEXT });
    expect(win.sure.value).toBe(false);
    await win.answer(6, true);
    expect(answers()).toEqual([]);
  });

  it("answers only the question the button was drawn for, once, and again if that didn't get through", async () => {
    await open({ call: false, ask: TEXT });
    await win.answer(6, false);
    expect(answers()).toEqual([]);
    await wait(SEND_ARM_MS);
    await win.answer(5, true);
    expect(answers()).toEqual([]);
    refuses = true;
    await win.answer(6, true);
    expect(win.refused.value).toBe("Pickup couldn't pass that on.");
    refuses = false;
    await Promise.all([win.answer(6, false), win.answer(6, true)]);
    expect(answers()).toEqual([["ask", 6, true], ["ask", 6, false]]);
    // Another one comes under the same buttons: the old ones can't answer it.
    await tell({ ...NOTHING, call: false, ask: { ...TEXT, id: 7 } });
    await wait(SEND_ARM_MS);
    await win.answer(6, true);
    expect(answers()).toHaveLength(2);
    expect(win.refused.value).toBe("");
  });

  it("gives nothing of a question to draw while the screen is shared, until it's uncovered there", async () => {
    await open({ call: false, ask: TEXT, hidden: true });
    expect([win.asking.value, win.ask.value]).toEqual([6, null]);
    win.uncover();
    expect(win.ask.value).toBeNull();
    await wait(SEND_ARM_MS * 2);
    await win.answer(6, true);
    expect(answers()).toEqual([]);
    win.uncover();
    await nextTick();
    expect(win.ask.value?.id).toBe(6);
    await wait(SEND_ARM_MS - 1);
    expect(win.sure.value).toBe(false);
    await wait(1);
    expect(win.sure.value).toBe(true);
    // The next one is covered again, and no can be said without seeing it.
    await tell({ ...NOTHING, call: false, ask: { ...TEXT, id: 7 }, hidden: true });
    expect(win.ask.value).toBeNull();
    await wait(ARMED_MS);
    await win.answer(7, false);
    expect(answers()).toEqual([["ask", 7, false]]);
  });
});
