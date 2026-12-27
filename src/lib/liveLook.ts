// What the live phone's window says and does around the picture (src/live/LiveWindow.vue): the
// sentence for each state, when Pickup's own bar shows, which keys are the window's own, where a
// click lands on the phone, and the window's shape. Pure, so it's tested. The picture, touch and
// keys themselves are lib/livePhone.

import { invoke } from "@tauri-apps/api/core";
import type { LiveButton, LiveState } from "./livePhone";

export interface Size {
  width: number;
  height: number;
}

// ---- Words ----

export interface LiveWords {
  title: string;
  /** What to do, or what happens next. */
  body: string;
  /** The one button, and what it does. */
  action?: { label: string; does: "start" | "settings" | "showAnyway" };
  /** Pickup is working on it: a spinner beside the title. */
  working?: boolean;
  /** Nobody may see the phone right now: the last picture is covered, not dimmed. */
  covered?: boolean;
}

const AGAIN = { label: "Try again", does: "start" } as const;

/** Every state but `live` (the picture speaks for itself) and `off` (nothing was started). */
export const LIVE_WORDS: Record<Exclude<LiveState, "live" | "off">, LiveWords> = {
  starting: { title: "Starting", body: "Keep your iPhone unlocked.", working: true },
  locked: { title: "Unlock your iPhone", body: "It shows here again as soon as it's unlocked." },
  faceId: { title: "Look at your iPhone", body: "Face ID and your passcode only work on the phone itself." },
  unreachable: { title: "Can't find your iPhone", body: "Check that it's on the same Wi-Fi as this PC.", action: AGAIN },
  notPaired: {
    title: "The screen link isn't paired",
    body: "Pair it once in Settings, under AI tools.",
    action: { label: "Open Settings", does: "settings" },
  },
  noTools: {
    title: "Apple's screen tools aren't loaded",
    body: "Try again. If it keeps failing, look at Phone screen in Settings, under AI tools.",
    action: AGAIN,
  },
  lost: { title: "Reconnecting", body: "The picture comes back by itself.", working: true },
  busy: { title: "Something else is using the screen", body: "Another program has your iPhone's screen right now. Try again when it's done.", action: AGAIN },
  inUse: { title: "Your iPhone is busy", body: "A call, the camera or a recording is using it. Try again when that's done.", action: AGAIN },
  noVideo: { title: "This PC can't show the picture", body: "It can't play the video your iPhone sends. Updating Windows may fix it.", action: AGAIN },
  noPicture: { title: "This app doesn't show its picture here", body: "iOS keeps it on the iPhone. The picture is back when you leave the app." },
  hidden: {
    title: "Hidden while you share your screen",
    body: "It comes back when you stop sharing.",
    action: { label: "Show anyway", does: "showAnyway" },
    covered: true,
  },
  elsewhere: { title: "Your iPhone is in its own window", body: "Close that window and it's back here.", covered: true },
  paused: { title: "Paused", body: "Nothing happened for 5 minutes.", action: { label: "Go on", does: "start" } },
};

/** `inUse`, when Pickup knows of a call. */
const ON_CALL: LiveWords = { title: "Your iPhone is on a call", body: "iOS keeps the picture on the iPhone during a call. Try again when it's over.", action: AGAIN };

export function liveWords(state: LiveState, onCall = false): LiveWords | null {
  if (state === "live" || state === "off") return null;
  return state === "inUse" && onCall ? ON_CALL : LIVE_WORDS[state];
}

/**
 * Said once, before the first use (`TOLD_KEY` is kept after Start). On the iPhone page the phone
 * takes the keys only once it's clicked, and leaving the page is what lets the phone go.
 */
export const firstUse = (page: boolean) => ({
  title: "Before you start",
  points: [
    "Unlock your iPhone and leave it unlocked. Its own screen stays on while you use it here.",
    `iOS shows its own sign on the phone the whole time. It goes away when you ${page ? "leave this page" : "close this window"}.`,
    page ? "Keys go to the iPhone once you click it. F6 steps out again." : "Keys you press go to the iPhone. F6 moves between it and Pickup's bar.",
  ],
  start: "Start",
});
export const FIRST_USE = firstUse(false);
export const TOLD_KEY = "pickup.live.told";

