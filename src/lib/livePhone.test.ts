import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { ref } from "vue";
import type { LivePhone } from "./livePhone";

// Pickup, the engine at the other end of the socket, the decoder and the canvas, all made up.
const asked: Array<[string, unknown]> = [];
const answers: Record<string, (args: { after: string | null; anyway: boolean }) => unknown> = {};
vi.mock("@tauri-apps/api/core", () => ({
  invoke: async (command: string, args: never) => {
    asked.push([command, args]);
    return answers[command]?.(args);
  },
}));
let pickup: (e: { payload: string }) => void = () => {};
vi.mock("@tauri-apps/api/event", () => ({ listen: async (_: string, hear: typeof pickup) => ((pickup = hear), () => {}) }));

class Socket {
  static all: Socket[] = [];
  readyState = 1;
  sent: unknown[][] = [];
  onmessage: (e: { data: unknown }) => void = () => {};
  onclose: () => void = () => {};
  constructor(readonly url: string) {
    Socket.all.push(this);
  }
  send = (s: string) => void this.sent.push(JSON.parse(s) as unknown[]);
  close = () => void (this.readyState = 3);
  /** The engine's side of it. */
  says = (m: object) => this.onmessage({ data: JSON.stringify(m) });
  shows(whole: boolean) {
    const data = new ArrayBuffer(20);
    new Uint8Array(data).set([1, whole ? 1 : 0]);
    this.onmessage({ data });
    vi.advanceTimersByTime(16);
  }
  video = (width = 1320, height = 2868) => (this.says({ video: { codec: "hev1.1.6.L153.B0", width, height } }), this.shows(true));
  drops() {
    this.readyState = 3;
    this.onclose();
  }
  /** What was sent, without the finger's signs of life. */
  heard = () => this.sent.filter((m) => m[0] !== "here");
}
let unsupported = false;
/** It takes pictures and gives none, until `catchUp`. */
let slow = false;
const decoded: string[] = [];
const configured: VideoDecoderConfig[] = [];
class Decoder {
  static last: Decoder;
  state = "unconfigured";
  decodeQueueSize = 0;
  ondequeue = () => {};
  constructor(private to: { output: (f: object) => void; error: (e: Error) => void }) {
    Decoder.last = this;
  }
  configure(c: VideoDecoderConfig) {
    configured.push(c);
    this.state = "configured";
    if (unsupported) queueMicrotask(() => this.to.error(Object.assign(new Error("no"), { name: "NotSupportedError" })));
  }
  decode(chunk: { type: string }) {
    if (unsupported) return;
    decoded.push(chunk.type);
    this.decodeQueueSize++;
    if (!slow) this.catchUp();
  }
  catchUp() {
    for (; this.decodeQueueSize; this.decodeQueueSize--) this.to.output({ displayWidth: 1320, displayHeight: 2868, close() {} });
    this.ondequeue();
  }
  close = () => void (this.state = "closed");
}
vi.stubGlobal("WebSocket", Socket);
vi.stubGlobal("VideoDecoder", Decoder);
vi.stubGlobal("EncodedVideoChunk", class { constructor(o: object) { Object.assign(this, o); } });
vi.stubGlobal("requestAnimationFrame", (f: () => void) => setTimeout(f, 16));
const canvas = { width: 0, height: 0, getContext: () => ({ drawImage() {} }) } as unknown as HTMLCanvasElement;

const { livePhone, phoneKey } = await import("./livePhone");
const settle = () => vi.advanceTimersByTimeAsync(0);
const last = () => Socket.all[Socket.all.length - 1];
const noted = () => asked.filter(([c]) => c === "log_frontend_error").map(([, a]) => (a as { message: string }).message);
const starts = () => asked.filter(([c]) => c === "live_phone_start").map(([, a]) => a);
const key = (key: string, more: object = {}) => ({ type: "keydown", key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, repeat: false, getModifierState: () => false, ...more }) as unknown as KeyboardEvent;

let phone: LivePhone;
const card = ref(false);
async function live() {
  phone.start(canvas);
  await settle();
  last().video();
  expect(phone.state.value).toBe("live");
}

