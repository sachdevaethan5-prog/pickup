<script setup lang="ts">
// The live phone in a window of its own: the iPhone's screen (components/LiveScreen) fills it,
// shaped like the phone, and everything of Pickup's steps back. Its bar is the notch: it comes
// down while the mouse is at the top edge and goes back up without moving the picture. F6 moves
// between the phone and the bar. The bar's rule and the window's shape are lib/liveLook.
// The iPhone page in the main window (PhonePage) sends the phone out here and takes it back.
import { computed, onMounted, onUnmounted, ref, shallowRef, watch } from "vue";
import { GalleryHorizontalEnd, GripHorizontal, House, Pin, X } from "lucide-vue-next";
import { currentMonitor, getCurrentWindow, LogicalPosition, LogicalSize } from "@tauri-apps/api/window";
import LiveScreen from "../components/LiveScreen.vue";
import type { LivePhone, LiveState } from "../lib/livePhone";
import { barShown, fitWindow, LIVE_CHANNEL, normalWindow, turnWindow, type LiveNote } from "../lib/liveLook";

const props = defineProps<{ phone?: LivePhone }>();
const phone = shallowRef<LivePhone | null>(props.phone ?? null);
const win = "__TAURI_INTERNALS__" in window ? getCurrentWindow() : null;
/** A window call that isn't allowed or has no window to go to changes nothing here. */
const quiet = (p: Promise<unknown> | undefined) => void p?.catch(() => undefined);

const screen = ref<InstanceType<typeof LiveScreen> | null>(null);
const barEl = ref<HTMLElement | null>(null);
const state = computed<LiveState>(() => phone.value?.state.value ?? "off");
const size = computed(() => phone.value?.size.value ?? { width: 393, height: 852 });
const live = computed(() => state.value === "live");
const wide = computed(() => size.value.width > size.value.height);

// ---- The main window hears how this one is doing, and can call the phone back ----
const channel = new BroadcastChannel(LIVE_CHANNEL);
const tell = (s: LiveState | null) => channel.postMessage({ state: s } satisfies LiveNote);
channel.onmessage = (e: MessageEvent<LiveNote>) => {
  if ("ask" in e.data) tell(state.value);
  else if ("close" in e.data) close();
};
watch(state, tell, { immediate: true });
const gone = () => tell(null);

// ---- Pickup's bar ----
const overBar = ref(false);
const focusInBar = ref(false);
const bar = computed(() =>
  barShown({
    state: state.value,
    y: screen.value?.mouseY ?? null,
    dragging: !!screen.value?.finger,
    overBar: overBar.value,
    focusInBar: focusInBar.value,
    hint: !!screen.value?.hint,
  }),
);
const toBar = () => barEl.value?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
function barKey(e: KeyboardEvent) {
  if (e.key !== "F6" && e.key !== "Escape") return;
  e.preventDefault();
  screen.value?.focus();
}
/**
 * The bar, and any state's words, are a handle for moving the window. Windows takes the mouse as
 * the dragging starts, so no click or dblclick follows: the second press of a double click is
 * told by `detail` (as Tauri's own drag regions do), and "Paused" stays a place to click.
 */
function grab(e: MouseEvent) {
  const on = e.target as Element;
  if (e.button !== 0 || on.closest("button")) return;
  if (e.detail === 2 && on.closest("[data-grip]")) return void zoom(0);
  quiet(win?.startDragging());
}

const PIN_KEY = "pickup.live.pinned";
const pinned = ref(localStorage.getItem(PIN_KEY) === "1");
watch(
  pinned,
  (on) => {
    localStorage.setItem(PIN_KEY, on ? "1" : "0");
    quiet(win?.setAlwaysOnTop(on));
  },
  { immediate: true },
);
function close() {
  phone.value?.stop();
  gone();
  if (win) quiet(win.close());
  else window.close();
}

