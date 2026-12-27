// The call in the notch: which one, small or open, the 20 seconds it says why it isn't recording, the 8 a
// result stays, the note, and the presses.

import { computed, onScopeDispose, reactive, ref, shallowRef, watch } from "vue";
import { useNow } from "../lib/useNow";
import type { notchShow } from "../lib/notch";
import { CODE_MS, current, DEAF_MS, ENDED_MS, HAND, isLive, phase, QUIET_MS, RESULT_MS, strip, talkedFor, unnamed, who, withCall, type Around, type Hand, type Hold, type Phase, type StripButton } from "./callNotch";
import { useCallsStore, type CallPress } from "./calls";

type Now = Parameters<typeof notchShow>[0];
/** Typing goes to disk this long after the last key. */
const NOTE_MS = 400;

/** Where Pickup's window and the call window keep what you did with a call. */
const SHARED = "tug.calls";

export type CallNotch = ReturnType<typeof useCallNotch>;

export function useCallNotch(
  happening: () => Now,
  codeKey: () => string | null,
  /** The app's store, or as much of it as the call window has. */
  tug: { readonly previewsHidden: boolean; contactPhoto(name: string): string | null; notify(kind: "error", text: string): void },
  /** The other window has the call: this one lets it go, and its timers rest. */
  elsewhere: () => boolean = () => false,
) {
  const rust = useCallsStore();

  const hands = reactive(new Map<string, Hand>());
  const hand = (uuid: string): Hand => hands.get(uuid) ?? HAND;
  const setHand = (uuid: string, to: Partial<Hand>) => {
    hands.set(uuid, { ...hand(uuid), ...to });
    share();
  };
  /** Results you have seen or put away, as "uuid phase". */
  const gone = ref(new Set<string>());
  const key = (uuid: string, at: Phase) => `${uuid} ${at}`;
  function share() {
    const there = (uuid: string) => rust.now.calls.some((c) => c.uuid === uuid);
    const what = { hands: [...hands].filter(([uuid]) => there(uuid)), gone: [...gone.value].filter((k) => there(k.split(" ")[0])) };
    localStorage.setItem(SHARED, JSON.stringify(what));
  }
  /** What was done in the other window, which leaves the call to this one in the same shape. */
  function take(saved: string | null) {
    if (!saved) return;
    const from = JSON.parse(saved) as { hands: [string, Hand][]; gone: string[] };
    for (const [uuid, to] of from.hands) hands.set(uuid, to);
    gone.value = new Set([...gone.value, ...from.gone]);
  }
  take(localStorage.getItem(SHARED));
  const onShared = (e: StorageEvent) => e.key === SHARED && take(e.newValue);
  window.addEventListener("storage", onShared);

  const around = computed<Around>(() => {
    const { crm, canPlayHere, calls } = rust.now;
    return { crm, canPlayHere, two: calls.filter((c) => c.state === "talking" && c.otherApp === null).length > 1 };
  });
  const call = computed(() =>
    current(rust.now.calls, (c) => {
      const at = phase(c, around.value);
      return at !== null && !gone.value.has(key(c.uuid, at));
    }),
  );
  const at = computed(() => call.value && phase(call.value, around.value));
  const live = computed(() => {
    const [c, p] = [call.value, at.value];
    if (!c || !p) return null;
    const shown = tug.previewsHidden ? unnamed(c) : c;
    return { call: c, phase: p, who: who(c), strip: strip(shown, p, hand(c.uuid), around.value), two: around.value.two, crm: around.value.crm, open: hand(c.uuid).open };
  });
  // What it shows, kept while it goes back up so it leaves with its content still in it.
  const view = shallowRef(live.value);
  watch(live, (x) => x && (view.value = x), { flush: "sync" });
  // One you just dialed here comes up open and stays that way.
  watch(
    () => call.value?.state === "dialing" && call.value.uuid,
    (uuid) => uuid && rust.wasDialed() && setHand(uuid, { open: true }),
    { flush: "sync" },
  );

  // ---- Its place among the other things in the notch ----
  const seenCodes = ref(new Set<string>());
  const hold = computed<Hold>(() => (!live.value ? null : live.value.open ? "open" : live.value.strip?.question || !isLive(live.value.phase) ? "asks" : "quiet"));
  function decide() {
    const now = happening();
    const seen = codeKey();
    const held = elsewhere() ? null : hold.value;
    return withCall({ ...now, code: now.code && !(held && seen && seenCodes.value.has(seen)) }, held);
  }
  const showing = computed(decide);
  const visible = computed(() => showing.value === "call");

  /** Runs `then` once `on` has held for `ms`. */
  function after(on: () => unknown, ms: number, then: () => void) {
    let timer: number | undefined;
    watch(
      on,
      (yes) => {
        window.clearTimeout(timer);
        if (yes) timer = window.setTimeout(then, ms);
      },
      { immediate: true },
    );
    onScopeDispose(() => window.clearTimeout(timer));
  }
  after(
    () => showing.value === "code" && hold.value && codeKey(),
    CODE_MS,
    () => (seenCodes.value = new Set([...seenCodes.value, codeKey() ?? ""])),
  );

  // ---- Why it isn't recording, and what comes after a call ----
  after(
    () => {
      const l = visible.value && live.value;
      return l && l.phase === "call" && l.strip?.question && !l.call.asks && l.call.uuid;
    },
    QUIET_MS,
    () => call.value && setHand(call.value.uuid, { quiet: true }),
  );
  const pointed = ref(false);
  const typing = ref(false);
  const resting = () => visible.value && !pointed.value && !typing.value && live.value;
  const result = (l: NonNullable<typeof live.value>) => key(l.call.uuid, l.phase);
  after(
    () => {
      const l = resting();
      return l && !isLive(l.phase) && l.phase !== "ended" && result(l);
    },
    RESULT_MS,
    close,
  );
  after(
    () => {
      const l = resting();
      return l && l.phase === "ended" && result(l);
    },
    ENDED_MS,
    close,
  );
  /** Put the result away. */
  function close() {
    const l = live.value;
    if (!l) return;
    pointed.value = typing.value = false;
    gone.value = new Set([...gone.value, key(l.call.uuid, l.phase)]);
    // Whatever comes after this one starts small.
    setHand(l.call.uuid, { open: false });
  }

  // ---- The note: saved while you type, whatever is in it when the call ends goes along ----
  const draft = ref("");
  let noteTimer: number | undefined;
  let noteFor: string | null = null;
  watch(
    () => live.value?.call.uuid,
    (uuid) => {
      if (!uuid) return;
      sendNote();
      draft.value = live.value?.call.note ?? "";
    },
    { flush: "sync" },
  );
  function sendNote() {
    window.clearTimeout(noteTimer);
    const uuid = noteFor;
    noteFor = null;
    if (uuid) void rust.note(uuid, draft.value).then(complain);
  }
  function type(text: string) {
    draft.value = text;
    const l = live.value;
    if (!l || !isLive(l.phase)) return;
    noteFor = l.call.uuid;
    window.clearTimeout(noteTimer);
    noteTimer = window.setTimeout(sendNote, NOTE_MS);
  }
  watch(at, (now, was) => was && isLive(was) && !(now && isLive(now)) && sendNote(), { flush: "sync" });

  // ---- Presses ----
  function complain(wrong: string | null) {
    if (wrong) tug.notify("error", wrong);
  }
  async function press(what: CallPress, uuid = call.value?.uuid) {
    if (uuid) complain(await rust.press(what, uuid));
  }
  let changed = 0;
  watch(
    () => live.value && `${live.value.call.uuid} ${live.value.strip?.title} ${live.value.strip?.question} ${live.value.strip?.buttons}`,
    () => (changed = performance.now()),
    { flush: "sync" },
  );
  function strike(button: StripButton) {
    if (!call.value || performance.now() - changed < DEAF_MS) return;
    // Why it doesn't work this time is worth saying again.
    setHand(call.value.uuid, { quiet: false });
    void press(({ stop: "stop", cancel: "stop", no: "stop", record: "record", again: "record" } as const)[button]);
  }
  /** Its sound to this PC, or to the iPhone. */
  function here(on: boolean) {
    const c = call.value;
    if (!c || c.here === on) return;
    void rust.here(c.uuid, on).then(complain);
  }
  /** Whether they hear you. */
  function mute() {
    const c = call.value;
    if (c) void rust.mute(c.uuid, !c.muted).then(complain);
  }
  /** Small or open. */
  function open(to: boolean) {
    if (live.value) setHand(live.value.call.uuid, { open: to });
  }

  // ---- The time ----
  const ticking = () => visible.value && live.value?.phase === "call" && live.value.call.state !== "unknown" && live.value.call.connectedAt !== null;
  const now = useNow(ticking, 1000);
  const seconds = computed(() => view.value && talkedFor(view.value.call, now.value));

  onScopeDispose(() => {
    window.removeEventListener("storage", onShared);
    sendNote();
  });

  return {
    app: tug,
    decide,
    view,
    seconds,
    draft,
    /** Changes with every shape, so the notch grows from one to the next. */
    shape: computed(() => (live.value ? `${live.value.open} ${live.value.phase} ${live.value.strip?.question === true} ${live.value.strip?.title} ${live.value.strip?.buttons} ${live.value.call.muted} ${live.value.call.here}` : "")),
    /** Read out when it changes. */
    spoken: computed(() => (live.value ? `${live.value.strip?.title ?? (live.value.phase === "calling" ? "Calling" : live.value.phase === "call" ? "On a call" : "Call ended")}. ${tug.previewsHidden ? "" : live.value.who.name}` : "")),
    strike,
    open,
    close,
    type,
    here,
    mute,
    end: () => press("end"),
    openCrm: () => void press("open_crm"),
    point: (on: boolean) => (pointed.value = on),
    typing: (on: boolean) => {
      typing.value = on;
      if (!on) sendNote();
    },
  };
}