beforeEach(() => {
  vi.useFakeTimers();
  asked.length = Socket.all.length = decoded.length = configured.length = 0;
  unsupported = slow = false;
  for (const k of Object.keys(answers)) delete answers[k];
  answers.live_phone_start = () => ({ port: 5123, token: "abc" });
  answers.live_phone_why = () => null;
  card.value = false;
  phone = livePhone(() => card.value);
});
afterEach(() => {
  phone.stop();
  vi.useRealTimers();
});

describe("the connection", () => {
  it("starts, and is live with the first picture that's drawn, not before", async () => {
    phone.start(canvas);
    expect(phone.state.value).toBe("starting");
    await settle();
    expect(last().url).toBe("ws://127.0.0.1:5123/live?abc");
    last().says({ video: { codec: "x", width: 1320, height: 2868 } });
    last().shows(false);
    expect([phone.state.value, decoded.length]).toEqual(["starting", 0]);
    last().shows(true);
    expect([phone.state.value, phone.size.value]).toEqual(["live", { width: 440, height: 956 }]);
    last().video(2868, 1320);
    expect(phone.size.value).toEqual({ width: 956, height: 440 });
    last().video(828, 1792);
    expect(phone.size.value).toEqual({ width: 414, height: 896 });
  });

  it("tells the decoder the picture's size, or it would show a corner of it stretched", async () => {
    phone.start(canvas);
    await settle();
    last().video(1328, 2896);
    expect(configured.at(-1)).toMatchObject({ codedWidth: 1328, codedHeight: 2896 });
    last().video(2896, 1328);
    expect(configured.at(-1)).toMatchObject({ codedWidth: 2896, codedHeight: 1328 });
  });

  it("comes back by itself after a drop", async () => {
    await live();
    last().drops();
    expect(phone.state.value).toBe("lost");
    await vi.advanceTimersByTimeAsync(600);
    expect(Socket.all.length).toBe(2);
    last().video();
    expect(phone.state.value).toBe("live");
  });

  it("has Pickup put right what it can, once, and then says what's wrong", async () => {
    phone.start(canvas);
    await settle();
    last().says({ over: "UNREACHABLE" });
    expect(phone.state.value).toBe("starting");
    await settle();
    expect(starts()).toEqual([{ after: null, anyway: false }, { after: "UNREACHABLE", anyway: false }]);
    last().says({ over: "UNREACHABLE" });
    await settle();
    expect([phone.state.value, starts().length]).toEqual(["unreachable", 2]);
    // The engine goes on trying, and there it is.
    last().video();
    expect(phone.state.value).toBe("live");
  });

  it("says each state from what the engine or Pickup says", async () => {
    phone.start(canvas);
    await settle();
    for (const [over, state] of [["LOCKED", "locked"], ["NOT_PAIRED", "notPaired"], ["BUSY", "inUse"]] as const) {
      last().says({ over });
      expect(phone.state.value).toBe(state);
    }
    last().video();
    last().says({ locked: true });
    last().shows(false);
    expect(phone.state.value).toBe("locked");
    last().says({ locked: false });
    expect(phone.state.value).toBe("live");
    // An AI tool's step only shows when it takes a while.
    last().says({ busy: true });
    await vi.advanceTimersByTimeAsync(300);
    expect(phone.state.value).toBe("live");
    await vi.advanceTimersByTimeAsync(400);
    expect(phone.state.value).toBe("busy");
    last().says({ busy: false });
    expect(phone.state.value).toBe("live");
  });

  it("tells a wait for Face ID and an app without a picture from a lost one", async () => {
    await live();
    answers.live_phone_why = () => "faceId";
    last().says({ over: "CLOSED" });
    expect(phone.state.value).toBe("lost");
    await settle();
    expect(phone.state.value).toBe("faceId");
    last().video();
    expect(phone.state.value).toBe("live");
    answers.live_phone_why = () => null;
    last().says({ over: "SILENT" });
    await settle();
    expect(phone.state.value).toBe("lost");
    last().says({ over: "SILENT" });
    await settle();
    expect(phone.state.value).toBe("noPicture");
    last().video();
    // Pickup couldn't look either: then nobody knows.
    answers.live_phone_why = () => Promise.reject(new Error("no"));
    last().says({ over: "SILENT" });
    last().says({ over: "SILENT" });
    await settle();
    expect(phone.state.value).toBe("lost");
  });

  it("an answer about the last break doesn't count once there's a picture again", async () => {
    await live();
    let answer: (w: string) => void = () => {};
    answers.live_phone_why = () => new Promise((r) => (answer = r));
    last().says({ over: "CLOSED" });
    last().video();
    answer("faceId");
    await settle();
    expect(phone.state.value).toBe("live");
  });

  it("is hidden while the screen is shared, also when it's paused, until it's said or over", async () => {
    await live();
    pickup({ payload: "hidden" });
    expect([phone.state.value, last().readyState]).toEqual(["hidden", 3]);
    pickup({ payload: "go" });
    await settle();
    last().video();
    expect(phone.state.value).toBe("live");
    pickup({ payload: "hidden" });
    phone.showAnyway();
    expect(phone.state.value).toBe("hidden");
    await settle();
    expect(starts().pop()).toEqual({ after: null, anyway: true });
    last().video();
    expect(phone.state.value).toBe("live");
    await vi.advanceTimersByTimeAsync(5 * 60_000 + 2000);
    pickup({ payload: "hidden" });
    expect(phone.state.value).toBe("hidden");
    pickup({ payload: "go" });
    expect(phone.state.value).toBe("paused");
    // Sharing had already begun.
    answers.live_phone_start = () => Promise.reject("hidden");
    phone.start(canvas);
    await settle();
    expect(phone.state.value).toBe("hidden");
  });

  it("lets go when nobody sees the window and after 5 minutes without input, and goes on", async () => {
    await live();
    pickup({ payload: "away" });
    expect([phone.state.value, last().readyState]).toEqual(["off", 3]);
    pickup({ payload: "go" });
    await settle();
    last().video();
    await vi.advanceTimersByTimeAsync(4 * 60_000);
    phone.wheel(0, 40, 0.5, 0.5);
    await vi.advanceTimersByTimeAsync(4 * 60_000);
    expect(phone.state.value).toBe("live");
    await vi.advanceTimersByTimeAsync(61_000);
    expect([phone.state.value, last().readyState, asked.pop()?.[0]]).toEqual(["paused", 3, "live_phone_stop"]);
    // Paused stays paused.
    pickup({ payload: "away" });
    pickup({ payload: "go" });
    expect(phone.state.value).toBe("paused");
    phone.start(canvas);
    await settle();
    last().video();
    expect(phone.state.value).toBe("live");
  });

  it("out in its own window it's not on the page, and is back when that closes", async () => {
    await live();
    pickup({ payload: "elsewhere" });
    expect([phone.state.value, last().readyState]).toEqual(["elsewhere", 3]);
    pickup({ payload: "go" });
    await settle();
    last().video();
    expect([phone.state.value, Socket.all.length]).toEqual(["live", 2]);
    // The window has it already, or the page isn't shown when the window closes.
    phone.stop();
    answers.live_phone_start = () => Promise.reject("elsewhere");
    phone.start(canvas);
    await settle();
    expect(phone.state.value).toBe("elsewhere");
    phone.stop();
    pickup({ payload: "go" });
    await settle();
    expect([phone.state.value, Socket.all.length]).toEqual(["off", 2]);
  });

  it("stopped while it's still starting stays stopped", async () => {
    phone.start(canvas);
    phone.stop();
    await vi.advanceTimersByTimeAsync(20_000);
    expect([phone.state.value, Socket.all.length]).toEqual(["off", 0]);
  });
});

