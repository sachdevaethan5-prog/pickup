import { beforeEach, describe, expect, it, vi } from "vitest";
import type { AirPairing } from "../types/protocol";

const calls: string[] = [];
let heard: ((s: AirPairing) => void) | null = null;
let listening: (() => void) | null = null;
let refuse = "";

vi.mock("./ipc", () => ({
  api: {
    airPairStart: vi.fn(async () => {
      calls.push("start");
      if (refuse) throw refuse;
    }),
    airPairStop: vi.fn(async () => void calls.push("stop")),
  },
  on: vi.fn((_event: string, fn: (s: AirPairing) => void) => {
    calls.push("listen");
    heard = fn;
    return new Promise((ready) => {
      listening = () => ready(() => void calls.push("unlisten"));
    });
  }),
  errorMessage: String,
}));

const { airPair, spaced, wrongCode } = await import("./airPair");
const settle = () => new Promise((r) => setTimeout(r, 0));

describe("pairing without a cable", () => {
  let shown: AirPairing[];
  beforeEach(() => {
    calls.length = 0;
    shown = [];
    refuse = "";
  });

  it("starts once it can hear what happens, and shows each step", async () => {
    airPair((s) => shown.push(s));
    await settle();
    expect(calls).toEqual(["listen"]);
    listening!();
    await settle();
    expect(calls).toEqual(["listen", "start"]);
    heard!({ state: "code", code: "482913" });
    expect(shown).toEqual([{ state: "code", code: "482913" }]);
  });

  it("closing it stops it, and nothing shows after", async () => {
    const stop = airPair((s) => shown.push(s));
    listening!();
    await settle();
    stop();
    heard!({ state: "code", code: "482913" });
    expect(calls).toEqual(["listen", "start", "unlisten", "stop"]);
    expect(shown).toEqual([]);
  });

  it("closed before it began, it never begins", async () => {
    const stop = airPair((s) => shown.push(s));
    stop();
    listening!();
    await settle();
    expect(calls).not.toContain("start");
    expect(calls).toContain("unlisten");
  });

  it("says why it couldn't start", async () => {
    refuse = "Only Pickup's own window can do that.";
    airPair((s) => shown.push(s));
    listening!();
    await settle();
    expect(shown).toEqual([{ state: "stopped", why: refuse }]);
  });

  it("words", () => {
    expect(spaced("482913")).toBe("482 913");
    expect(wrongCode(0, "DESK")).toBe("");
    expect(wrongCode(1, "DESK")).toBe("That was the wrong code. Tap DESK again to get a new one.");
    expect(wrongCode(2, "DESK")).toBe("Wrong again. Tap DESK for a new code. This is the last try.");
  });
});
