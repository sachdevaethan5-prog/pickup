// A new text, from the events to the notch (newText) and the pop-up (show_toast), whichever
// way Pickup hears of it.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createPinia, setActivePinia } from "pinia";
import type { LiveCall } from "../calls/calls";
import type { PhoneNotification, SmsMessage, ToastSpec } from "../types/protocol";
import { threadKey } from "../lib/format";
import { TEXT_ID_BASE, TEXT_WAIT_MS, textAsNotification } from "../lib/textNotices";

const noop = () => undefined;
const page = { front: false, inTray: false };
vi.stubGlobal("document", {
  hidden: false,
  visibilityState: "visible",
  hasFocus: () => page.front,
  addEventListener: noop,
  removeEventListener: noop,
  documentElement: { style: { setProperty: noop }, classList: { toggle: noop, add: noop, remove: noop } },
});
vi.stubGlobal("window", {
  setTimeout: (fn: () => void, ms?: number) => setTimeout(fn, ms),
  clearTimeout: (id?: number) => clearTimeout(id),
  setInterval: (fn: () => void, ms?: number) => setInterval(fn, ms),
  clearInterval: (id?: number) => clearInterval(id),
  addEventListener: noop,
  removeEventListener: noop,
  matchMedia: () => ({ matches: false, addEventListener: noop, removeEventListener: noop }),
});

const handlers = new Map<string, (payload: unknown) => void>();
const called: Array<[string, unknown[]]> = [];
const DANA = { address: "+15550100199", name: "Dana Miller" };
/** One person, two numbers. */
const SAM = [{ address: "+15550100177", name: "Sam Ortiz" }, { address: "+15550100178", name: "Sam Ortiz" }];
let settings: Record<string, unknown> = {};
vi.mock("../lib/ipc", () => ({
  api: new Proxy(
    {},
    {
      get: (_t, name: string) => async (...args: unknown[]) => {
        called.push([name, args]);
        if (name === "getContacts") return [DANA, ...SAM];
        if (name === "getSettings") return settings;
        if (name.startsWith("list") || name === "getCalls") return [];
      },
    },
  ),
  on: async (event: string, fn: (payload: unknown) => void) => (handlers.set(event, fn), () => handlers.delete(event)),
  errorMessage: (e: unknown) => String(e),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: async () => "0.0.0" }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => ({ isVisible: async () => !page.inTray }) }));

const { useTugStore } = await import("./tug");
const { NO_CALLS, useCallsStore } = await import("../calls/calls");

let next = 1;
const text = (body: string, extra: Partial<SmsMessage> = {}): SmsMessage => ({
  id: next++, source: "iphone-map", direction: "in", address: DANA.address, contactName: DANA.name, body, sentAt: null,
  receivedAt: Date.now(), status: "received", msgType: "IM", gapBefore: false, unreadOnPhone: true, ...extra,
});
const note = (body: string): PhoneNotification => ({ ...textAsNotification(text(body), []), id: next++, live: true });
const emit = (event: string, payload: unknown) => handlers.get(event)!(payload);
const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const popups = () => called.filter(([n]) => n === "showToast").map(([, a]) => a[0] as ToastSpec);
async function start(front = false) {
  page.front = front;
  const tug = useTugStore();
  await tug.init();
  await wait(0);
  called.length = 0;
  return tug;
}