describe("the picture", () => {
  it("coming and going, however fast, ends with what was said last, and on the newest canvas", async () => {
    const [first, second] = [{ ...canvas, width: 0 }, { ...canvas, width: 0 }] as HTMLCanvasElement[];
    // Pickup takes its time, and answers in any order.
    const doors: Array<(d: object) => void> = [];
    answers.live_phone_start = () => new Promise((open) => doors.push(open));
    phone.start(first);
    await settle();
    phone.stop();
    await settle();
    asked.length = 0;
    doors[0]({ port: 1, token: "late" });
    await settle();
    // The first stop may have come too early to find anything.
    expect([asked.map(([c]) => c), Socket.all.length, phone.state.value]).toEqual([["live_phone_stop"], 0, "off"]);

    // A start waits for the stop before it, or that stop would end it.
    let stopped = () => {};
    answers.live_phone_stop = () => new Promise<void>((done) => (stopped = done));
    phone.stop();
    phone.start(first);
    phone.start(second);
    await settle();
    expect(doors.length).toBe(1);
    stopped();
    await settle();
    expect(doors.length).toBe(2);
    doors[1]({ port: 2, token: "now" });
    await settle();
    last().video();
    expect([phone.state.value, Socket.all.length, first.width, second.width]).toEqual(["live", 1, 0, 1320]);
    delete answers.live_phone_stop;
  });

  it("only the newest picture is drawn, once for each time the screen refreshes", async () => {
    const drawn = vi.fn();
    phone.start({ ...canvas, getContext: () => ({ drawImage: drawn }) } as unknown as HTMLCanvasElement);
    await settle();
    last().video();
    drawn.mockClear();
    const data = new Uint8Array([1, 0, ...Array(18).fill(0)]).buffer;
    for (let i = 0; i < 5; i++) last().onmessage({ data });
    vi.advanceTimersByTime(50);
    expect([decoded.length, drawn.mock.calls.length]).toEqual([6, 1]);
  });

  it("a PC that can't play it says so and lets go of the phone", async () => {
    unsupported = true;
    phone.start(canvas);
    await settle();
    last().video();
    await settle();
    expect([phone.state.value, asked.pop()?.[0]]).toEqual(["noVideo", "live_phone_stop"]);
  });

  it("a slow decoder gets fewer pictures, and is never started over for being slow", async () => {
    await live();
    slow = true;
    for (let i = 0; i < 12; i++) last().shows(false);
    // Two are with it, the rest waits here, and a whole one was asked for.
    expect([decoded.length, last().heard()]).toEqual([3, [["whole"]]]);
    // It goes on with what there is until that comes.
    Decoder.last.catchUp();
    expect(decoded.length).toBe(5);
    last().shows(true);
    last().shows(false);
    slow = false;
    Decoder.last.catchUp();
    // What waited before the whole one is left out.
    expect(decoded.slice(5)).toEqual(["key", "delta"]);
    expect([configured.length, phone.state.value]).toEqual([1, "live"]);
  });

  it("asks again for a whole picture that doesn't come, and not with every picture", async () => {
    await live();
    slow = true;
    for (let i = 0; i < 60; i++) last().shows(false);
    const asks = last().heard().length;
    expect(asks).toBeGreaterThan(3);
    expect(asks).toBeLessThan(8);
  });

  it("a decoder that gives nothing any more is noticed, and it all starts again by itself", async () => {
    await live();
    slow = true;
    for (let i = 0; i < 480; i++) last().shows(false);
    expect(phone.state.value).toBe("live");
    for (let i = 0; i < 40; i++) last().shows(false);
    expect(phone.state.value).toBe("lost");
    slow = false;
    await vi.advanceTimersByTimeAsync(600);
    last().video();
    expect([phone.state.value, Socket.all.length]).toEqual(["live", 2]);
    // No picture for long because the phone sent none is something else.
    await vi.advanceTimersByTimeAsync(20_000);
    last().shows(false);
    expect(phone.state.value).toBe("live");
  });

  it("shows and measures the phone's screen, without the strip the phone adds to its picture", async () => {
    const drawn = vi.fn();
    const own = { ...canvas, getContext: () => ({ drawImage: drawn }) } as unknown as HTMLCanvasElement;
    phone.start(own);
    await settle();
    last().says({ video: { codec: "x", width: 1328, height: 2896, screen: [1320, 2868] } });
    last().shows(true);
    expect(phone.size.value).toEqual({ width: 440, height: 956 });
    expect([own.width, own.height]).toEqual([1320, 2868]);
    expect(drawn.mock.calls[0].slice(1)).toEqual([0, 0, 1320, 2868, 0, 0, 1320, 2868]);
    expect(configured.at(-1)).toMatchObject({ codedWidth: 1328, codedHeight: 2896 });
  });
});

