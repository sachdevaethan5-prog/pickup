import { describe, expect, it } from "vitest";
import type { LiveState } from "./livePhone";
import { BAR_ZONE, FIRST_USE, MIN_SHORT, STAGE, barShown, cornerShare, firstUse, fitWindow, liveWords, normalWindow, pageKey, stageFit, toPhone, turnWindow, windowKey } from "./liveLook";

const STATES: LiveState[] = ["off", "starting", "live", "locked", "faceId", "unreachable", "notPaired", "noTools", "lost", "busy", "inUse", "noVideo", "noPicture", "hidden", "paused"];

describe("the sentence for each state", () => {
  it("says nothing over a live picture or before anything started, and something everywhere else", () => {
    expect(liveWords("live")).toBeNull();
    expect(liveWords("off")).toBeNull();
    for (const state of STATES.filter((s) => s !== "live" && s !== "off")) {
      const words = liveWords(state);
      expect(words?.title, state).toBeTruthy();
      expect(words?.body, state).toBeTruthy();
    }
  });

  it("names what to do", () => {
    expect(liveWords("locked")?.title).toBe("Unlock your iPhone");
    expect(liveWords("faceId")?.title).toBe("Look at your iPhone");
    expect(liveWords("notPaired")).toMatchObject({ body: "Pair it once in Settings, under AI tools.", action: { does: "settings" } });
    expect(liveWords("unreachable")?.action).toEqual({ label: "Try again", does: "start" });
    expect(liveWords("inUse")?.title).toBe("Your iPhone is busy");
    expect(liveWords("inUse", true)?.title).toBe("Your iPhone is on a call");
    expect(liveWords("locked", true)?.title).toBe("Unlock your iPhone");
    expect(liveWords("paused")?.action).toEqual({ label: "Go on", does: "start" });
  });

  it("covers the picture only while the screen is shared, with a way to show it anyway", () => {
    expect(liveWords("hidden")).toMatchObject({ covered: true, action: { does: "showAnyway" } });
    expect(STATES.filter((s) => liveWords(s)?.covered)).toEqual(["hidden"]);
  });

  it("doesn't offer a button where the phone or Pickup has to do it", () => {
    for (const state of ["starting", "locked", "faceId", "lost"] as const) expect(liveWords(state)?.action, state).toBeUndefined();
  });

  it("is written without long dashes", () => {
    const all = [...STATES.flatMap((s) => [liveWords(s)?.title, liveWords(s)?.body, liveWords(s)?.action?.label]), FIRST_USE.title, ...FIRST_USE.points, ...firstUse(true).points];
    for (const text of all) expect(text ?? "").not.toMatch(/[\u2013\u2014]/);
  });

  it("says before the first use what closing means where the phone is", () => {
    expect(FIRST_USE.points[1]).toContain("close this window");
    expect(firstUse(true).points[1]).toContain("leave this page");
    expect(firstUse(true).points[2]).toBe("Keys go to the iPhone once you click it. F6 steps out again.");
  });
});

describe("when Pickup's bar shows", () => {
  const live = { state: "live" as LiveState, y: 300, dragging: false, overBar: false, focusInBar: false, hint: false };

  it("stays out of a picture that's being used", () => {
    expect(barShown(live)).toBe(false);
    expect(barShown({ ...live, y: null })).toBe(false);
    expect(barShown({ ...live, y: BAR_ZONE })).toBe(false);
  });

  it("comes down at the top edge, on the bar itself, with the keyboard in it and for its hint", () => {
    expect(barShown({ ...live, y: 0 })).toBe(true);
    expect(barShown({ ...live, y: BAR_ZONE - 1 })).toBe(true);
    expect(barShown({ ...live, overBar: true })).toBe(true);
    expect(barShown({ ...live, focusInBar: true })).toBe(true);
    expect(barShown({ ...live, hint: true })).toBe(true);
  });

  it("doesn't drop into a drag that reaches the top", () => {
    expect(barShown({ ...live, y: 5, dragging: true })).toBe(false);
  });

  it("stays while there is no live picture, so the window can be moved and closed", () => {
    for (const state of STATES.filter((s) => s !== "live")) expect(barShown({ ...live, state }), state).toBe(true);
  });
});

