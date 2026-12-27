import { beforeEach, describe, expect, it, vi } from "vitest";
import { createPinia, setActivePinia } from "pinia";
import { TUGBOAT_OFF } from "../lib/tugboat";
import type { TugboatStatus } from "../types/protocol";

// One backend stand-in for both suites: the ordering tests (#132) hold reads and answers until
// they release them; the open/close race tests (#134) control when Stop answers.
const handlers = new Map<string, (payload: unknown) => void>();
const held: Record<string, (s: TugboatStatus) => void> = {};
const hold = (name: string) => () => new Promise<TugboatStatus>((resolve) => (held[name] = resolve));

function deferred<T = void>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((res) => (resolve = res));
  return { promise, resolve };
}
let stop = deferred();
let startWith: () => Promise<TugboatStatus>;

vi.mock("../lib/ipc", () => ({
  api: {
    tugboatStatus: vi.fn(hold("tugboatStatus")),
    tugboatStart: vi.fn(() => startWith()),
    tugboatStop: vi.fn(() => stop.promise),
    tugboatOpenFolder: vi.fn(() => Promise.reject("gone")),
  },
  on: vi.fn(async (event: string, fn: (payload: unknown) => void) => {
    handlers.set(event, fn);
    return () => handlers.delete(event);
  }),
}));

// Pickup asks before Windows does (lib/networkAccess). Here Windows already lets the phone in,
// unless a test says otherwise.
let needed = false;
vi.mock("../lib/networkAccess", () => ({
  networkAccess: vi.fn(async () => ({ needed, rule: !needed, private: true, network: "Orchard House", admin: true })),
}));

const { useTugboatStore } = await import("./tugboat");

const waiting = (rev: number): TugboatStatus => ({
  ...TUGBOAT_OFF,
  rev,
  phase: "waiting",
  url: "http://192.0.2.1:5000/#secret",
  address: "192.0.2.1:5000",
});
const off = (rev: number): TugboatStatus => ({ ...TUGBOAT_OFF, rev });
const flush = () => new Promise((r) => setTimeout(r, 0));
const init = (t: ReturnType<typeof useTugboatStore>) =>
  t.init({ onSkipped: () => undefined, onText: () => undefined, say: () => undefined });

describe("tugboat store ordering", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    handlers.clear();
    stop = deferred();
    stop.resolve(); // Stop answers at once here
    startWith = hold("tugboatStart");
    needed = false;
  });

  it("the startup read doesn't overwrite an event that overtook it", async () => {
    const t = useTugboatStore();
    const started = init(t);
    await flush(); // listeners in, read in flight
    handlers.get("tugboat-status")!(waiting(3));
    held.tugboatStatus(off(2));
    await started;
    expect(t.status.phase).toBe("waiting");
  });

  it("Start's answer composed before a newer event is ignored", async () => {
    const t = useTugboatStore();
    const started = init(t);
    await flush();
    held.tugboatStatus(off(1));
    await started;
    const starting = t.start();
    await flush(); // past the look at Windows, the start is on its way
    handlers.get("tugboat-status")!({ ...waiting(3), phase: "connected", phone: "iPhone" });
    held.tugboatStart(waiting(2));
    await starting;
    expect(t.status.phase).toBe("connected");
  });

  it("while Windows doesn't let the phone in, Start holds and the page asks; after a yes it starts", async () => {
    const { api } = await import("../lib/ipc");
    const before = vi.mocked(api.tugboatStart).mock.calls.length;
    const t = useTugboatStore();
    needed = true;
    await t.start();
    expect(t.access?.network).toBe("Orchard House");
    expect(t.starting).toBe(false);
    expect(vi.mocked(api.tugboatStart).mock.calls.length, "nothing started, so Windows shows no box of its own").toBe(before);

    needed = false; // the card's press was answered with a yes
    const starting = t.start();
    await flush();
    held.tugboatStart(waiting(2));
    await starting;
    expect(t.access).toBeNull();
    expect(t.status.phase).toBe("waiting");
  });

  it("asks on a new network too, and when something else wanted Drop on", async () => {
    const t = useTugboatStore();
    const started = init(t);
    await flush();
    held.tugboatStatus(off(1));
    await started;
    needed = true;
    handlers.get("tugboat-status")!({ ...waiting(3), phase: "noNetwork", url: null });
    await flush();
    expect(t.access?.network).toBe("Orchard House");

    handlers.get("tugboat-status")!(off(4));
    t.open = false;
    t.access = null;
    handlers.get("tugboat-ask-windows")!(null as never);
    await flush();
    expect(t.open).toBe(true);
    expect(t.access).not.toBeNull();
  });

  it("after Close, a copy composed before it can't bring the session back; a newer one can", async () => {
    const t = useTugboatStore();
    const started = init(t);
    await flush();
    held.tugboatStatus(waiting(4));
    await started;
    await t.close();
    expect(t.status.phase).toBe("off");
    handlers.get("tugboat-status")!(waiting(3)); // a progress update composed before the stop
    expect(t.status.phase).toBe("off");
    handlers.get("tugboat-status")!(waiting(6));
    expect(t.status.phase).toBe("waiting");
  });
});

