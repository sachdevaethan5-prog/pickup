<script setup lang="ts">
// Pickup on the desktop: a column that hangs from the top edge of the screen. A call as the notch has it,
// then what an AI tool asks (Ask.vue), then one line about what was just pressed, then what popped up
// (Popups.vue). The window is cut to what's drawn, so this says how big that is whenever it changes. What it shows is decided in `useDesktop`.
// It has the colours of the bar it comes out of, not the notch's in Pickup's own window (`gray.css`).
import { computed, nextTick, onMounted, onScopeDispose, ref, watch } from "vue";
import { Check } from "lucide-vue-next";
import CallNotch from "../calls/CallNotch.vue";
import RingingCard from "../calls/RingingCard.vue";
import { cleanName } from "../lib/format";
import { api } from "../lib/ipc";
import type { DesktopPlaced } from "../types/protocol";
import Ask from "./Ask.vue";
import Popups from "./Popups.vue";
import { BAR, both, boxOf, comes, grows, painted, slides, still, type Box, type DesktopRoom } from "./motion";
import { useDesktop } from "./useDesktop";

/** The open card folds this long after the mouse has left it. */
const FOLD_MS = 6000;
/** The mouse has to move this far to drag it. */
const DRAG_PX = 5;
/** The window only gets smaller once nothing in it has moved for this long. */
const SETTLED_MS = 240;
/** As round as the shapes' corners. */
const ROUND = 8;
/** Room around the shapes for a spring that goes a little too far. */
const SWINGS = 10;

const win = useDesktop();
const { leaving, shows, ring, hidden, busy, problem, call, cards } = win;
const frame = ref<HTMLElement | null>(null);
const floats = ref(false);
/** Hangs on the right side, so what's narrower ends there too. */
const right = ref(false);
/** How high it may be, once it's higher than that. */
const most = ref<number | null>(null);
/** Hidden until the window is up, so it drops in where it can be seen. */
const up = ref(false);
/** How wide the bar is that it comes out of. */
let bar: number | null = null;
/** Something moves, so the window is a little bigger than its shapes. */
let moving = 0;
/** How big the first shape was when it was last measured. */
let last: Box | null = null;

const line = computed(() => cards.value.find((c) => c.what === "line" || c.what === "busy") ?? null);
/** What's around the name in it, which is cut when it's long and not the words after it. */
const called = computed(() => {
  const { title = "", name = "" } = line.value ?? {};
  const at = name ? title.indexOf(name) : -1;
  return at < 0 ? null : [title.slice(0, at), title.slice(at + name.length)];
});
const rows = computed(() => cards.value.filter((c) => c !== line.value));
const more = computed(() => win.has.value?.more ?? 0);
const draws = computed(() => shows.value !== null || win.asking.value !== null || cards.value.length > 0);

/** What's drawn, by its `data-part`. A new one comes in, and a call that changes shape grows into it. */
const parts = computed(() => {
  const all = new Map<string, string>();
  if (shows.value) all.set("call", win.look.value);
  // Uncovered it's another shape, and grows into it.
  if (win.asking.value !== null) all.set("ask", `${win.asking.value} ${!win.ask.value}`);
  if (line.value) all.set("line", `${line.value.key}`);
  if (rows.value.length) all.set("rows", "");
  for (const c of rows.value) all.set(`row ${c.key}`, "");
  return all;
});

/** What an open row still has to grow. The window is that big before it does. */
function toCome(el: HTMLElement): number {
  let px = 0;
  for (const box of el.querySelectorAll<HTMLElement>(".more")) {
    const inside = box.firstElementChild as HTMLElement;
    if (box.parentElement!.matches(":hover, .open, :focus-within")) px += (inside.firstElementChild as HTMLElement).offsetHeight - inside.offsetHeight;
  }
  return Math.max(0, px);
}
const first = () => frame.value?.querySelector<HTMLElement>(":scope > [data-part]") ?? null;
function measure(): DesktopRoom {
  const box = frame.value;
  if (!box?.offsetHeight) return { width: 1, height: 1, shapes: [] };
  const grows = toCome(box);
  const swings = moving ? SWINGS : 0;
  // The window is wider than this and always the same, so nothing moves in it when this changes.
  const left = (window.innerWidth - box.offsetWidth) / (right.value ? 1 : 2);
  const top = first();
  if (top) last = boxOf(top);
  const all = [...box.querySelectorAll<HTMLElement>(":scope > [data-part]")];
  // Not the box's own height: what was there before is still in it while it fades.
  const bottom = Math.max(0, ...all.map((el) => el.offsetTop + el.offsetHeight));
  const shapes = all.map((el, k) => {
    // One that hangs begins above the edge, so its upper corners are square.
    const above = k === 0 && !floats.value ? ROUND : swings;
    const height = el.offsetHeight + (el.dataset.part === "rows" ? grows : 0);
    return { x: left + el.offsetLeft - swings, y: el.offsetTop - above, width: el.offsetWidth + 2 * swings, height: height + above + swings };
  });
  return { width: box.offsetWidth + (right.value ? 1 : 2) * SWINGS, height: bottom + grows + SWINGS, shapes };
}

