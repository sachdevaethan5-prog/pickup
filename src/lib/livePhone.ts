// The live phone: its picture into a canvas, and the mouse and keyboard to it. It's on the iPhone page
// of the main window, and `open_live_phone` takes it out into a window of its own (`live.html`,
// src/live/). Only one of them has it: closing that window brings it back to the page.
//
// The picture comes straight from the program that has the phone (the engine's live.rs), over a
// WebSocket on this PC that Pickup gets the door and key for (src-tauri/src/phone_link/live.rs), and
// touches and keys go back the same way. Pickup says when the phone may be on this screen at all.

import { computed, ref, watch, type Ref } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { api } from "./ipc";
import { WheelFinger, type Touch } from "./wheelFinger";

/**
 * `noPicture`: the phone answers and is unlocked, but iOS gives no picture of this app (the camera, a
 * voice memo).
 * `hidden`: the screen is being shared or presented, so the phone isn't shown until `showAnyway`.
 * `paused`: 5 minutes without any input. `start` goes on.
 * `busy`: an AI tool has the screen for a moment. `inUse`: iOS gives no picture while a call, the camera or a
 * recording has the phone's sound.
 * `elsewhere`: only on the page. The phone is in its own window, and comes back here when that closes.
 */
export type LiveState =
  | "off"
  | "starting"
  | "live"
  | "locked"
  | "faceId"
  | "unreachable"
  | "notPaired"
  | "noTools"
  | "lost"
  | "busy"
  | "inUse"
  | "noVideo"
  | "noPicture"
  | "hidden"
  | "paused"
  | "elsewhere";

export type LiveButton = "home" | "switcher" | "spotlight" | "lock" | "volumeUp" | "volumeDown";

export interface LivePhone {
  state: Readonly<Ref<LiveState>>;
  /** In the phone's points. It turns with the phone. */
  size: Readonly<Ref<{ width: number; height: number }>>;
  start(canvas: HTMLCanvasElement): void;
  stop(): void;
  /** `x` and `y` are 0 to 1 of the phone's screen. */
  pointer(kind: "down" | "move" | "up" | "cancel", x: number, y: number): void;
  /** Pixels as the browser gives them, and where the mouse is, 0 to 1. */
  wheel(dx: number, dy: number, x: number, y: number): void;
  /** True: it went to the phone, so the page does nothing else with it. */
  key(e: KeyboardEvent): boolean;
  /** Composed input and paste. */
  text(s: string): void;
  press(b: LiveButton): void;
  /** Out of `hidden`, until sharing stops. */
  showAnyway(): void;
}

// The numbers to tune with a real phone, in milliseconds.

/** After a picture that broke off, and after anything that won't be better in a moment. */
const AGAIN = 500;
const SLOW = 5_000;
/** Without any input for this long the phone is let go of. */
const IDLE = 5 * 60_000;
/** A finger that's down says so this often. After 400 without, the engine lifts it. */
const BEAT = 100;
/** A key that's held repeats no faster than the phone takes keys, so it stops when it's let go. */
const REPEAT = 70;
/** An AI tool's step has to take this long before the window says so. */
const STEP = 600;
/** More pictures than this waiting for the decoder is a delay that would stay. It goes on with a whole one then. */
const LATE = 8;
/** The decoder has this many at a time. The rest waits here, where it can be left out. */
const AHEAD = 2;
/** A whole picture isn't asked for more often than this. */
const WHOLE = 150;
/** Pictures come and the decoder gives none for this long: it's stuck, and all of it starts again. The first
 *  one took 3 seconds on a PC that was busy. */
const STUCK = 8_000;
/** So long without a picture after a touch is worth a line in the log. */
const STILL = 2_000;
/** How often the log says how many came and were drawn. */
const TALLY = 60_000;
/** A text longer than this is pasted, not typed. */
const TYPED = 8;
/** The longest piece that goes over at once, in characters. */
const PIECE = 40_000;
/** The swipe in from the left edge: how far, in how many steps, and how long each. */
const BACK = { to: 0.6, steps: 12, each: 16 };
/** A finger that's taken off without a click slips this far first, or iOS would take it for a tap. */
const SLIP = 0.03;

