import { describe, expect, it } from "vitest";
import { spots } from "./threadRuns";

const at = (time: string, out = false) => ({ at: new Date(`2026-10-05T${time}:00`), out });
const now = new Date("2026-10-05T20:00:00");

describe("how bubbles sit together", () => {
  it("closes up one person's messages and starts a new run for the other", () => {
    const s = spots([at("12:00"), at("12:01"), at("12:02", true)], 0, now);
    expect(s.map((x) => [x.first, x.last])).toEqual([
      [true, false],
      [false, true],
      [true, true],
    ]);
  });

  it("heads the thread, a long pause and a new day with a time, and nothing else", () => {
    const yesterday = { at: new Date("2026-10-04T23:50:00"), out: false };
    const s = spots([yesterday, at("00:05"), at("00:30"), at("02:00")], 0, now);
    expect(s.map((x) => x.stamp?.split(" ")[0] ?? null)).toEqual(["Yesterday", "Today", null, "Today"]);
    expect(s[3].first).toBe(true); // a heading always breaks the run
  });

  it("judges the first one shown against the hidden one before it", () => {
    expect(spots([at("12:00"), at("12:01")], 1, now)).toEqual([{ stamp: null, first: false, last: true }]);
    expect(spots([], 0, now)).toEqual([]);
  });
});