describe("the window's own keys", () => {
  const k = (key: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) =>
    windowKey({ key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods });
  const ctrl = { ctrlKey: true };

  it("keeps Home, the app switcher, Spotlight and the window's size", () => {
    expect(k("1", ctrl)).toEqual({ press: "home" });
    expect(k("2", ctrl)).toEqual({ press: "switcher" });
    expect(k("3", ctrl)).toEqual({ press: "spotlight" });
    expect(k("+", ctrl)).toEqual({ zoom: 1 });
    expect(k("=", ctrl)).toEqual({ zoom: 1 });
    expect(k("-", ctrl)).toEqual({ zoom: -1 });
    expect(k("0", ctrl)).toEqual({ zoom: 0 });
  });

  it("keeps F6 for the bar and the paste keys for this PC's clipboard", () => {
    expect(k("F6")).toBe("bar");
    expect(k("v", ctrl)).toBe("paste");
    expect(k("Insert", { shiftKey: true })).toBe("paste");
  });

  it("leaves everything else to the phone", () => {
    expect(k("1")).toBeNull();
    expect(k("a")).toBeNull();
    expect(k("Escape")).toBeNull();
    expect(k("Tab")).toBeNull();
    expect(k("a", ctrl)).toBeNull();
    expect(k("c", ctrl)).toBeNull();
    expect(k("ArrowLeft", { altKey: true })).toBeNull();
    expect(k("1", { ctrlKey: true, altKey: true })).toBeNull();
  });
});

describe("Pickup's own keys on the iPhone page", () => {
  const k = (key: string, mods: Partial<Record<"ctrlKey" | "altKey" | "shiftKey" | "metaKey", boolean>> = {}) =>
    pageKey({ key, ctrlKey: false, altKey: false, shiftKey: false, metaKey: false, ...mods });

  it("keeps search, Settings and copying the newest code", () => {
    expect(k("k", { ctrlKey: true })).toBe(true);
    expect(k("K", { ctrlKey: true })).toBe(true);
    expect(k(",", { ctrlKey: true })).toBe(true);
    expect(k("C", { ctrlKey: true, shiftKey: true })).toBe(true);
  });

  it("leaves the rest to the phone", () => {
    expect(k("k")).toBe(false);
    expect(k("c", { ctrlKey: true })).toBe(false);
    expect(k("n", { ctrlKey: true })).toBe(false);
    expect(k("k", { ctrlKey: true, altKey: true })).toBe(false);
  });
});

describe("the phone on its page", () => {
  const phone = { width: 400, height: 800 };
  const turned = { width: 800, height: 400 };
  const around = { w: 2 * STAGE.pad + 2 * STAGE.frame, h: STAGE.stalk + 2 * STAGE.frame + STAGE.pad };

  it("stands as tall as the page, with its buttons beside it", () => {
    const fit = stageFit({ width: 848, height: 851 }, phone);
    expect(fit).toEqual({ width: (851 - around.h) / 2 + 0.5, height: 851 - around.h, beside: true });
  });

  it("lies as wide as the page when it's turned, with its buttons under it", () => {
    const fit = stageFit({ width: 848, height: 851 }, turned);
    expect(fit).toEqual({ width: 848 - around.w, height: (848 - around.w) / 2, beside: false });
  });

  it("keeps the buttons beside an upright phone on a narrow page, while that shows more of it", () => {
    // The main window at 175%: about 376 by 466.
    const fit = stageFit({ width: 376, height: 466 }, phone);
    expect(fit.beside).toBe(true);
    expect(fit.height).toBe(Math.floor((376 - around.w - STAGE.gap - STAGE.side) * 2));
    expect(stageFit({ width: 300, height: 700 }, phone).beside).toBe(false);
  });

  it("is never bigger than its room, and never less than nothing", () => {
    for (const stage of [{ width: 708, height: 551 }, { width: 1348, height: 951 }, { width: 376, height: 466 }]) {
      for (const p of [phone, turned]) {
        const fit = stageFit(stage, p);
        const w = fit.width + around.w + (fit.beside ? STAGE.gap + STAGE.side : 0);
        const h = fit.height + around.h + (fit.beside ? 0 : STAGE.gap + STAGE.row);
        expect(w, JSON.stringify([stage, p])).toBeLessThanOrEqual(stage.width + 1);
        expect(h, JSON.stringify([stage, p])).toBeLessThanOrEqual(stage.height);
      }
    }
    expect(stageFit({ width: 0, height: 0 }, phone)).toEqual({ width: 0, height: 0, beside: true });
  });
});

