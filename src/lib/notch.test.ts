import { describe, expect, it } from "vitest";
import { dropLine, notchShow } from "./notch";
import type { TugboatIncoming } from "../types/protocol";

const file = (name: string, received: number, size: number, done = false) => ({ id: name, name, received, size, done, path: null }) as unknown as TugboatIncoming;

describe("notchShow", () => {
  it("shows the most urgent thing only", () => {
    const now = { unlock: true, code: true, drop: true, text: true, track: true };
    expect(notchShow(now)).toBe("unlock");
    expect(notchShow({ ...now, unlock: false })).toBe("code");
    expect(notchShow({ ...now, unlock: false, code: false })).toBe("drop");
    expect(notchShow({ ...now, unlock: false, code: false, drop: false })).toBe("text");
    expect(notchShow({ unlock: false, code: false, drop: false, text: false, track: true })).toBe("track");
    expect(notchShow({ unlock: false, code: false, drop: false, text: false, track: false })).toBe("rest");
  });
});

describe("dropLine", () => {
  const idle = { receiving: false, sending: false, incoming: [], phone: "iPhone" };
  it("says nothing while nothing moves, an abandoned upload included", () => {
    expect(dropLine(idle)).toBeNull();
    expect(dropLine({ ...idle, incoming: [file("a.jpg", 10, 100)] })).toBeNull();
  });
  it("names the file arriving, and adds several together", () => {
    const one = [file("a.jpg", 25, 100), file("old.jpg", 5, 5, true)];
    expect(dropLine({ ...idle, receiving: true, incoming: one })).toEqual({ text: "a.jpg", percent: 25 });
    expect(dropLine({ ...idle, receiving: true, incoming: [...one, file("b.jpg", 75, 100)] })).toEqual({ text: "2 files", percent: 50 });
  });
  it("has no number for files going to the phone", () => {
    expect(dropLine({ ...idle, sending: true })).toEqual({ text: "Sending to your iPhone", percent: null });
  });
});