// ---- The window keeps the phone's shape ----
const LONG_KEY = "pickup.live.long";
/** The part of the screen a window may use, in the same units as the page. */
async function room() {
  const m = win ? await currentMonitor().catch(() => null) : null;
  if (!m) return { left: 0, top: 0, width: window.screen.availWidth, height: window.screen.availHeight };
  const k = m.scaleFactor;
  return { left: m.workArea.position.x / k, top: m.workArea.position.y / k, width: m.workArea.size.width / k, height: m.workArea.size.height / k };
}
async function resize(width: number, right?: number) {
  if (!win) return;
  const s = fitWindow(width, size.value, await room());
  if (Math.abs(s.width - window.innerWidth) < 1 && Math.abs(s.height - window.innerHeight) < 1) return;
  localStorage.setItem(LONG_KEY, String(Math.max(s.width, s.height)));
  // Pulled by its left corner: the right edge stays where it is.
  if (right !== undefined) {
    const k = await win.scaleFactor();
    const pos = await win.outerPosition();
    quiet(win.setPosition(new LogicalPosition(right - s.width, pos.y / k)));
  }
  quiet(win.setSize(new LogicalSize(s.width, s.height)));
}
/** Ctrl+Plus and Ctrl+Minus: a tenth bigger or smaller. Ctrl+0 and a double click on the grip: normal. */
async function zoom(way: 1 | -1 | 0) {
  if (!win) return;
  await resize(way === 0 ? normalWindow(size.value, await room()).width : window.innerWidth * (way > 0 ? 1.1 : 1 / 1.1));
}
/** Dragged out of shape by its edge: back into the phone's shape when the dragging stops. */
let settle: number | undefined;
function resized() {
  window.clearTimeout(settle);
  if (!cornering) settle = window.setTimeout(() => void resize(window.innerWidth), 140);
}
/** The phone turned: the window turns with it, around its middle, and stays on the screen. */
watch(size, async (now, was) => {
  if (!win || (now.width === was.width && now.height === was.height)) return;
  const k = await win.scaleFactor();
  const pos = await win.outerPosition();
  const to = turnWindow({ left: pos.x / k, top: pos.y / k, width: window.innerWidth, height: window.innerHeight }, now, await room());
  quiet(win.setSize(new LogicalSize(to.width, to.height)));
  quiet(win.setPosition(new LogicalPosition(to.left, to.top)));
});
/** The size it had last time, or normal the first time. */
async function firstShape() {
  const long = Number(localStorage.getItem(LONG_KEY));
  if (!long) return void zoom(0);
  await resize(wide.value ? long : (long * size.value.width) / size.value.height);
}

// The two bottom corners, outside the screen's own rounding, pull the window bigger and smaller
// with its shape kept.
let cornering: { x: number; width: number; right: number; side: 1 | -1 } | null = null;
async function cornerDown(e: PointerEvent, side: 1 | -1) {
  if (!win) return;
  (e.currentTarget as Element).setPointerCapture(e.pointerId);
  const k = await win.scaleFactor();
  cornering = { x: e.screenX, width: window.innerWidth, right: (await win.outerPosition()).x / k + window.innerWidth, side };
}
let pulling = false;
async function cornerMove(e: PointerEvent) {
  if (!cornering || pulling) return;
  pulling = true;
  const c = cornering;
  await resize(c.width + (e.screenX - c.x) * c.side, c.side < 0 ? c.right : undefined).catch(() => undefined);
  pulling = false;
}

onMounted(async () => {
  window.addEventListener("resize", resized);
  window.addEventListener("pagehide", gone);
  // Plain-browser preview, as the other pages: a made-up phone (lib/livePhoneMock).
  if (!phone.value && import.meta.env.DEV && !win) phone.value = (await import("../lib/livePhoneMock")).mockLivePhone();
  void firstShape();
});
onUnmounted(() => {
  window.removeEventListener("resize", resized);
  window.removeEventListener("pagehide", gone);
  window.clearTimeout(settle);
  gone();
  channel.close();
});
</script>

