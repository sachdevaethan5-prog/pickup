import { describe, expect, it } from "vitest";
import { WheelFinger, type Touch } from "./wheelFinger";

const SIZE = { width: 440, height: 956 };

/** Turn the wheel at these times (ms), and collect what the finger does until it's at rest. */
function run(turns: { at: number; dx?: number; dy?: number; x?: number; y?: number }[]): (Touch & { at: number })[] {
  const finger = new WheelFinger(() => SIZE);
  const out: (Touch & { at: number })[] = [];
  const todo = [...turns];
  for (let now = 0; now < 5000; now += 16) {
    while (todo[0]?.at <= now) {
      const t = todo.shift()!;
      finger.turn(t.dx ?? 0, t.dy ?? 0, t.x ?? 220, t.y ?? 480, now);
    }
    out.push(...finger.step(now).map((t) => ({ ...t, at: now })));
    if (!todo.length && !finger.active) break;
  }
  expect(finger.active).toBe(false);
  return out;
}
const kinds = (all: Touch[]) => all.map((t) => t.kind).join(" ").replace(/( move)+/g, " moves");

describe("the wheel as a finger", () => {
  it("scrolls one notch: down, up the screen, and off once it stands still", () => {
    const all = run([{ at: 0, dy: 100 }]);
    expect(kinds(all)).toBe("down moves up");
    const [first, last] = [all[0], all.at(-1)!];
    // The notch, and what iOS needs to see it's a scroll.
    expect(first.y - last.y).toBeCloseTo(112, 5);
    expect(last.x).toBe(first.x);
    // It's at rest before it goes up, so the list doesn't roll on.
    expect(last.at - all.at(-2)!.at).toBeGreaterThanOrEqual(100);
  });

  it("is quick: half of a notch within 60 ms", () => {
    const all = run([{ at: 0, dy: 100 }]);
    const soon = all.filter((t) => t.at <= 64).at(-1)!;
    expect(all[0].y - soon.y).toBeGreaterThan(56);
  });

  it("never goes up where it could count as a press, however little it scrolls", () => {
    for (const dy of [1, 4, 12, 30, -1, -8]) {
      const all = run([{ at: 0, dy }]);
      expect(kinds(all)).toBe("down moves up");
      expect(Math.abs(all[1].y - all[0].y)).toBeGreaterThanOrEqual(12);
      expect(Math.abs(all.at(-1)!.y - all[0].y)).toBeGreaterThanOrEqual(12);
    }
  });

  it("stays down from notch to notch", () => {
    const all = run([0, 90, 180, 270].map((at) => ({ at, dy: 60 })));
    expect(kinds(all)).toBe("down moves up");
    expect(all[0].y - all.at(-1)!.y).toBeCloseTo(252, 5);
  });

  it("goes the other way at once, with a new finger, so none goes up where it came down", () => {
    const all = run([{ at: 0, dy: 100 }, { at: 48, dy: -100 }, { at: 96, dx: 100 }]);
    expect(kinds(all)).toBe("down moves up down moves up down moves up");
    expect(all.filter((t) => t.kind === "down").map((t) => t.at)).toEqual([0, 64, 112]);
    let from = all[0];
    for (const t of all) {
      if (t.kind === "down") from = t;
      if (t.kind === "up") expect(Math.hypot(t.x - from.x, t.y - from.y)).toBeGreaterThanOrEqual(12);
    }
  });

  it("still makes it a scroll when the wheel turns back before the finger moved", () => {
    const finger = new WheelFinger(() => SIZE);
    finger.turn(0, 100, 220, 480, 0);
    const all = finger.step(0);
    finger.turn(0, -1, 220, 480, 5);
    for (let now = 16; finger.active && now < 2000; now += 16) all.push(...finger.step(now));
    expect(kinds(all)).toBe("down moves up");
    expect(all.at(-1)!.y - all[0].y).toBeGreaterThanOrEqual(12);
  });

  it("takes a new finger at the edge, and stays away from the edges", () => {
    const all = run([{ at: 0, dy: 1500, x: 2, y: 954 }]);
    expect(kinds(all)).toMatch(/^down moves up( down moves up)+$/);
    for (const t of all) {
      expect(t.x).toBeGreaterThanOrEqual(30);
      expect(t.y).toBeGreaterThanOrEqual(70);
      expect(t.y).toBeLessThanOrEqual(896);
    }
  });

  it("starts in the middle when the mouse is where there's no way to go", () => {
    expect(run([{ at: 0, dy: 100, y: 80 }])[0].y).toBe(483);
    expect(run([{ at: 0, dy: 100, y: 800 }])[0].y).toBe(800);
  });

  it("goes sideways for a sideways wheel, and only one way at a time", () => {
    const all = run([{ at: 0, dx: 100, dy: 7 }]);
    expect(all[0].x - all.at(-1)!.x).toBeCloseTo(112, 5);
    expect(all.at(-1)!.y).toBe(all[0].y);
  });

  it("lets go when told to", () => {
    const finger = new WheelFinger(() => SIZE);
    expect(finger.stop()).toEqual([]);
    finger.turn(0, 300, 220, 480, 0);
    finger.step(0);
    finger.step(16);
    expect(kinds(finger.stop())).toBe("up");
    expect(finger.active).toBe(false);
    expect(finger.step(32)).toEqual([]);
    // It only just came down: going up right there would press what's under it.
    finger.turn(0, 300, 220, 480, 40);
    const [down] = finger.step(48);
    const all = finger.stop();
    expect(kinds(all)).toBe("move up");
    expect(Math.abs(all[1].y - down.y)).toBeGreaterThanOrEqual(12);
  });
});