// ---- Pickup's bar ----

/** The mouse this close to the top edge brings the bar down. */
export const BAR_ZONE = 40;

/**
 * Whether Pickup's bar is down. It never covers a picture that's being used: only with the mouse
 * at the top edge (and not in the middle of a drag that began on the phone), on the bar itself, or
 * with the keyboard in it. While there is no live picture it stays, so the window can always be
 * moved and closed.
 */
export function barShown(now: { state: LiveState; y: number | null; dragging: boolean; overBar: boolean; focusInBar: boolean; hint: boolean }): boolean {
  if (now.state !== "live" || now.focusInBar || now.hint || now.overBar) return true;
  return !now.dragging && now.y !== null && now.y >= 0 && now.y < BAR_ZONE;
}

// ---- Keys that are the window's own ----

export type WindowKey = { press: LiveButton } | { zoom: 1 | -1 | 0 } | "bar" | "paste";

/**
 * The few keys that never go to the phone. Ctrl+1, 2, 3: Home, the app switcher, Spotlight.
 * Ctrl+Plus, Minus, 0: the window bigger, smaller, normal. F6: to Pickup's bar. Ctrl+V and
 * Shift+Insert: the paste that follows types this PC's clipboard. Everything else is the phone's.
 */
export function windowKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): WindowKey | null {
  if (e.key === "F6") return "bar";
  if (e.shiftKey && !e.ctrlKey && !e.altKey && e.key === "Insert") return "paste";
  if (!e.ctrlKey || e.altKey || e.metaKey) return null;
  switch (e.key) {
    case "1":
      return { press: "home" };
    case "2":
      return { press: "switcher" };
    case "3":
      return { press: "spotlight" };
    case "+":
    case "=":
      return { zoom: 1 };
    case "-":
      return { zoom: -1 };
    case "0":
      return { zoom: 0 };
    case "v":
    case "V":
      return e.shiftKey ? null : "paste";
    default:
      return null;
  }
}

/**
 * On the iPhone page these stay Pickup's as well: search (Ctrl+K), Settings (Ctrl+,) and copying
 * the newest code (Ctrl+Shift+C). The zoom keys are the main window's own zoom there.
 */
export function pageKey(e: Pick<KeyboardEvent, "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">): boolean {
  if (!e.ctrlKey || e.altKey || e.metaKey) return false;
  const key = e.key.toLowerCase();
  return e.shiftKey ? key === "c" : key === "k" || key === ",";
}

// ---- Where a click lands ----

/** The picture inside its box: as big as fits, centred, never stretched. */
export function pictureRect(box: Size, phone: Size): { left: number; top: number; width: number; height: number } {
  const scale = Math.min(box.width / phone.width, box.height / phone.height) || 0;
  const width = phone.width * scale;
  const height = phone.height * scale;
  return { left: (box.width - width) / 2, top: (box.height - height) / 2, width, height };
}

/**
 * A point in the box (from its top left corner) as 0 to 1 of the phone's screen, whatever size the
 * window is and whichever way the phone is turned. `inside` is false beside the picture. A finger
 * that's already down keeps going at the nearest edge, so the answer is always within 0 to 1.
 */
export function toPhone(x: number, y: number, box: Size, phone: Size): { x: number; y: number; inside: boolean } {
  const r = pictureRect(box, phone);
  if (!r.width || !r.height) return { x: 0, y: 0, inside: false };
  const px = (x - r.left) / r.width;
  const py = (y - r.top) / r.height;
  const clamp = (n: number) => Math.min(1, Math.max(0, n));
  return { x: clamp(px), y: clamp(py), inside: px >= 0 && px <= 1 && py >= 0 && py <= 1 };
}

// ---- The window's shape ----