<template>
  <main class="stage">
    <LiveScreen
      ref="screen"
      class="screen"
      :phone="phone"
      @out="toBar"
      @zoom="zoom"
      @grab="grab"
      @settings="channel.postMessage({ settings: true } satisfies LiveNote)"
    >
      <!-- Pickup's bar: the notch. -->
      <header
        ref="barEl"
        :class="['notch-bar bark', bar && 'notch-bar-down']"
        @pointerenter="overBar = true"
        @pointerleave="overBar = false"
        @focusin="focusInBar = true"
        @focusout="focusInBar = false"
        @keydown="barKey"
        @mousedown.prevent="grab"
      >
        <div class="flex h-9 items-center gap-0.5 pr-1.5 pl-1" role="toolbar" aria-label="Pickup">
          <span class="flex h-7 w-6 cursor-grab items-center justify-center text-muted" title="Drag to move. Double click for the normal size" data-grip>
            <GripHorizontal :size="14" />
          </span>
          <button class="btn-icon" aria-label="Home" title="Home (Ctrl+1)" :disabled="!live" @click="screen?.press('home')"><House :size="15" /></button>
          <button class="btn-icon" aria-label="App switcher" title="App switcher (Ctrl+2)" :disabled="!live" @click="screen?.press('switcher')">
            <GalleryHorizontalEnd :size="15" />
          </button>
          <span class="mx-1 h-4 w-px bg-hairline" aria-hidden="true" />
          <button
            :class="['btn-icon', pinned && 'bg-surface-card text-primary-ink']"
            :aria-pressed="pinned"
            aria-label="Keep on top"
            :title="pinned ? 'On top of other windows. Click to stop' : 'Keep on top of other windows'"
            @click="pinned = !pinned"
          >
            <Pin :size="15" :fill="pinned ? 'currentColor' : 'none'" />
          </button>
          <button class="btn-icon" aria-label="Close" title="Close. Your iPhone goes back to itself" @click="close"><X :size="15" /></button>
        </div>
        <p v-if="screen?.hint && live" class="px-3 pb-2 text-center text-[12px] leading-tight text-body">Keys go to your iPhone.<br />F6 moves here.</p>
      </header>
    </LiveScreen>
    <!-- Beside the phone, not in it: its rounding would clip them away, for the mouse too. -->
    <span class="corner corner-left" aria-hidden="true" @pointerdown.prevent="cornerDown($event, -1)" @pointermove="cornerMove" @pointerup="cornering = null" />
    <span class="corner corner-right" aria-hidden="true" @pointerdown.prevent="cornerDown($event, 1)" @pointermove="cornerMove" @pointerup="cornering = null" />
  </main>
</template>

<style>
/* The window is only the phone: nothing of the page shows beside its rounded corners. */
html,
body {
  background: transparent;
  overflow: hidden;
}
</style>

<style scoped>
.stage {
  position: fixed;
  inset: 0;
  display: grid;
  place-items: center;
}
/* The phone's shape exactly, as big as the window has room for. */
.screen {
  aspect-ratio: var(--ar);
  height: min(100vh, 100vw / (var(--ar)));
}

/* Up, it leaves nothing behind, not even its shadow. Down, a hairline keeps it apart from a dark
   picture and from the bark behind a state's words. */
.notch-bar {
  position: absolute;
  top: 0;
  left: 50%;
  border-radius: 0 0 14px 14px;
  box-shadow: none;
  translate: -50% -110%;
  transition: translate 120ms cubic-bezier(0.5, 0, 0.9, 0.4);
}
.notch-bar-down {
  box-shadow:
    0 0 0 1px rgb(255 244 223 / 0.14),
    0 8px 20px rgb(0 0 0 / 0.28);
  translate: -50% 0;
  transition: translate 160ms cubic-bezier(0.22, 1, 0.36, 1);
}

/* Outside the rounding there is no phone, so the corners are free to be handles. */
.corner {
  position: absolute;
  bottom: 0;
  width: 18px;
  height: 18px;
}
.corner-left {
  left: 0;
  cursor: nesw-resize;
}
.corner-right {
  right: 0;
  cursor: nwse-resize;
}

@media (prefers-reduced-motion: reduce) {
  .notch-bar,
  .notch-bar-down {
    transition: none;
  }
}
</style>