describe("the log", () => {
  it("says when it starts, changes and stops, with counts, and once a minute how many came", async () => {
    await live();
    expect(noted().slice(0, 2)).toEqual(["off for 0 ms, now starting", "video hev1.1.6.L153.B0 1320x2868, screen 1320x2868"]);
    expect(noted()[2]).toMatch(/^starting for \d+ ms, now live\. In \d+ ms 1 came, 1 drawn, 0 left out in 0 jumps$/);
    for (let s = 0; s < 61; s++) {
      last().shows(false);
      await vi.advanceTimersByTimeAsync(984);
    }
    expect(noted().length).toBe(4);
    expect(noted()[3]).toMatch(/^live\. In 6\d{4} ms 6\d came, 6\d drawn, 0 left out/);
    phone.stop();
    expect(noted().length).toBe(5);
    expect(noted()[4]).toMatch(/^live for \d+ ms, now off/);
  });

  it("says when no picture came while the phone was used, once, and when there's one again", async () => {
    await live();
    // Nothing moves and nobody does anything: that's fine.
    await vi.advanceTimersByTimeAsync(4000);
    const before = noted().length;
    phone.pointer("down", 0.5, 0.5);
    phone.pointer("up", 0.5, 0.5);
    await vi.advanceTimersByTimeAsync(5000);
    expect(noted().slice(before)).toEqual([expect.stringMatching(/^no picture for \d+ ms while it's used\. 0 came, 0 wait, none is ready/)]);
    last().shows(false);
    expect(noted().slice(before + 1)).toEqual([expect.stringMatching(/^a picture again, after \d+ ms$/)]);
  });

  it("never has what was typed, touched or shown, or the door's key", async () => {
    await live();
    phone.text("a secret");
    phone.key(key("q"));
    phone.pointer("down", 0.123, 0.456);
    last().drops();
    await vi.advanceTimersByTimeAsync(3000);
    phone.stop();
    expect(noted().length).toBeGreaterThan(3);
    expect(noted().join("\n")).not.toMatch(/secret|0\.123|0\.456|abc|5123|"q"/);
  });
});

describe("the finger and the keys", () => {
  it("goes down, moves and goes up at once, and says it's there while it's down", async () => {
    await live();
    phone.pointer("down", 0.5, 0.5);
    phone.pointer("move", 0.5, 0.4);
    await vi.advanceTimersByTimeAsync(350);
    expect(last().sent.filter((m) => m[0] === "here").length).toBe(3);
    phone.pointer("up", 0.5, 0.4);
    expect(last().heard()).toEqual([["down", 0.5, 0.5], ["move", 0.5, 0.4], ["up", 0.5, 0.4]]);
    const sent = last().sent.length;
    await vi.advanceTimersByTimeAsync(1000);
    phone.pointer("move", 0.1, 0.1);
    expect(last().sent.length).toBe(sent);
  });

  it("is lifted without a click on every way out", async () => {
    const outs = [() => phone.pointer("cancel", 0.5, 0.5), () => phone.stop(), () => pickup({ payload: "away" }), () => pickup({ payload: "hidden" }), () => last().says({ over: "CLOSED" }), () => last().video(2868, 1320)];
    for (const out of outs) {
      await live();
      const ws = last();
      phone.pointer("down", 0.5, 0.6);
      out();
      const [down, move, up] = ws.heard();
      expect([down[0], move[0], up[0]], String(out)).toEqual(["down", "move", "up"]);
      expect(Math.abs((up[2] as number) - 0.6) * 956).toBeGreaterThan(20);
      const sent = ws.sent.length;
      await vi.advanceTimersByTimeAsync(500);
      expect(ws.sent.length, "nothing is held any more").toBe(sent);
      phone.stop();
      pickup({ payload: "go" });
    }
  });

  it("the wheel is a finger too, and a click takes over from it", async () => {
    await live();
    phone.wheel(0, 100, 0.5, 0.5);
    await vi.advanceTimersByTimeAsync(100);
    phone.pointer("down", 0.2, 0.2);
    const all = last().heard();
    expect(all[0][0]).toBe("down");
    expect(all.slice(-2).map((m) => m[0])).toEqual(["up", "down"]);
    expect(all[all.length - 1]).toEqual(["down", 0.2, 0.2]);
    phone.wheel(0, 100, 0.5, 0.5);
    await vi.advanceTimersByTimeAsync(100);
    expect(last().heard().length).toBe(all.length);
  });

  it("Alt+Left swipes in from the left edge", async () => {
    await live();
    phone.key(key("ArrowLeft", { altKey: true }));
    await vi.advanceTimersByTimeAsync(400);
    const all = last().heard();
    expect([all[0], all[all.length - 1]]).toEqual([["down", 0, 0.5], ["up", 0.6, 0.5]]);
  });

  it("letters are text, and Ctrl's five are Command", () => {
    const alt = { ctrlKey: true, altKey: true, getModifierState: () => true };
    const ctrl = { ctrlKey: true };
    for (const [k, more, want] of [
      ["a", {}, ["text", "a"]],
      ["\u00e9", {}, ["text", "\u00e9"]],
      ["@", alt, ["text", "@"]],
      ["Enter", {}, ["key", "enter"]],
      ["ArrowLeft", { shiftKey: true }, ["key", "shift+left"]],
      ["Backspace", ctrl, ["key", "alt+backspace"]],
      ["c", ctrl, ["key", "cmd+c"]],
      ["Z", { ctrlKey: true, shiftKey: true }, ["key", "cmd+shift+z"]],
      // Reload, print and find are the page's, and nothing the owner wants here.
      ["r", ctrl, "nothing"],
      ["Shift", { shiftKey: true }, null],
      ["Dead", {}, null],
      ["F4", { altKey: true }, null],
      ["d", { metaKey: true }, null],
    ] as const)
      expect(phoneKey(key(k, more)), k).toEqual(want);
  });

  it("a held key stops when it's let go, and keys arrive in order", async () => {
    await live();
    for (const k of "hi") phone.key(key(k));
    for (let i = 0; i < 10; i++) {
      phone.key(key("Backspace", { repeat: i > 0 }));
      await vi.advanceTimersByTimeAsync(30);
    }
    phone.key(key("Backspace", { type: "keyup" }));
    const all = last().heard();
    expect(all.slice(0, 3)).toEqual([["text", "h"], ["text", "i"], ["key", "backspace"]]);
    expect(all.length - 2).toBeLessThanOrEqual(5);
    phone.text("\u{1F600}");
    phone.text("A longer text from this PC");
    expect(last().heard().slice(-2)).toEqual([["text", "\u{1F600}"], ["paste", "A longer text from this PC"]]);
    phone.text("x".repeat(100_000));
    expect(last().heard().slice(-3).map((m) => (m[1] as string).length)).toEqual([40_000, 40_000, 20_000]);
  });

  it("nothing goes to a phone that isn't showing", async () => {
    await live();
    last().says({ locked: true });
    phone.pointer("down", 0.5, 0.5);
    phone.wheel(0, 100, 0.5, 0.5);
    phone.text("a");
    phone.press("home");
    expect(phone.key(key("a"))).toBe(false);
    await vi.advanceTimersByTimeAsync(100);
    expect(last().heard()).toEqual([]);
  });

  it("an AI tool's card takes the finger and the keys, and may have the phone at once", async () => {
    await live();
    phone.pointer("down", 0.5, 0.6);
    card.value = true;
    expect(last().heard().map((m) => m[0])).toEqual(["down", "move", "up", "done"]);
    phone.pointer("move", 0.5, 0.3);
    phone.pointer("down", 0.5, 0.3);
    phone.wheel(0, 100, 0.5, 0.5);
    phone.text("a");
    phone.press("home");
    expect(phone.key(key("Enter"))).toBe(false);
    await vi.advanceTimersByTimeAsync(100);
    expect(last().heard().length).toBe(4);
    card.value = false;
    expect(phone.key(key("a"))).toBe(true);
    expect(last().heard().slice(4)).toEqual([["text", "a"]]);
  });
});