/** The short side never goes under this, so the bar and a sentence always fit. */
export const MIN_SHORT = 260;

/** The window for a wanted width: the phone's shape exactly, between the smallest and what the screen has room for. */
export function fitWindow(width: number, phone: Size, room: Size): Size {
  const ratio = phone.height / phone.width;
  const least = phone.width <= phone.height ? MIN_SHORT : MIN_SHORT / ratio;
  const most = Math.floor(Math.min(room.width, room.height / ratio));
  const w = Math.round(Math.max(Math.min(width, most), Math.min(least, most)));
  return { width: w, height: Math.round(w * ratio) };
}

/** "Normal": the phone's own size in points, or as much of it as the screen has room for. */
export const normalWindow = (phone: Size, room: Size): Size => fitWindow(phone.width, phone, { width: room.width * 0.9, height: room.height * 0.9 });

/**
 * The phone turned: the window turns with it around its own middle, the long side as long as it
 * was, and is pushed back inside the screen (`room`, with its own left and top) if a corner left it.
 */
export function turnWindow(
  was: Size & { left: number; top: number },
  phone: Size,
  room: Size & { left: number; top: number },
): Size & { left: number; top: number } {
  const long = Math.max(was.width, was.height);
  const wide = phone.width > phone.height;
  const size = fitWindow(wide ? long : (long * phone.width) / phone.height, phone, room);
  const within = (start: number, length: number, from: number, space: number) => Math.round(Math.min(Math.max(start, from), Math.max(from, from + space - length)));
  return {
    ...size,
    left: within(was.left + (was.width - size.width) / 2, size.width, room.left, room.width),
    top: within(was.top + (was.height - size.height) / 2, size.height, room.top, room.height),
  };
}

/**
 * How round the screen's corners are, as a share of its short side. iPhones with a Home button
 * have square screens (the window still gets Windows' own small rounding); the others by their
 * width in points, with the newest shape for a size not listed.
 */
export function cornerShare(phone: Size): number {
  const short = Math.min(phone.width, phone.height);
  const long = Math.max(phone.width, phone.height);
  if (long / short < 2) return 8 / short;
  const points: Record<number, number> = { 375: 39, 414: 41.5, 390: 47.33, 428: 53.33, 393: 55, 430: 55, 402: 62, 440: 62, 420: 62 };
  return (points[short] ?? short * 0.145) / short;
}

// ---- The phone on its page ----

/** Around the phone on the iPhone page: the stalk it hangs by, its frame, the room at the edges, and its buttons. */
export const STAGE = { stalk: 40, frame: 8, pad: 16, gap: 16, side: 148, row: 64 } as const;

/**
 * The phone's screen on the iPhone page, as big as fits, and where its buttons go: beside it (an
 * upright phone leaves the room) or under it (a turned one, or a narrow page). Whichever shows
 * more of the phone.
 */
export function stageFit(stage: Size, phone: Size): Size & { beside: boolean } {
  const ratio = phone.width / phone.height;
  const height = (w: number, h: number) => Math.max(0, Math.floor(Math.min(h, w / ratio)));
  const w = stage.width - 2 * STAGE.pad - 2 * STAGE.frame;
  const h = stage.height - STAGE.stalk - 2 * STAGE.frame - STAGE.pad;
  const beside = height(w - STAGE.gap - STAGE.side, h);
  const under = height(w, h - STAGE.gap - STAGE.row);
  const best = Math.max(beside, under);
  return { width: Math.round(best * ratio), height: best, beside: beside >= under };
}

// ---- Between the two windows ----

/**
 * The live window tells the main one how it's doing (null: it closed) and asks it for Settings;
 * the main one asks how it's doing, and tells it to close when the phone goes back into its page.
 */
export const LIVE_CHANNEL = "pickup.live";
export type LiveNote = { state: LiveState | null } | { ask: true } | { settings: true } | { close: true };

/** Opens the live phone's window, or brings it forward. */
export const openLivePhone = () => invoke<void>("open_live_phone");
