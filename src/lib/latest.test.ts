import { describe, expect, it } from "vitest";
import { latestOnly, pendingKey } from "./latest";

describe("latestOnly", () => {
  it("only the newest request counts", () => {
    const runs = latestOnly();
    const a = runs.begin();
    const b = runs.begin();
    expect(a()).toBe(false);
    expect(b()).toBe(true);
    runs.cancel();
    expect(b()).toBe(false);
  });
});

describe("pendingKey", () => {
  it("an older request ending late never clears a newer one for the same key", () => {
    const pending = pendingKey();
    const endA = pending.begin("album a");
    expect(pending.has("album a")).toBe(true);
    pending.begin("album b");
    const endAgain = pending.begin("album a");
    // The first lookup for album a comes back now: the second is still out.
    endA();
    expect(pending.has("album a")).toBe(true);
    endAgain();
    expect(pending.has("album a")).toBe(false);
  });

  it("knows only the newest key", () => {
    const pending = pendingKey();
    const end = pending.begin("x");
    pending.begin("y");
    expect(pending.has("x")).toBe(false);
    expect(pending.has("y")).toBe(true);
    end();
    expect(pending.has("y")).toBe(true);
  });
});