describe("where a click lands on the phone", () => {
  const phone = { width: 400, height: 800 };

  it("is the same spot at any window size", () => {
    expect(toPhone(100, 200, { width: 200, height: 400 }, phone)).toEqual({ x: 0.5, y: 0.5, inside: true });
    expect(toPhone(300, 200, { width: 400, height: 800 }, phone)).toEqual({ x: 0.75, y: 0.25, inside: true });
    expect(toPhone(260, 520, { width: 260, height: 520 }, phone)).toEqual({ x: 1, y: 1, inside: true });
  });

  it("follows a phone that's turned", () => {
    const turned = { width: 800, height: 400 };
    expect(toPhone(300, 50, { width: 400, height: 200 }, turned)).toEqual({ x: 0.75, y: 0.25, inside: true });
    // Mid turn, the window still stands: the picture lies across its middle.
    expect(toPhone(100, 200, { width: 200, height: 400 }, turned)).toEqual({ x: 0.5, y: 0.5, inside: true });
    expect(toPhone(100, 20, { width: 200, height: 400 }, turned)).toMatchObject({ y: 0, inside: false });
  });

  it("knows beside the picture from on it, and keeps a finger at the nearest edge", () => {
    const box = { width: 300, height: 400 };
    expect(toPhone(50, 0, box, phone)).toEqual({ x: 0, y: 0, inside: true });
    expect(toPhone(25, 100, box, phone)).toEqual({ x: 0, y: 0.25, inside: false });
    expect(toPhone(900, 900, box, phone)).toEqual({ x: 1, y: 1, inside: false });
    expect(toPhone(10, 10, { width: 0, height: 0 }, phone).inside).toBe(false);
  });
});

describe("the window's shape", () => {
  const phone = { width: 400, height: 800 };
  const turned = { width: 800, height: 400 };
  const room = { left: 0, top: 0, width: 1920, height: 1040 };

  it("is always the phone's, between the smallest and what the screen has room for", () => {
    expect(fitWindow(300, phone, room)).toEqual({ width: 300, height: 600 });
    expect(fitWindow(100, phone, room)).toEqual({ width: MIN_SHORT, height: MIN_SHORT * 2 });
    expect(fitWindow(5000, phone, room)).toEqual({ width: 520, height: 1040 });
    expect(fitWindow(100, turned, room)).toEqual({ width: MIN_SHORT * 2, height: MIN_SHORT });
    expect(normalWindow(phone, room)).toEqual({ width: 400, height: 800 });
    expect(normalWindow(phone, { width: 1366, height: 728 })).toEqual({ width: 327, height: 654 });
  });

  it("turns around its own middle and comes back", () => {
    const lying = turnWindow({ left: 600, top: 100, width: 400, height: 800 }, turned, room);
    expect(lying).toEqual({ left: 400, top: 300, width: 800, height: 400 });
    expect(turnWindow(lying, phone, room)).toEqual({ left: 600, top: 100, width: 400, height: 800 });
  });

  it("doesn't leave the screen when it turns at the edge", () => {
    expect(turnWindow({ left: 1500, top: 100, width: 400, height: 800 }, turned, room)).toEqual({ left: 1120, top: 300, width: 800, height: 400 });
    // A screen that starts elsewhere (a second monitor to the left).
    expect(turnWindow({ left: -1900, top: 0, width: 400, height: 800 }, turned, { ...room, left: -1920 })).toMatchObject({ left: -1920 });
  });

  it("rounds its corners like the phone's own screen", () => {
    expect(cornerShare({ width: 393, height: 852 })).toBeCloseTo(55 / 393);
    expect(cornerShare({ width: 852, height: 393 })).toBeCloseTo(55 / 393);
    expect(cornerShare({ width: 375, height: 667 })).toBeCloseTo(8 / 375);
    expect(cornerShare({ width: 500, height: 1100 })).toBeCloseTo(0.145);
  });
});