const running: TugboatStatus = { ...TUGBOAT_OFF, phase: "waiting", url: "http://192.0.2.1:1234/#s" } as TugboatStatus;

describe("Wi-Fi Drop panel open/close races", () => {
  beforeEach(() => {
    setActivePinia(createPinia());
    handlers.clear();
    stop = deferred();
    startWith = async () => running;
  });

  it("a slow stop doesn't blank a session reopened meanwhile", async () => {
    const t = useTugboatStore();
    const closing = t.close();
    await t.show(); // opened again before the stop answered
    expect(t.status.url).toBe(running.url);
    stop.resolve();
    await closing;
    expect(t.open).toBe(true);
    expect(t.status.url).toBe(running.url);
  });

  it("a plain close still shows Wi-Fi Drop off", async () => {
    const t = useTugboatStore();
    await t.show();
    const closing = t.close();
    stop.resolve();
    await closing;
    expect(t.open).toBe(false);
    expect(t.status.phase).toBe("off");
  });

  it("a start that answers after the panel closed doesn't bring the code back", async () => {
    const t = useTugboatStore();
    const started = deferred<TugboatStatus>();
    startWith = () => started.promise;
    const showing = t.show();
    const closing = t.close();
    stop.resolve();
    await closing;
    started.resolve(running);
    await showing;
    expect(t.open).toBe(false);
    expect(t.status.url).toBeNull();
  });

  it("reopening while a start is on its way joins that start instead of staying Off", async () => {
    const t = useTugboatStore();
    const { api } = await import("../lib/ipc");
    const startCalls = vi.mocked(api.tugboatStart).mock.calls.length;
    const started = deferred<TugboatStatus>();
    startWith = () => started.promise;
    const showing = t.show();
    const closing = t.close();
    stop.resolve();
    await closing;
    // Opened again before the first start answered.
    const reopening = t.show();
    expect(t.starting).toBe(true);
    started.resolve(running);
    await Promise.all([showing, reopening]);
    expect(t.open).toBe(true);
    expect(t.status.url).toBe(running.url);
    expect(t.starting).toBe(false);
    expect(vi.mocked(api.tugboatStart).mock.calls.length - startCalls, "one start, joined").toBe(1);
  });

  it("a start that fails still lets the next open try again", async () => {
    const t = useTugboatStore();
    startWith = () => Promise.reject("Couldn't start Wi-Fi Drop on this network.");
    await t.show();
    expect(t.error).toBe("Couldn't start Wi-Fi Drop on this network.");
    expect(t.starting).toBe(false);
    startWith = async () => running;
    await t.start();
    expect(t.error).toBeNull();
    expect(t.status.url).toBe(running.url);
  });
});

it("says so when a received file or the folder doesn't open", async () => {
  setActivePinia(createPinia());
  const t = useTugboatStore();
  const said: string[] = [];
  const started = t.init({ onSkipped: () => undefined, onText: () => undefined, say: (_kind, text) => void said.push(text) });
  await flush();
  held.tugboatStatus(off(1));
  await started;
  await t.openFolder();
  await t.openFolder("C:\\Users\\Jordan\\Pictures\\Wi-Fi Drop\\a.jpg");
  expect(said).toEqual(["Couldn't open the folder.", "Couldn't find that file. It may have been moved."]);
});
