import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createPinia, setActivePinia } from "pinia";
import { useDevToolsStore } from "../stores/devtools";
import { QUIET } from "./keyGuard";

// A window with the phone's keys behind it, or a card's. Whatever gets through is what they'd act on.
// It has to be there before the guard is.
const page = vi.hoisted(() => (globalThis.window = new EventTarget() as Window & typeof globalThis));
let got: string[] = [];
const press = (key: string, more: { type?: string; repeat?: boolean } = {}) => {
  const e = Object.assign(new Event(more.type ?? "keydown", { cancelable: true }), { key, repeat: !!more.repeat });
  page.dispatchEvent(e);
  return e;
};
vi.useFakeTimers();
page.addEventListener("keydown", (e) => got.push((e as KeyboardEvent).key));

describe("the keyboard between the phone and an AI tool's card", () => {
  let store: ReturnType<typeof useDevToolsStore>;
  beforeEach(() => {
    setActivePinia(createPinia());
    store = useDevToolsStore();
    vi.advanceTimersByTime(QUIET);
    press("Shift");
    got = [];
  });
  afterEach(() => void (store.confirm = null));
  const card = (id: number) => (store.confirm = { id } as typeof store.confirm);

  it("lets nothing that was being typed to the phone press a button on the card", () => {
    press("h");
    expect(got).toEqual(["h"]);
    card(1);
    // On and on, for longer than "Do it" stays disabled, and right onto it.
    for (const key of [..."i, on my way", "Tab", "Enter", "Tab", " ", "Enter"]) {
      vi.advanceTimersByTime(QUIET - 200);
      expect(press(key).defaultPrevented).toBe(true);
      press(key, { type: "keyup" });
    }
    expect(got).toEqual(["h"]);
    // They stopped, saw the card, and answer it.
    vi.advanceTimersByTime(QUIET);
    expect(press("Tab").defaultPrevented).toBe(false);
    press("Enter");
    expect(got).toEqual(["h", "Tab", "Enter"]);
  });

  it("never takes a key that's held for an answer", () => {
    press("Enter");
    card(1);
    vi.advanceTimersByTime(QUIET * 2);
    for (let i = 0; i < 20; i++) {
      press("Enter", { repeat: true });
      vi.advanceTimersByTime(33);
    }
    press("Enter", { type: "keyup" });
    expect(got).toEqual(["Enter"]);
  });

  it("types nothing of the answer on the phone", () => {
    card(1);
    vi.advanceTimersByTime(QUIET);
    press("Enter");
    store.confirm = null;
    press("Enter", { repeat: true });
    press("Enter", { type: "keyup" });
    press("Enter");
    expect(got).toEqual(["Enter"]);
    vi.advanceTimersByTime(QUIET);
    press("a");
    expect(got).toEqual(["Enter", "a"]);
  });

  it("starts again with the next card, and when the card gets the window to the front", () => {
    card(1);
    vi.advanceTimersByTime(QUIET);
    press("Enter");
    card(2);
    press("Enter");
    expect(got).toEqual(["Enter"]);
    vi.advanceTimersByTime(QUIET);
    page.dispatchEvent(new Event("focus"));
    press("Enter");
    expect(got).toEqual(["Enter"]);
  });
});