describe("a new text", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 9, 5, 15, 0, 0));
    setActivePinia(createPinia());
    handlers.clear();
    settings = {};
  });
  afterEach(() => {
    useTugStore().dispose();
    vi.useRealTimers();
  });

  it("without a notification: the notch, and a pop-up with a reply box and Mark read", async () => {
    const tug = await start();
    const m = text("are you coming?");
    emit("message", m);
    expect(tug.newText).toBeNull();
    await wait(TEXT_WAIT_MS);
    expect(tug.newText).toMatchObject({ title: "Dana Miller", message: "are you coming?" });
    expect(popups()).toMatchObject([{ id: TEXT_ID_BASE + m.id, name: "Dana Miller", replyTo: DANA.address, markRead: true, clear: false, kind: "message" }]);
  });

  it("from someone with two numbers: the reply box answers the one that texted", async () => {
    await start();
    for (const { address, name } of SAM) {
      called.length = 0;
      emit("message", text("you around?", { address, contactName: name }));
      await wait(TEXT_WAIT_MS);
      expect(popups()).toMatchObject([{ name, replyTo: address, open: false }]);
    }
  });

  it("with Pickup in front: the notch only", async () => {
    const tug = await start(true);
    emit("message", text("are you coming?"));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.message).toBe("are you coming?");
    expect(popups()).toEqual([]);
  });

  // The page of a window that was never shown says it's visible and has the keyboard.
  it("started into the tray it isn't in front, whatever the page says", async () => {
    page.inTray = true;
    const tug = await start(true);
    page.inTray = false;
    expect(tug.windowFocused).toBe(false);
    emit("message", text("are you coming?"));
    await wait(TEXT_WAIT_MS);
    expect(popups()).toHaveLength(1);
  });

  it("is told once when the notification comes first, just after, or much later", async () => {
    const tug = await start();
    const first = note("one");
    emit("notification", first);
    emit("message", text("one"));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.id).toBe(first.id);
    emit("message", text("two"));
    await wait(1000);
    const second = note("two");
    emit("notification", second);
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.id).toBe(second.id);
    const third = text("three");
    emit("message", third);
    await wait(60_000);
    emit("notification", note("three"));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.id).toBe(TEXT_ID_BASE + third.id);
    expect(popups().map((p) => p.body)).toEqual(["one", "two", "three"]);
  });

  it("isn't history that was caught up", async () => {
    const tug = await start();
    emit("message", text("from this morning", { sentAt: "2026-10-05T09:00:00" }));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText).toBeNull();
    expect(popups()).toEqual([]);
  });

  it("several in a row: the newest in the notch, and no flood of pop-ups", async () => {
    const tug = await start();
    for (const body of ["a", "b", "c", "d", "e"]) emit("message", text(body));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.message).toBe("e");
    expect(popups()).toHaveLength(3);
    await wait(11_000);
    expect(popups()[3]?.body).toBe("2 more notifications");
  });

  it("one that waited doesn't take the notch from a newer one", async () => {
    const tug = await start();
    emit("message", text("older"));
    await wait(1000);
    emit("notification", note("newer"));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.message).toBe("newer");
  });

  it("knows the conversation that's open in front, also when Messages opened it by itself", async () => {
    const tug = await start();
    emit("message", text("here"));
    await wait(TEXT_WAIT_MS);
    const key = threadKey(tug.newText!);
    tug.view = "messages";
    expect(tug.threadInFront(key)).toBe(false);
    tug.shownThread = key; // what MessageThreads reports, with nothing chosen
    expect(tug.selectedThread).toBeNull();
    expect(tug.threadInFront(key)).toBe(true);
    tug.view = "calls";
    expect(tug.threadInFront(key)).toBe(false);
  });

  it("do not disturb, unknown senders and one read on the phone get no pop-up", async () => {
    const tug = await start();
    emit("message", text("read there", { unreadOnPhone: false }));
    await wait(TEXT_WAIT_MS);
    expect(tug.newText?.message).toBe("read there");
    tug.settings.filterUnknown = true;
    emit("message", text("who dis", { address: "+15550100111", contactName: null }));
    await wait(TEXT_WAIT_MS);
    tug.settings.doNotDisturb = true;
    emit("message", text("quiet"));
    await wait(TEXT_WAIT_MS);
    expect(popups()).toEqual([]);
  });

  it("counts as unread without a notification, until it's read on the phone or opened here", async () => {
    const tug = await start();
    const unread = () => called.filter(([n]) => n === "setUnread").at(-1)?.[1][0];
    const m = text("one", { receivedAt: Date.now() + 1 });
    emit("message", m);
    emit("message", text("two", { receivedAt: Date.now() + 2 }));
    emit("message", text("mine", { direction: "out", receivedAt: Date.now() + 3 }));
    await wait(0);
    expect(unread()).toBe(2);
    emit("messages-read", [m.id, 999]);
    await wait(0);
    expect(unread()).toBe(1);
    // Its notification comes after all: still one text.
    emit("notification", { ...note("two"), title: DANA.name, receivedAt: Date.now() + 2 });
    await wait(0);
    expect(unread()).toBe(1);
    await wait(10);
    tug.markSeen(threadKey(tug.newText ?? note("two")));
    await wait(0);
    expect(unread()).toBe(0);
  });

  it("the tray opens the newest unread one, and leaves out unknown senders", async () => {
    const tug = await start();
    tug.settings.filterUnknown = true;
    emit("open-latest-conversation", null);
    expect(tug.selectedThread).toBeNull();
    emit("message", text("hi", { receivedAt: Date.now() + 1 }));
    emit("message", text("win a prize", { address: "+15550100111", contactName: null, receivedAt: Date.now() + 2 }));
    await wait(0);
    expect(tug.unreadTexts).toBe(1);
    emit("open-latest-conversation", null);
    expect(tug.selectedThread).toBe(threadKey({ appId: "com.apple.MobileSMS", title: DANA.name }));
  });

  it("a code text still gets its own pop-up at once, and only that", async () => {
    const tug = await start();
    emit("message", text("Your verification code is 482913", { address: "24273", contactName: null }));
    await wait(0);
    expect(popups()).toMatchObject([{ body: expect.stringContaining("482913"), markRead: false, replyTo: null }]);
    await wait(TEXT_WAIT_MS);
    expect(tug.newText).toBeNull();
    expect(popups()).toHaveLength(1);
  });

  it("the pop-up's presses work without a notification: open, mark read, reply", async () => {
    const tug = await start();
    const m = text("are you coming?");
    emit("message", m);
    await wait(TEXT_WAIT_MS);
    const id = popups()[0].id;
    emit("toast-pressed", { kind: "open", id, message: null });
    expect(tug.view).toBe("messages");
    expect(tug.selectedThread).toContain("dana miller");
    called.length = 0;
    emit("toast-pressed", { kind: "read", id, message: null });
    expect(called.filter(([n]) => n === "markRead")).toEqual([["markRead", [[m.id]]]]);
    called.length = 0;
    emit("toast-pressed", { kind: "replied", id, message: { ...text("yes"), direction: "out", status: "accepted" } });
    expect(called.filter(([n]) => n === "markRead")).toHaveLength(1);
  });

  it("a reply begun in the pop-up waits in the conversation, after what was begun there", async () => {
    const tug = await start();
    emit("message", text("are you coming?"));
    await wait(TEXT_WAIT_MS);
    const { id } = popups()[0];
    emit("toast-pressed", { kind: "draft", id, message: null, text: "I'll be" });
    const key = threadKey({ appId: "com.apple.MobileSMS", title: DANA.name });
    expect(tug.drafts.get(key)).toBe("I'll be");
    emit("toast-pressed", { kind: "draft", id, message: null, text: "late" });
    expect(tug.drafts.get(key)).toBe("I'll be\nlate");
  });
});