/** In front of each frame: 1, whether it's a whole picture, and two clocks for measuring. */
const HEAD = 16;

/** What the engine says is wrong, in the page's words. For the rest, Pickup looks why. */
const WRONG: Record<string, LiveState> = {
  LOCKED: "locked",
  UNREACHABLE: "unreachable",
  NOT_PAIRED: "notPaired",
  BUSY: "inUse",
  NO_TOOLS: "noTools",
};
/** What Pickup can put right without the owner. It tries each once. */
const REPAIRS = ["UNREACHABLE", "NO_TOOLS"];

const KEYS: Record<string, string> = {
  Enter: "enter",
  Backspace: "backspace",
  Delete: "forwarddelete",
  Tab: "tab",
  Escape: "escape",
  ArrowLeft: "left",
  ArrowRight: "right",
  ArrowUp: "up",
  ArrowDown: "down",
  Home: "home",
  End: "end",
  PageUp: "pageup",
  PageDown: "pagedown",
};

/**
 * What a key is on the phone: a message for it, "back", or "nothing" for one that must not do
 * something to the page either. Null: not the phone's.
 */
export function phoneKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey" | "getModifierState">): [string, string] | "back" | "nothing" | null {
  if (e.metaKey) return null;
  // AltGr is Ctrl and Alt together, and makes letters.
  if ([...e.key].length === 1 && ((!e.ctrlKey && !e.altKey) || e.getModifierState("AltGraph"))) return ["text", e.key];
  if (e.altKey) return e.key === "ArrowLeft" ? "back" : null;
  const name = KEYS[e.key];
  // By words is Ctrl here and Option there.
  if (name) return ["key", (e.ctrlKey ? "alt+" : "") + (e.shiftKey ? "shift+" : "") + name];
  if (!e.ctrlKey || [...e.key].length !== 1) return null;
  const key = e.key.toLowerCase();
  return "acvxz".includes(key) ? ["key", `cmd+${e.shiftKey && key === "z" ? "shift+" : ""}${key}`] : "nothing";
}

interface Video {
  codec: string;
  width: number;
  height: number;
  /** How much of the picture is the phone's screen, from the top left corner. The rest is a strip it adds. */
  screen?: [number, number];
}
type Told = { video?: Video; over?: string; locked?: boolean; busy?: boolean };

