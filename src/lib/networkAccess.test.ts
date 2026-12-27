import { describe, expect, it } from "vitest";
import { accessWords, UNKNOWN_PUBLISHER, type AccessFor, type AccessStep, type NetworkAccess } from "./networkAccess";

const base: NetworkAccess = { needed: true, rule: false, private: false, network: "Orchard House", admin: true };
const STEPS: AccessStep[] = ["asking", "waiting", "declined", "failed"];
const all = (a: NetworkAccess, step: AccessStep, what: AccessFor) => {
  const w = accessWords(a, step, what);
  return [w.title, w.body, ...w.next, w.button].join(" ");
};

describe("the card that asks before Windows does", () => {
  it("says what one press does, and only what is still missing", () => {
    expect(accessWords(base, "asking", "drop").next[0]).toBe("One press lets devices on this Wi-Fi reach Pickup and makes it a home network (Private) in Windows.");
    expect(accessWords({ ...base, private: true }, "asking", "drop").next[0]).toBe("One press lets devices on this Wi-Fi reach Pickup.");
    expect(accessWords({ ...base, rule: true }, "asking", "drop").next[0]).toBe("One press makes this Wi-Fi a home network (Private) in Windows.");
  });

  it("says what Windows shows next, and that it may not know the publisher", () => {
    const w = accessWords(base, "asking", "drop");
    expect(w.next[1]).toContain("Press Yes");
    expect(w.next).toContain(UNKNOWN_PUBLISHER);
    expect(accessWords(base, "waiting", "drop").next).toContain(UNKNOWN_PUBLISHER);
  });

  it("an account that isn't an administrator hears that somebody has to type a password", () => {
    const user = { ...base, admin: false };
    expect(all(user, "asking", "drop")).toContain("administrator's password");
    expect(all(user, "asking", "drop")).not.toContain("Press Yes");
    expect(accessWords(user, "waiting", "pair").title).toBe("Windows wants a password");
    expect(accessWords(base, "waiting", "pair").title).toBe("Press Yes in Windows' box");
  });

  it("Drop is for any phone, pairing for an iPhone", () => {
    expect(accessWords(base, "asking", "drop").title).toBe("Let your phone reach this PC");
    expect(accessWords(base, "asking", "pair").title).toBe("Let your iPhone reach this PC");
    expect(all(base, "declined", "pair")).toContain("your iPhone still can't reach this PC");
  });

  it("only waits while Windows has its box up, and only offers Windows' settings after a failure", () => {
    for (const step of STEPS) {
      const w = accessWords(base, step, "drop");
      expect(w.waiting, step).toBe(step === "waiting");
      expect(w.settings, step).toBe(step === "failed");
      expect(w.button, step).not.toBe("");
    }
  });

  it("has no dashes and never sounds like an alarm", () => {
    for (const step of STEPS)
      for (const what of ["drop", "pair"] as const)
        for (const admin of [true, false]) {
          const text = all({ ...base, admin }, step, what);
          expect(text, `${step} ${what}`).not.toMatch(/[\u2013\u2014]|warning|danger|error|!/i);
        }
  });
});