let told: DesktopRoom & { as: string } = { width: 0, height: 0, shapes: [], as: "" };
let telling: Promise<void> = Promise.resolve();
let shrinking: number | undefined;
function placed(at: DesktopPlaced | null) {
  if (!at) return;
  floats.value = !at.hangs;
  right.value = at.right;
  bar = at.bar;
  most.value = (frame.value?.scrollHeight ?? 0) > at.room ? at.room : null;
}
/**
 * Tell Rust how big it is. It waits for an `answer` to all it tells, also when nothing's drawn for it. What gets
 * smaller is only told once it has `settled`, or a piece of it is cut off on the way.
 */
function fit(answer = false, settled = false): Promise<void> {
  let now = measure();
  window.clearTimeout(shrinking);
  if (!answer && (!frame.value || leaving.value || JSON.stringify(now) === told.as)) return telling;
  if (!settled && up.value && (now.height < told.height || now.width < told.width)) {
    shrinking = window.setTimeout(() => void fit(true, true), SETTLED_MS);
    if (!answer && now.height <= told.height && now.width <= told.width) return telling;
    now = both(now, told);
  }
  told = { ...now, as: JSON.stringify(now) };
  telling = api.desktopSize(now.width, now.height, now.shapes).then(placed, () => undefined);
  return telling;
}
watch(win.has, async (has) => (await nextTick(), has && (await fit(true))), { flush: "post" });
// Floating or not, the shapes have other corners.
watch(floats, () => void fit(), { flush: "post" });

/** What was there before it changes, as a picture of it. */
let before: { part: string; look?: string; copy: HTMLElement } | null = null;
watch(
  parts,
  (_, was) => {
    const el = first();
    const part = el?.dataset.part ?? "";
    const copy = el?.cloneNode(true) as HTMLElement | undefined;
    copy?.style.setProperty("width", `${Math.ceil(el!.getBoundingClientRect().width)}px`);
    before = copy && up.value ? { part, look: was?.get(part), copy } : null;
  },
  { flush: "pre" },
);
async function moves(play: () => Promise<void>) {
  moving++;
  await fit();
  await play();
  moving--;
  void fit();
}
watch(
  parts,
  async (now, was) => {
    if (!now.size) return void (up.value = false);
    const [old, from] = [before, last];
    await nextTick();
    if (!up.value) {
      moving++;
      await fit();
      moving--;
      const el = first();
      if (!el) return;
      const under = [...frame.value!.querySelectorAll(":scope > [data-part]")].slice(1);
      up.value = true;
      if (!bar) {
        if (!still()) (floats.value ? comes(el) : slides(el), under.forEach(comes));
        await painted();
        await api.desktopDrawn().catch(() => undefined);
        return void fit();
      }
      // First a box just like the bar, right over it. Once that's on the screen the bar can go.
      const play = still() ? null : grows(el, { w: bar, h: BAR }, right.value, null);
      await painted();
      await api.desktopDrawn().catch(() => undefined);
      under.forEach((e) => play && comes(e));
      return void (play ? moves(play) : fit());
    }
    const el = first();
    if (still() || !el) return void fit();
    const part = el.dataset.part!;
    const changed = old && from && (old.part !== part || old.look !== now.get(part));
    if (changed) void moves(grows(el, from, right.value, old.copy));
    else void fit();
    for (const name of now.keys()) {
      // Rows that came with their shape come in with it.
      if (name === part || was?.has(name) || (name.startsWith("row ") && !was?.has("rows"))) continue;
      const it = frame.value?.querySelector(`[data-part="${name}"]`);
      if (it) comes(it);
    }
  },
  { flush: "post", immediate: true },
);
// Also when only a word in it changes: a name that's found, a longer time.
const watching = new ResizeObserver(() => void fit());
onMounted(() => watch(frame, (el) => (watching.disconnect(), el && watching.observe(el)), { immediate: true }));

// ---- Folding ----
let folding: number | undefined;
function left() {
  call.point(false);
  window.clearTimeout(folding);
  folding = window.setTimeout(() => ["call", "calling"].includes(call.view.value?.phase ?? "") && call.view.value?.open && call.open(false), FOLD_MS);
}
function entered() {
  call.point(true);
  window.clearTimeout(folding);
}
onScopeDispose(() => {
  window.clearTimeout(folding);
  window.clearTimeout(shrinking);
  watching.disconnect();
});

