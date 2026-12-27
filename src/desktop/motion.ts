// How the shapes on the desktop move: one box whose edges are on a spring. The box changes first, and what's
// in it follows. The bar at the top of the screen moves the same way (src-tauri/src/bar/strip.rs).

import type { DesktopShape } from "../types/protocol";

/** How much room the window takes, and the parts of it that are something. */
export interface DesktopRoom {
  width: number;
  height: number;
  shapes: DesktopShape[];
}

export interface Box {
  w: number;
  h: number;
}

/** The bar's own height: nothing gets lower on its way. */
export const BAR = 24;
const MOVES_MS = 450;
const STEPS = 27;

/** How far it has come, from 0 to 1 and a little over. */
export function spring(seconds: number): number {
  const [settles, swings] = [13.5, 11.74];
  const at = swings * seconds;
  return 1 - Math.exp(-settles * seconds) * (Math.cos(at) + (settles / swings) * Math.sin(at));
}

export const still = () => window.matchMedia("(prefers-reduced-motion: reduce)").matches;
export const boxOf = (el: HTMLElement): Box => ({ w: el.offsetWidth, h: el.offsetHeight });

const EASE = "cubic-bezier(0.2, 0.8, 0.2, 1)";
/** From the bare edge, with no bar there: down by its own height, without a swing that would show a gap. */
export const slides = (el: Element) => el.animate([{ transform: "translateY(-100%)" }, { transform: "none" }], { duration: 300, easing: EASE });
/** Out from under what's above it. */
export const comes = (el: Element) => el.animate([{ transform: "translateY(-10px)", opacity: 0 }, { transform: "none", opacity: 1 }], { duration: 200, easing: EASE });

/** While it goes from one to the other the window is cut to both, or one of them loses a piece on the way. */
export const both = (now: DesktopRoom, was: DesktopRoom): DesktopRoom => ({
  width: Math.max(now.width, was.width),
  height: Math.max(now.height, was.height),
  // The new one first: the bar takes over from that.
  shapes: [...now.shapes, ...was.shapes],
});

let running: { box: () => Box; end: () => void } | null = null;

/**
 * `el` grows out of a box of another size: its ground and its edge are a box of their own meanwhile (`.rim`).
 * `ghost` is what was there before, which fades first. From one with a first row to another (`data-row`),
 * that row doesn't fade, only what's under it (`data-below`). It stands still at the start until what comes back is
 * called, which says when it's done.
 */
export function grows(el: HTMLElement, from: Box, right: boolean, ghost: HTMLElement | null): () => Promise<void> {
  // From where the last one has got to.
  if (running) from = running.box();
  running?.end();
  const to = boxOf(el);
  const rim = document.createElement("div");
  rim.className = "rim bark";
  el.parentElement!.append(rim);
  el.classList.add("grows");
  const size = (p: number) => ({ w: from.w + (to.w - from.w) * p, h: Math.max(BAR, from.h + (to.h - from.h) * p) });
  const sprung = (on: HTMLElement, look: (now: Box) => Keyframe) =>
    on.animate(
      Array.from({ length: STEPS + 1 }, (_, n) => look(size(n === STEPS ? 1 : spring(((n / STEPS) * MOVES_MS) / 1000)))),
      { duration: MOVES_MS, fill: "both" },
    );
  const below = (of: HTMLElement) => of.querySelectorAll<HTMLElement>("[data-below]");
  const stays = [el, ghost].every((e) => e?.querySelector("[data-row]"));
  // What's in it never shows outside the box.
  const inside = (its: Box) => (now: Box) => {
    const [x, y] = [Math.max(0, its.w - now.w), Math.max(0, its.h - now.h)];
    return { clipPath: right ? `inset(0 0 ${y}px ${x}px)` : `inset(0 ${x / 2}px ${y}px)` };
  };
  const all = [
    sprung(rim, (now) => ({ width: `${now.w}px`, height: `${now.h}px` })),
    sprung(el, inside(to)),
    ...[...(stays ? below(el) : el.children)].map((c) => c.animate([{ opacity: 0 }, { opacity: 1 }], { duration: 160, delay: 100, fill: "backwards" })),
  ];
  if (ghost) {
    ghost.classList.add("ghost");
    ghost.inert = true;
    ghost.removeAttribute("data-part");
    for (const e of ghost.querySelectorAll("[id]")) e.removeAttribute("id");
    if (stays) {
      ghost.style.visibility = "hidden";
      for (const e of below(ghost)) e.style.visibility = "visible";
    }
    rim.after(ghost);
    all.push(sprung(ghost, inside(boxOf(ghost))), ghost.animate([{ opacity: 1 }, { opacity: 0 }], { duration: 80, fill: "both" }));
  }
  for (const a of all) a.pause();
  const mine = {
    box: () => boxOf(rim),
    end() {
      for (const a of all) a.cancel();
      rim.remove();
      ghost?.remove();
      el.classList.remove("grows");
      if (running === mine) running = null;
    },
  };
  running = mine;
  return async () => {
    for (const a of all) a.play();
    // Cancelled: another one goes on from here.
    await all[0].finished.then(mine.end, () => undefined);
  };
}

/** Once what's drawn now is on the screen. Not forever: a window that's hidden again draws nothing. */
export function painted(): Promise<unknown> {
  const frames = async () => {
    for (let n = 0; n < 3; n++) await new Promise(requestAnimationFrame);
  };
  return Promise.race([frames(), new Promise((done) => setTimeout(done, 400))]);
}
