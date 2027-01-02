// What Pickup's window on the desktop shows (src-tauri/src/desktop.rs opens it): the call that rings, else
// the one going on, as the notch has it, and under it what popped up. With nothing left to say about a call
// it lets that go by itself; which pop-ups are up, and for how long, is Rust's.

import { computed, onMounted, onScopeDispose, reactive, ref, watch } from "vue";
import { useCallNotch } from "../calls/useCallNotch";
import { useCallsStore } from "../calls/calls";
import { SEND_ARM_MS } from "../lib/devtools";
import { api, errorMessage, on } from "../lib/ipc";
import type { DesktopShown, PopupPress } from "../types/protocol";

/** A click meant for what was under the window can't answer anything. */
export const ARMED_MS = 500;

/** How long it says why something didn't work. */
const PROBLEM_MS = 8000;

export function useDesktop() {
  const calls = useCallsStore();
  const has = ref<DesktopShown | null>(null);
  /** It goes now: back into the bar, or up over the screen's edge. */
  const leaving = ref<"in" | "up" | null>(null);
  const hidden = computed(() => has.value?.hidden ?? true);
  const problem = ref("");
  /** Asked for once, the first time it's drawn. */
  function pictures(ask: (key: string) => Promise<string | null>) {
    const [asked, there] = [new Set<string>(), reactive(new Map<string, string | null>())];
    return (key: string): string | null => {
      if (key && !asked.has(key)) {
        asked.add(key);
        void ask(key).then((uri) => there.set(key, uri), () => undefined);
      }
      return there.get(key) ?? null;
    };
  }
  const contactPhoto = pictures((name) => api.contactPhoto(name));
  const appIcon = pictures((appId) => api.appIcon(appId));
  const call = useCallNotch(
    () => ({ unlock: false, code: false, drop: false, text: false, track: false }),
    () => null,
    {
      get previewsHidden() {
        return hidden.value;
      },
      contactPhoto,
      notify: (_, text) => (problem.value = text),
    },
    () => !has.value?.call,
  );

  watch(problem, (now, _, gone) => {
    const timer = now && window.setTimeout(() => (problem.value = ""), PROBLEM_MS);
    gone(() => timer && window.clearTimeout(timer));
  });

  // ---- The one that rings ----
  /** Answered or declined here: the phone keeps its notification a while longer. */
  const done = ref<number | null>(null);
  const busy = ref<"answer" | "decline" | "record" | null>(null);
  const armed = ref(false);
  const rings = computed(() => (has.value?.ring?.id === done.value ? null : (has.value?.ring ?? null)));
  let arming: number | undefined;
  watch(
    () => rings.value?.id,
    (id) => {
      // Answered or declined: it stays as it was pressed until there's something else, or it leaves.
      if (id === undefined && has.value?.ring) return;
      busy.value = null;
      problem.value = "";
      armed.value = false;
      window.clearTimeout(arming);
      arming = window.setTimeout(() => (armed.value = true), ARMED_MS);
    },
    { immediate: true },
  );
  async function respond(answer: boolean, record = false) {
    const id = rings.value?.id;
    if (id === undefined || !armed.value || busy.value) return;
    busy.value = record ? "record" : answer ? "answer" : "decline";
    problem.value = "";
    try {
      await api.performAction(id, answer, record);
      done.value = id;
    } catch (e) {
      if (rings.value?.id !== id) return;
      busy.value = null;
      problem.value = errorMessage(e);
    }
  }

  // ---- Which of the two, and when it's through ----
  const says = computed(() => (rings.value ? "rings" : call.decide() === "call" ? "call" : null));
  /** This page has just been loaded and may hear that there's a call before it hears which one. */
  const knows = ref(false);
  const through = computed(() => knows.value && has.value?.call === true && !says.value && !calls.now.calls.some((c) => c.otherApp === null && c.state !== "over"));
  watch(through, (yes) => yes && close());
  /** The same, and with nothing more to say still the last of it, so there's something that can leave. */
  const shows = computed<"rings" | "call" | null>((was) => says.value ?? ((was === "rings" && has.value?.ring) || (was === "call" && through.value) ? was : null));
  const ring = computed(() => (shows.value === "rings" ? (has.value?.ring ?? null) : null));
  /** Changes with every shape of it. */
  const look = computed<string>((was) => (says.value || !was ? `${shows.value} ${ring.value?.id} ${call.shape.value}` : was));
  function close() {
    void api.desktopDismiss().catch(() => undefined);
  }

  /** "Note for this call", with Pickup's keyboard. */
  function note() {
    void api.desktopNote().catch((e) => (problem.value = errorMessage(e)));
  }

  // ---- What popped up ----
  const cards = computed(() => has.value?.cards ?? []);
  /**
   * Half-written replies, by pop-up. They live here and nowhere else until they're sent: Rust only hears
   * that there is one, and leaves it up.
   */
  const drafts = reactive(new Map<number, string>());
  /** Why a press on that one didn't work. */
  const wrong = ref<{ key: number; text: string } | null>(null);
  /** Another one came or went, so what's under the mouse may not be what it was. */
  const settled = ref(false);
  let settling: number | undefined;
  watch(
    () => `${shows.value} ${ring.value?.id} ${has.value?.ask?.id} ${cards.value.map((c) => c.key)}`,
    () => {
      settled.value = false;
      window.clearTimeout(settling);
      settling = window.setTimeout(() => (settled.value = true), ARMED_MS);
    },
    { immediate: true },
  );
  async function tell(key: number, press: PopupPress) {
    wrong.value = null;
    try {
      await api.desktopPress(key, press);
      return true;
    } catch (e) {
      wrong.value = { key, text: errorMessage(e) };
      return false;
    }
  }
  /** A button of one, or its body. */
  async function press(key: number, what: PopupPress) {
    if (!settled.value) return;
    // A reply that was begun goes along, into the conversation.
    if (what.press === "dismiss") what = { ...what, text: drafts.get(key) };
    if ((await tell(key, what)) && what.press === "dismiss") drafts.delete(key);
  }
  function write(key: number, text: string) {
    const had = !!drafts.get(key)?.trim();
    drafts.set(key, text);
    const has = !!text.trim();
    if (had !== has) void api.desktopTyping(key, has).catch(() => undefined);
  }
  /** Send, or Enter. That's typed, so it needn't wait for anything to settle. */
  async function send(key: number) {
    const text = drafts.get(key)?.trim();
    if (!text) return;
    // Not twice, and back in the box if it didn't go.
    drafts.delete(key);
    if (await tell(key, { press: "reply", text })) void keyboard(null);
    else drafts.set(key, text);
  }
  /** The one whose reply box someone is in. Only that needs the keyboard, and `null` gives it back. */
  const writing = ref<number | null>(null);
  async function keyboard(key: number | null) {
    if (writing.value === key) return;
    writing.value = key;
    await api.desktopKeyboard(key !== null).catch(() => undefined);
  }
  // Also when its row goes, or only its box: the screen is shared.
  watch(cards, (now) => {
    if (writing.value !== null && !now.some((c) => c.key === writing.value && c.reply)) void keyboard(null);
  });

  // ---- What an AI tool asks ----
  /** Which one, also while it's covered. */
  const asking = computed(() => has.value?.ask?.id ?? null);
  /** The one uncovered by hand while the screen is shared. */
  const uncovered = ref<number | null>(null);
  /** All of it, and nothing of it while the screen is shared. */
  const ask = computed(() => {
    const it = has.value?.ask ?? null;
    return it && (!hidden.value || uncovered.value === it.id) ? it : null;
  });
  /** The picture of the phone that's on the screen by now. */
  const drawn = ref("");
  const whole = computed(() => !!ask.value && (ask.value.kind !== "phone" || (ask.value.image !== "" && drawn.value === ask.value.image)));
  /** Yes can be pressed: all of it has been there a moment, and nothing above it has moved since. */
  const sure = ref(false);
  /** Counts each time that moment starts again. */
  const clock = ref(0);
  let making: number | undefined;
  watch(
    () => `${ask.value?.id} ${whole.value} ${shows.value} ${look.value} ${!!problem.value}`,
    () => {
      sure.value = false;
      clock.value++;
      window.clearTimeout(making);
      if (whole.value) making = window.setTimeout(() => (sure.value = true), SEND_ARM_MS);
    },
    { immediate: true },
  );
  /** The one that was pressed, and why that didn't work. */
  const answered = ref<number | null>(null);
  const refused = ref("");
  watch(asking, () => (refused.value = ""));
  function uncover() {
    if (settled.value) uncovered.value = asking.value;
  }
  /** `id` is the one the button was drawn for. Never another one, and never twice. */
  async function answer(id: number, yes: boolean) {
    if (asking.value !== id || answered.value === id || !(yes ? sure.value : settled.value)) return;
    answered.value = id;
    refused.value = "";
    try {
      await api.devtoolsConfirm(id, yes);
    } catch (e) {
      if (answered.value === id) answered.value = null;
      if (asking.value === id) refused.value = errorMessage(e);
    }
  }

  const stops: (() => void)[] = [];
  onMounted(async () => {
    stops.push(await on("desktop", (w) => ((has.value = w), (leaving.value = null))));
    stops.push(await on("desktop-leaves", (up) => (leaving.value = up ? "up" : "in")));
    stops.push(await on("screen-share", (s) => has.value && (has.value = { ...has.value, hidden: s.active })));
    await calls.start();
    knows.value = true;
    const now = await api.desktopShowing();
    has.value ??= now;
  });
  onScopeDispose(() => {
    window.clearTimeout(arming);
    window.clearTimeout(settling);
    window.clearTimeout(making);
    for (const stop of stops) stop();
  });

  return { has, leaving, shows, look, ring, hidden, busy, armed, problem, respond, call, note, close, cards, appIcon, drafts, wrong, settled, writing, press, write, send, keyboard, asking, ask, drawn, sure, clock, answered, refused, uncover, answer };
}