// ---- Dragging, by its body and never by a button other than that. A row has its own: up, and it's closed. ----
let from: { x: number; y: number } | null = null;
let dragging = false;
let busyMoving = false;
async function drag(what: "grab" | "move" | "drop") {
  placed(await api.desktopDrag(what).catch(() => null));
}
function down(e: PointerEvent) {
  dragging = false;
  from = e.button || (e.target as HTMLElement).closest("button:not([data-open]), .nr, .a-box") ? null : { x: e.screenX, y: e.screenY };
}
async function moved(e: PointerEvent) {
  if (!from) return;
  if (!dragging) {
    if (Math.hypot(e.screenX - from.x, e.screenY - from.y) < DRAG_PX) return;
    dragging = true;
    frame.value?.setPointerCapture(e.pointerId);
    void drag("grab");
  }
  // One at a time: the window goes where the mouse is by then.
  if (busyMoving) return;
  busyMoving = true;
  await drag("move");
  busyMoving = false;
}
function released(e: PointerEvent) {
  from = null;
  if ((e.target as HTMLElement).closest(".box")) return;
  // Not only after a drag: this gives the keyboard back to the window that had it.
  void drag("drop");
}
/** The click that ends a drag isn't one. */
function clicked(e: MouseEvent) {
  if (!dragging) return;
  dragging = false;
  e.stopPropagation();
  e.preventDefault();
}
</script>

<template>
  <p class="sr-only" role="status">{{ ring ? "" : call.spoken.value }}</p>
  <main
    v-if="draws"
    ref="frame"
    :class="['frame select-none', floats && 'floats', right && 'right', most !== null && 'tall', !up && 'opacity-0', leaving === 'in' && 'leaves', leaving === 'up' && 'goes-up', win.has.value?.light && 'light']"
    :style="{ '--accent': win.has.value?.accent, height: most === null ? undefined : `${most}px` }"
    @pointerenter="entered"
    @pointerleave="left"
    @pointerover="fit()"
    @pointerdown="down"
    @pointermove="moved"
    @pointerup="released"
    @pointercancel="released"
    @click.capture="clicked"
  >
    <div v-if="shows" data-part="call" class="shape bark hang">
      <RingingCard
        v-if="ring"
        desk
        :call="ring"
        :photo="call.app.contactPhoto(cleanName(ring.title) || 'Unknown caller')"
        :hidden="hidden"
        :busy="busy"
        :problem="problem"
        @respond="win.respond"
        @hide="win.close()"
      />
      <template v-else>
        <CallNotch desk :call="call" @note="win.note()" />
        <p v-if="problem" role="status" class="max-w-[400px] px-4 pb-3 text-[13px] leading-[18px] text-error">{{ problem }}</p>
      </template>
    </div>
    <Ask v-if="win.asking.value !== null" :key="win.asking.value" data-part="ask" class="shape" :win="win" />
    <div v-if="line" :key="line.key" data-part="line" class="shape bark hang n-line" role="status">
      <span :class="['sign', line.what]"><i v-if="line.what === 'busy'" class="spin" /><Check v-else :size="14" /></span><span class="says"><template v-if="called">{{ called[0] }}<span class="called">{{ line.name }}</span>{{ called[1] }}</template><template v-else>{{ line.title }}</template></span>
    </div>
    <Popups v-if="rows.length || more" data-part="rows" class="shape" :win="win" :rows="rows" :more="more" />
  </main>
</template>

<style>
/* Around the shapes there's nothing, not even the page. */
html,
body,
#app {
  overflow: hidden;
  background: transparent !important;
}
</style>
<style scoped>
.frame { position: fixed; top: 0; left: 50%; display: flex; flex-direction: column; align-items: center; gap: 6px; width: max-content; transform: translateX(-50%); }
.right { right: 0; left: auto; align-items: flex-end; transform: none; }
.tall { overflow: hidden auto; }
.shape { position: relative; z-index: 1; flex: none; max-width: 440px; }
/* It goes back into the bar: the first shape's own ground stays, and the bar takes it from there. */
.leaves .shape > *, .leaves .shape:not(:first-child) { opacity: 0; transition: opacity 0.08s linear; }
/* With no bar there: all of it in one piece over the screen's edge, slow first. After t ms it's (t / 200)² of the way. */
.goes-up:not(.floats) { animation: up 0.2s cubic-bezier(0.33, 0, 0.67, 0.33) forwards; }
@keyframes up { to { translate: 0 -100%; } }

/* What came of a press: the small shape, with nothing to press. */
.n-line { display: flex; align-items: center; gap: 10px; height: 36px; padding: 0 16px 0 6px; font-size: 14px; white-space: nowrap; }
.says { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
.called { display: inline-block; max-width: 170px; overflow: hidden; text-overflow: ellipsis; vertical-align: bottom; }
.sign { display: grid; place-items: center; width: 24px; height: 24px; flex: none; border-radius: 4px; }
.sign.line { background: color-mix(in srgb, var(--color-success) 16%, var(--color-bark)); color: var(--color-success); }
.sign.busy { background: var(--color-surface-card); }
.spin { width: 12px; height: 12px; border-radius: 50%; border: 1.5px solid var(--color-muted); border-top-color: transparent; animation: turn 0.8s linear infinite; }
@keyframes turn { to { transform: rotate(360deg); } }
@media (prefers-reduced-motion: reduce) { .spin { animation: none; } }
</style>