/** `card`: an AI tool's card is up. It has the keyboard and the mouse then, not the phone. */
export function livePhone(card: () => boolean = () => false): LivePhone {
  const now = ref<LiveState>("off");
  const hidden = ref(false);
  const state = computed<LiveState>(() => (hidden.value && now.value !== "off" ? "hidden" : now.value));
  const size = ref({ width: 440, height: 956 });

  let canvas: HTMLCanvasElement | null = null;
  /** It was started and not stopped, so it goes on whenever it can. */
  let wanted = false;
  /** Goes up with every connection, so nothing that belongs to an older one counts. */
  let turn = 0;
  let socket: WebSocket | null = null;
  let later: ReturnType<typeof setTimeout> | undefined;
  let idle: ReturnType<typeof setInterval> | undefined;
  let lastUsed = 0;
  const repaired = new Set<string>();

  const tell = (command: string, args?: Record<string, unknown>) => invoke(command, args).catch(() => undefined);

  // ---- The connection ----

  async function connect(after: string | null = null, anyway = false) {
    hangUp();
    const mine = turn;
    // Pickup doesn't promise to hear things in the order they're said.
    await stopping;
    if (mine !== turn) return;
    let door: { port: number; token: string };
    try {
      door = await invoke("live_phone_start", { after, anyway });
    } catch (word) {
      if (mine === turn) refused(word);
      return;
    }
    if (mine !== turn) {
      // It was stopped before this got through, so that stop may have found nothing.
      if (!wanted) leave();
      return;
    }
    hidden.value = false;
    const ws = (socket = new WebSocket(`ws://127.0.0.1:${door.port}/live?${door.token}`));
    ws.binaryType = "arraybuffer";
    ws.onmessage = (e: MessageEvent<string | ArrayBuffer>) => {
      if (mine !== turn) return;
      if (typeof e.data === "string") told(JSON.parse(e.data) as Told);
      else frame(e.data);
    };
    ws.onclose = () => mine === turn && broke();
  }

  /** It broke off, and comes back by itself. */
  function broke() {
    const wait = now.value === "live" ? AGAIN : SLOW;
    hangUp();
    now.value = "lost";
    later = setTimeout(() => void connect(), wait);
  }

  /** Pickup's word for why not. */
  function refused(word: unknown) {
    if (word === "hidden") hidden.value = true;
    else if (word === "off" || word === "elsewhere") now.value = word;
    else {
      now.value = Object.values(WRONG).find((w) => w === word) ?? "lost";
      later = setTimeout(() => void connect(), SLOW);
    }
  }

  function hangUp() {
    turn++;
    clearTimeout(later);
    lift();
    socket?.close();
    socket = null;
    ended();
  }

  /** Until `start`, or until it's on again by itself (`wanted`). */
  function end(as: LiveState) {
    wanted = false;
    clearInterval(idle);
    hangUp();
    now.value = as;
    leave();
  }
  let stopping: Promise<unknown> | undefined;
  const leave = () => void (stopping = tell("live_phone_stop"));

  function begin(anyway = false) {
    wanted = true;
    used();
    clearInterval(idle);
    idle = setInterval(() => {
      if (performance.now() - lastUsed > IDLE) return end("paused");
      watched();
    }, 1000);
    repaired.clear();
    now.value = "starting";
    void connect(null, anyway);
  }

  // A page that was loaded again has nothing any more.
  leave();
  void listen<"go" | "hidden" | "away" | "elsewhere">("live-phone", ({ payload }) => {
    hidden.value = payload === "hidden";
    if (payload === "go") {
      if (!wanted || socket) return;
      now.value = "starting";
      void connect();
    } else {
      hangUp();
      if (wanted && payload !== "hidden") now.value = payload === "away" ? "off" : payload;
    }
  });

  // ---- What the engine says ----

  let locked = false;
  let step: ReturnType<typeof setTimeout> | undefined;
  /** An AI tool is in the middle of something. */
  let toolsTurn = false;
  /** There was a picture since the stream began. */
  let shown = false;
  /** Streams that ended since the last picture. */
  let dark = 0;
  let asked = 0;

  function ended() {
    locked = toolsTurn = shown = false;
    clearTimeout(step);
    drop();
  }
  const say = () => shown && (now.value = locked ? "locked" : toolsTurn ? "busy" : "live");

  function told(m: Told) {
    if (m.video) begins(m.video);
    else if (m.over) void over(m.over);
    else if (m.locked !== undefined) {
      locked = m.locked;
      say();
    } else if (m.busy !== undefined) {
      clearTimeout(step);
      toolsTurn = false;
      if (m.busy) step = setTimeout(() => ((toolsTurn = true), say()), STEP);
      else say();
    }
  }

  /** The stream is over. The engine tries again by itself. */
  async function over(why: string) {
    const first = now.value === "starting";
    lift();
    ended();
    if (REPAIRS.includes(why) && !repaired.has(why)) {
      repaired.add(why);
      now.value = first ? "starting" : "lost";
      return connect(why);
    }
    if (WRONG[why]) return void (now.value = WRONG[why]);
    dark++;
    if (now.value === "live" || first) now.value = "lost";
    const mine = ++asked;
    const waits = (await tell("live_phone_why")) as LiveState | null | undefined;
    if (mine !== asked) return;
    // It answers, isn't locked, and still gives nothing: that's how this app wants it.
    now.value = waits ?? (dark > 1 && waits === null ? "noPicture" : "lost");
  }

  // ---- The picture ----

  let decoder: VideoDecoder | null = null;
  let video: Video = { codec: "", width: 0, height: 0 };
  /** It has a whole picture to go on from. */
  let whole = false;
  let askedWhole = -WHOLE;
  /** What came and the decoder hasn't got yet. */
  let line: ArrayBuffer[] = [];
  /** Since when pictures come that the decoder made nothing of. */
  let waiting = 0;
  /** Decoded and not drawn yet. The phone sends up to 120 a second, more than most screens show. */
  let newest: VideoFrame | null = null;
  let count = 0;
  let broken = 0;

  function begins(v: Video) {
    const [w, h] = v.screen ?? [v.width, v.height];
    // Three pixels to a point on every iPhone since the X but the smaller ones without OLED.
    const scale = Math.min(w, h) < 1000 ? 2 : 3;
    const [width, height] = [Math.round(w / scale), Math.round(h / scale)];
    if (width !== size.value.width || height !== size.value.height) {
      lift();
      size.value = { width, height };
    }
    video = v;
    note(`video ${v.codec} ${v.width}x${v.height}, screen ${w}x${h}`);
    decode();
  }

  function decode() {
    drop();
    whole = false;
    if (typeof VideoDecoder === "undefined") return end("noVideo");
    const mine = (decoder = new VideoDecoder({
      output: (f) => {
        if (mine !== decoder) return f.close();
        waiting = 0;
        if (!newest) requestAnimationFrame(draw);
        newest?.close();
        newest = f;
      },
      error: (e) => {
        if (mine !== decoder) return;
        note(`decoder starts over: ${e.name}`);
        if (e.name === "NotSupportedError" || ++broken > 3) return end("noVideo");
        decode();
        askWhole();
      },
    }));
    mine.ondequeue = feed;
    // Without a size the browser takes it for 1280 by 720, and shows that corner of the picture stretched.
    mine.configure({ codec: video.codec, codedWidth: video.width, codedHeight: video.height, optimizeForLatency: true });
  }

  /** What was decoded, and what was going to be. */
  function drop() {
    if (decoder && decoder.state !== "closed") decoder.close();
    decoder = null;
    line = [];
    waiting = 0;
    newest?.close();
    newest = null;
  }

  function askWhole() {
    if (performance.now() - askedWhole < WHOLE) return;
    askedWhole = performance.now();
    send(["whole"]);
  }

  const isWhole = (data: ArrayBuffer) => new DataView(data).getUint8(1) === 1;

  /**
   * A decoder that's slower than the phone gets further behind with every picture, and each builds on the
   * one before. So it goes on with what it has until a whole one is here, and that takes the place of
   * all that still waits. It's never started over for that: a new one takes longer to come up than it
   * takes to be behind again.
   */
  function frame(data: ArrayBuffer) {
    if (decoder?.state !== "configured") return;
    tally.came++;
    since++;
    waiting ||= performance.now();
    if (performance.now() - waiting > STUCK) {
      note(`nothing decoded for ${STUCK} ms, ${since} came. Connecting again`);
      return broke();
    }
    if (isWhole(data)) {
      if (line.length) tally.jumps++;
      tally.left += line.length;
      line = [];
      whole = true;
    } else if (!whole) {
      tally.left++;
      return askWhole();
    }
    line.push(data);
    if (line.length > LATE) askWhole();
    feed();
  }

  function feed() {
    while (decoder?.state === "configured" && decoder.decodeQueueSize < AHEAD && line.length) {
      const data = line.shift()!;
      // Only the order matters to the decoder.
      decoder.decode(new EncodedVideoChunk({ type: isWhole(data) ? "key" : "delta", timestamp: count++, data: new Uint8Array(data, HEAD) }));
    }
  }

  function draw() {
    const f = newest;
    if (!f || !canvas) return;
    newest = null;
    const [w, h] = video.screen ?? [f.displayWidth, f.displayHeight];
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    canvas.getContext("2d", { alpha: false })?.drawImage(f, 0, 0, w, h, 0, 0, w, h);
    f.close();
    shown = true;
    if (still) note(`a picture again, after ${ms(drawn)} ms`);
    still = false;
    drawn = performance.now();
    since = 0;
    tally.drawn++;
    broken = dark = 0;
    asked++;
    repaired.clear();
    say();
  }

  // ---- The log ----
  // Times, counts and the names of states, so a picture that stood still can be explained afterwards.

  const note = (what: string) => void api.logFrontendError("note", "LivePhone", what, "").catch(() => undefined);
  const ms = (from: number) => Math.round(performance.now() - from);
  /** `left`: left out to catch up. */
  let tally = { from: 0, came: 0, drawn: 0, left: 0, jumps: 0 };
  /** The last one drawn, and how many came after it. */
  let drawn = 0;
  let since = 0;
  /** The log says that nothing was drawn. */
  let still = false;

  function counted() {
    const { from, came, drawn, left, jumps } = tally;
    tally = { from: performance.now(), came: 0, drawn: 0, left: 0, jumps: 0 };
    return came ? `. In ${ms(from)} ms ${came} came, ${drawn} drawn, ${left} left out in ${jumps} jumps` : "";
  }

  /** Every second. */
  function watched() {
    if (now.value !== "live") return;
    if (ms(tally.from) >= TALLY) note(`live${counted()}`);
    if (still || lastUsed < drawn || ms(drawn) < STILL) return;
    still = true;
    note(`no picture for ${ms(drawn)} ms while it's used. ${since} came, ${line.length} wait, ${newest ? "one" : "none"} is ready, page ${globalThis.document?.visibilityState}`);
  }

  let stateSince = performance.now();
  watch(
    state,
    (to, from) => {
      note(`${from} for ${ms(stateSince)} ms, now ${to}${counted()}`);
      stateSince = performance.now();
    },
    { flush: "sync" },
  );

  // ---- The finger ----

  const on = () => state.value === "live" && !card();
  watch(
    card,
    (up) => {
      if (!up) return;
      lift();
      // What the owner says yes to there can start at once.
      send(["done"]);
    },
    { flush: "sync" },
  );
  const used = () => (lastUsed = performance.now());
  function send(what: unknown[]) {
    if (socket?.readyState === 1) socket.send(JSON.stringify(what));
  }

  /** Where the finger is that's down, and which one it is. */
  let at: { x: number; y: number } | null = null;
  let finger = 0;
  let beat: ReturnType<typeof setInterval> | undefined;

  function touch(kind: Touch["kind"], x: number, y: number) {
    clearInterval(beat);
    at = kind === "up" ? null : { x, y };
    if (kind === "down") finger++;
    if (at) beat = setInterval(() => send(["here"]), BEAT);
    send([kind, x, y]);
  }
  /** Whatever is down goes up, and nothing gets pressed by that. */
  function lift() {
    roll(rolling.stop());
    if (!at) return;
    const { x, y } = at;
    touch("move", x, y > 0.5 ? y - SLIP : y + SLIP);
    touch("up", at.x, at.y);
  }

  const rolling = new WheelFinger(() => size.value);
  let next = 0;
  const roll = (all: Touch[]) => all.forEach((t) => touch(t.kind, t.x / size.value.width, t.y / size.value.height));
  function follow() {
    next = 0;
    roll(rolling.step(performance.now()));
    if (rolling.active) next = requestAnimationFrame(follow);
  }

  async function back() {
    if (at) return;
    touch("down", 0, 0.5);
    const mine = finger;
    for (let i = 1; i <= BACK.steps; i++) {
      await new Promise((done) => setTimeout(done, BACK.each));
      if (mine !== finger || !at) return;
      touch("move", (BACK.to * i) / BACK.steps, 0.5);
    }
    touch("up", BACK.to, 0.5);
  }

  let lastKey = 0;
  return {
    state,
    size,
    start(c) {
      canvas = c;
      begin();
    },
    stop: () => end("off"),
    pointer(kind, x, y) {
      if (kind === "down") {
        if (!on()) return;
        lift();
      } else if (!at) return;
      used();
      if (kind === "cancel") lift();
      else touch(kind, x, y);
    },
    wheel(dx, dy, x, y) {
      if (!on() || (at && !rolling.active)) return;
      used();
      rolling.turn(dx, dy, x * size.value.width, y * size.value.height, performance.now());
      next ||= requestAnimationFrame(follow);
    },
    key(e) {
      const what = phoneKey(e);
      if (!on() || !what) return false;
      if (e.type !== "keydown" || what === "nothing") return true;
      if (e.repeat && performance.now() - lastKey < REPEAT) return true;
      lastKey = used();
      if (what === "back") void back();
      else send(what);
      return true;
    },
    text(s) {
      if (!on()) return;
      used();
      if ([...s].length <= TYPED) return send(["text", s]);
      for (const piece of s.match(new RegExp(`[^]{1,${PIECE}}`, "gu")) ?? []) send(["paste", piece]);
    },
    press(b) {
      if (!on()) return;
      used();
      send(["press", b]);
    },
    showAnyway: () => begin(true),
  };
}