// A call that didn't ring here (you called, or it was picked up before Pickup heard of it).
describe("the call window", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    setActivePinia(createPinia());
    handlers.clear();
    settings = {};
  });
  afterEach(() => {
    useTugStore().dispose();
    vi.useRealTimers();
  });
  const asked = () => called.filter(([n]) => n === "desktopAsk").length;
  async function now(...calls: Array<Partial<LiveCall>>) {
    useCallsStore().now = { ...NO_CALLS, on: true, calls: calls.map((c) => ({ uuid: "a", state: "talking", otherApp: null, number: DANA.address, name: null, ...c }) as LiveCall) };
    await wait(0);
  }

  // The connection dropped while it rang, and the phone repeats what's on it.
  it("a call that still rings when the iPhone is back comes up again, other old ones don't", async () => {
    await start();
    const old = (category: string) => ({ ...note("x"), category, flags: { ...note("x").flags, preExisting: true } });
    emit("notification", old("missedCall"));
    emit("notification", { ...old("incomingCall"), live: false });
    await wait(0);
    expect(popups()).toHaveLength(0);
    emit("notification", old("incomingCall"));
    await wait(0);
    expect(popups().map((p) => p.kind)).toEqual(["call"]);
  });

  it("is asked for once a call, not while it rings, after it, or for another app's", async () => {
    await start();
    await now({ state: "ringing" });
    await now({ otherApp: "FaceTime" });
    await now({ state: "over" });
    expect(asked()).toBe(0);
    await now({ uuid: "b", state: "dialing" });
    await now({ uuid: "b" });
    expect(asked()).toBe(1);
    await now({ uuid: "b" }, { uuid: "c", state: "dialing" });
    expect(asked()).toBe(2);
  });

  it("goes by the pop-ups' rule: through Do not disturb, not with calls held or pop-ups off", async () => {
    settings = { "ui.doNotDisturb": "true" };
    const tug = await start();
    await now({});
    expect(asked()).toBe(1);
    tug.settings.muteCalls = true;
    await now({ uuid: "b" });
    expect(asked()).toBe(1);
    tug.settings.muteCalls = false;
    tug.settings.toasts = false;
    await now({ uuid: "c" });
    expect(asked()).toBe(1);
  });
});
