<script setup lang="ts">
// The iPhone's screen, live: its picture, the mouse as a finger on it, the keys while it has the
// focus (the tomato edge shows it), and a title and one line for every state that isn't the
// picture, over the last picture, dimmed. Its own window (src/live/LiveWindow) and the iPhone
// page (PhonePage) each put it in their own frame and give it the size; what they add goes in the
// slot. The words, the keys that stay Pickup's and where a click lands are lib/liveLook.
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { LoaderCircle } from "lucide-vue-next";
import PhoneArt from "./PhoneArt.vue";
import type { LiveButton, LivePhone, LiveState } from "../lib/livePhone";
import { cornerShare, firstUse, liveWords, pageKey, TOLD_KEY, toPhone, windowKey, type LiveWords } from "../lib/liveLook";

const props = defineProps<{
  phone: LivePhone | null;
  /** On the iPhone page: Pickup's shortcuts stay Pickup's, and the phone takes the keys only once it's clicked or tabbed to. */
  page?: boolean;
  /** The phone isn't to run here right now (its page isn't shown, or it's in its own window). */
  held?: boolean;
  /** There's a call on the phone, as far as this window knows. */
  onCall?: boolean;
}>();
const emit = defineEmits<{
  /** F6: out of the phone, to whatever the frame has beside it. */
  out: [];
  zoom: [way: 1 | -1 | 0];
  /** "Open Settings", where the screen link isn't paired. */
  settings: [];
  /** A press on a state's words, which a window is moved by. */
  grab: [e: MouseEvent];
}>();

const state = computed<LiveState>(() => props.phone?.state.value ?? "off");
const size = computed(() => props.phone?.size.value ?? { width: 393, height: 852 });
const live = computed(() => state.value === "live");
const wide = computed(() => size.value.width > size.value.height);

const screenEl = ref<HTMLElement | null>(null);
const canvas = ref<HTMLCanvasElement | null>(null);
const keys = ref<HTMLTextAreaElement | null>(null);

// ---- Starting, and the note before the first use ----
const told = ref(localStorage.getItem(TOLD_KEY) === "1" || (import.meta.env.DEV && new URLSearchParams(location.search).has("told")));
const first = computed(() => firstUse(!!props.page));
function begin() {
  if (props.held) return;
  if (canvas.value) props.phone?.start(canvas.value);
  // In its own window there's nothing else to type into. On the page the phone waits to be clicked.
  if (!props.page) focusPhone();
}
function firstStart() {
  localStorage.setItem(TOLD_KEY, "1");
  told.value = true;
  begin();
  focusPhone();
}
/** The canvas keeps the last picture, so there is one to dim from the first live moment on. */
const hasPicture = ref(false);
watch(live, (now) => {
  if (!now) return;
  hasPicture.value = true;
  if (keysOn.value) say();
});
// It runs while it may: stopped when its page goes out of sight, back by itself when it returns.
watch(
  () => [props.phone, props.held] as const,
  ([phone, held]) => {
    if (!phone) return;
    if (held) {
      phone.stop();
      hasPicture.value = false;
    } else if (told.value) begin();
  },
);

const note = computed(() => state.value === "off" && !told.value && !props.held);
const words = computed<LiveWords | null>(() => (props.held ? null : liveWords(state.value, props.onCall)));
/** Nothing of the phone shows through: before the first picture, and while the screen is shared. */
const covered = computed(() => !hasPicture.value || !!words.value?.covered);
const spoken = computed(() => (note.value ? first.value.title : live.value ? "Your iPhone is live" : words.value ? `${words.value.title}. ${words.value.body}` : ""));
function act(does: NonNullable<LiveWords["action"]>["does"]) {
  if (does === "start") begin();
  else if (does === "showAnyway") {
    props.phone?.showAnyway();
    focusPhone(); // the button that had the keys is gone
  } else emit("settings");
}

// ---- The mouse is a finger ----
const LONG_PRESS_MS = 650;
const mouseY = ref<number | null>(null);
/** A finger is down on the phone (and stays down a moment longer for a right click's long press). */
const finger = ref(false);
let pressedAt = 0;
let rest: number | undefined;
const taps = ref<Array<{ id: number; x: number; y: number }>>([]);
let tapId = 0;

/** A point of the mouse in the screen's own box, whatever the page's zoom is. */
function inBox(e: MouseEvent) {
  const r = screenEl.value!.getBoundingClientRect();
  const el = screenEl.value!;
  return { x: ((e.clientX - r.left) / r.width) * el.offsetWidth, y: ((e.clientY - r.top) / r.height) * el.offsetHeight, box: { width: el.offsetWidth, height: el.offsetHeight } };
}
function at(e: MouseEvent) {
  const p = inBox(e);
  return toPhone(p.x, p.y, p.box, size.value);
}
function down(e: PointerEvent) {
  fromPointer = true;
  focusPhone();
  fromPointer = false;
  if (!live.value) return;
  // The mouse's Back button: the same as Alt+Left, a swipe in from the left edge.
  if (e.button === 3) return void back();
  if (e.button !== 0 && e.button !== 2) return;
  const p = at(e);
  if (!p.inside) return;
  canvas.value?.setPointerCapture(e.pointerId);
  // A press always counts, also if the last one never ended here or is still a long press: the phone lifts
  // that one first.
  window.clearTimeout(rest);
  rest = undefined;
  finger.value = true;
  pressedAt = performance.now();
  props.phone?.pointer("down", p.x, p.y);
  const id = ++tapId;
  const where = inBox(e);
  taps.value.push({ id, x: where.x, y: where.y });
  window.setTimeout(() => (taps.value = taps.value.filter((t) => t.id !== id)), 450);
}
function move(e: PointerEvent) {
  mouseY.value = inBox(e).y;
  if (!finger.value) return;
  // The release went somewhere else, so it's over.
  if (!e.buttons && !rest) return up(e, "cancel");
  const p = at(e);
  props.phone?.pointer("move", p.x, p.y);
}
function up(e: PointerEvent, kind: "up" | "cancel" = "up") {
  if (!finger.value) return;
  const p = at(e);
  const lift = () => {
    props.phone?.pointer(kind, p.x, p.y);
    finger.value = false;
    rest = undefined;
  };
  // A right click is a long press: the finger stays down long enough to be one.
  const wait = kind === "up" && e.button === 2 ? LONG_PRESS_MS - (performance.now() - pressedAt) : 0;
  if (wait > 0) rest = window.setTimeout(lift, wait);
  else lift();
}
function wheel(e: WheelEvent) {
  // With Ctrl it's the main window's zoom, not a scroll on the phone.
  if (!live.value || (props.page && e.ctrlKey)) return;
  e.preventDefault();
  const p = at(e);
  props.phone?.wheel(e.deltaX, e.deltaY, p.x, p.y);
}
function back() {
  for (const type of ["keydown", "keyup"]) props.phone?.key(new KeyboardEvent(type, { key: "ArrowLeft", code: "ArrowLeft", altKey: true }));
}
/** Edge and Chrome go back a page on the mouse's Back button unless its release is taken. */
const noHistory = (e: MouseEvent) => (e.button === 3 || e.button === 4) && screenEl.value?.contains(e.target as Node) && e.preventDefault();

// ---- Keys go to the phone while it has the focus ----
const keysOn = ref(false);
/** The focus came from a click on the phone, which needs no explaining. */
let fromPointer = false;
const focusPhone = () => keys.value?.focus({ preventScroll: true });
function focused() {
  keysOn.value = true;
  if (!fromPointer && live.value) say();
}
function key(e: KeyboardEvent) {
  if (state.value === "paused") return begin();
  const ours = e.type === "keydown" ? windowKey(e) : null;
  if (ours === "paste") return; // the paste that follows carries this PC's clipboard
  // On the page the zoom is the main window's own, and so are its shortcuts.
  if (props.page && ((ours && typeof ours === "object" && "zoom" in ours) || pageKey(e))) return;
  if (ours) {
    e.preventDefault();
    if (ours === "bar") emit("out");
    else if ("press" in ours) press(ours.press);
    else emit("zoom", ours.zoom);
    return;
  }
  if (!live.value || e.isComposing || e.key === "Process") return;
  if (props.phone?.key(e)) e.preventDefault();
}
/** Whatever reaches the box anyway (a composed character, an emoji, a paste) goes over as text. */
function typed(e: Event) {
  const box = e.target as HTMLTextAreaElement;
  if ((e as InputEvent).isComposing) return;
  if (live.value && box.value) props.phone?.text(box.value);
  box.value = "";
}
function pasted(e: ClipboardEvent) {
  const s = e.clipboardData?.getData("text");
  if (live.value && s) props.phone?.text(s);
}
const press = (b: LiveButton) => live.value && props.phone?.press(b);

/** "Keys go to your iPhone", for a moment after the keyboard arrived on the phone. */
const hint = ref(false);
let hintTimer: number | undefined;
function say() {
  hint.value = true;
  window.clearTimeout(hintTimer);
  hintTimer = window.setTimeout(() => (hint.value = false), 3200);
}
/** F6 with the keys somewhere else (a state's button, the page's menu): to the phone. */
const strayKey = (e: KeyboardEvent) => {
  if (e.key !== "F6" || e.defaultPrevented || note.value || props.held) return;
  e.preventDefault();
  focusPhone();
};

/** Round like the phone's own screen, at any size: horizontal and vertical share of each side. */
const shape = computed(() => {
  const { width, height } = size.value;
  const r = cornerShare(size.value) * Math.min(width, height);
  return { "--ar": `${width} / ${height}`, borderRadius: `${(r / width) * 100}% / ${(r / height) * 100}%` };
});

onMounted(() => {
  window.addEventListener("mouseup", noHistory);
  window.addEventListener("keydown", strayKey);
  if (props.phone && told.value) begin();
});
onUnmounted(() => {
  window.removeEventListener("mouseup", noHistory);
  window.removeEventListener("keydown", strayKey);
  window.clearTimeout(hintTimer);
  props.phone?.stop();
});

defineExpose({ focus: focusPhone, press, state, live, size, wide, note, keysOn, finger, mouseY, hint });
</script>

<template>
  <div ref="screenEl" class="live-screen bark" :style="shape" @pointermove="move" @pointerleave="mouseY = null">
    <p class="sr-only" role="status">{{ spoken }}</p>

    <canvas
      ref="canvas"
      :class="['picture', finger && 'pressing', (covered || held) && 'invisible']"
      aria-hidden="true"
      @pointerdown.prevent="down"
      @pointerup="up($event)"
      @pointercancel="up($event, 'cancel')"
      @wheel="wheel"
      @contextmenu.prevent
    />
    <!-- The keyboard's way in: what's typed while this has the focus goes to the phone. -->
    <textarea
      ref="keys"
      class="keys"
      :tabindex="note || held ? -1 : 0"
      :aria-label="`Your iPhone's screen. Keys you press go to your iPhone. F6 ${page ? 'steps out' : 'moves to Pickup\'s bar'}.`"
      autocomplete="off"
      autocapitalize="off"
      spellcheck="false"
      @keydown="key"
      @keyup="key"
      @input="typed"
      @compositionend="typed"
      @paste.prevent="pasted"
      @focus="focused"
      @blur="keysOn = false"
    />
    <span v-for="t in taps" :key="t.id" class="tap" :style="{ left: `${t.x}px`, top: `${t.y}px` }" aria-hidden="true" />

    <!-- Anything but the live picture: what it is and what to do, over the last picture. -->
    <section
      v-if="note || words"
      :class="['veil', covered && 'veil-solid', page && 'veil-page', state === 'paused' && 'cursor-pointer']"
      @mousedown.prevent="state !== 'paused' && emit('grab', $event)"
      @click="state === 'paused' && begin()"
    >
      <!-- In its own window the logo's phone hangs from the bar. On the page the frame is that phone.
           A turned phone is too low for the logo and the note together: the note wins. -->
      <PhoneArt v-if="covered && !page && !(wide && note)" :height="wide ? 64 : 96" hang class="veil-art animate-phone-swing text-brand" />
      <div :class="['veil-words flex flex-col items-center gap-2 px-6 text-center', page ? 'my-auto py-4' : !covered ? 'my-auto' : !wide ? 'mt-7' : note ? 'my-auto pt-9' : 'mt-4']">
        <template v-if="note">
          <h1 class="headline text-[17px] leading-tight">{{ first.title }}</h1>
          <ul :class="['mt-1 flex flex-col text-left text-[13px] leading-snug text-body', wide ? 'max-w-[460px] gap-1.5' : 'max-w-[300px] gap-2']">
            <li v-for="p in first.points" :key="p" class="flex gap-2"><span class="mt-[7px] size-1.5 shrink-0 rounded-[2px] bg-brand" aria-hidden="true" />{{ p }}</li>
          </ul>
          <button :class="['btn-primary min-w-32', wide ? 'btn-sm mt-1.5' : 'mt-3']" @click="firstStart">{{ first.start }}</button>
        </template>
        <template v-else-if="words">
          <h1 class="headline flex items-center gap-2 text-[17px] leading-tight">
            <LoaderCircle v-if="words.working" :size="16" class="shrink-0 animate-spin" />{{ words.title }}
          </h1>
          <p class="max-w-[280px] text-[13px] leading-snug text-body">{{ words.body }}</p>
          <button v-if="words.action" :class="[words.action.does === 'showAnyway' ? 'btn-secondary' : 'btn-primary', 'btn-sm mt-2']" @click.stop="act(words.action.does)">
            {{ words.action.label }}
          </button>
        </template>
      </div>
    </section>

    <!-- The screen's edge. Tomato while keys go to the phone. -->
    <span :class="['edge', keysOn && live && 'edge-keys']" aria-hidden="true" />

    <slot />
  </div>
</template>

<style scoped>
.live-screen {
  position: relative;
  overflow: hidden;
  box-shadow: none;
  contain: layout paint;
}
.picture {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
  touch-action: none;
  /* The finger: a small round one, see-through, and a smaller tomato one while it presses. */
  cursor:
    url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='28' height='28'%3E%3Ccircle cx='14' cy='14' r='12.25' fill='none' stroke='%23fff4df' stroke-opacity='.85' stroke-width='1.5'/%3E%3Ccircle cx='14' cy='14' r='10.5' fill='%23fff4df' fill-opacity='.45' stroke='%232b1614' stroke-opacity='.8' stroke-width='1.5'/%3E%3C/svg%3E")
      14 14,
    default;
}
.picture.pressing {
  cursor:
    url("data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='28' height='28'%3E%3Ccircle cx='14' cy='14' r='10' fill='none' stroke='%23fff4df' stroke-opacity='.9' stroke-width='1.5'/%3E%3Ccircle cx='14' cy='14' r='8.25' fill='%23f04a32' fill-opacity='.8' stroke='%232b1614' stroke-opacity='.85' stroke-width='1.5'/%3E%3C/svg%3E")
      14 14,
    default;
}
/* Where the finger landed: one ring, out and gone. */
.tap {
  position: absolute;
  width: 28px;
  height: 28px;
  margin: -14px 0 0 -14px;
  border-radius: 50%;
  box-shadow:
    0 0 0 1.5px rgb(255 244 223 / 0.9),
    0 0 0 3px rgb(43 22 20 / 0.5);
  pointer-events: none;
  animation: tap 420ms cubic-bezier(0.22, 1, 0.36, 1) both;
}
@keyframes tap {
  from {
    opacity: 0.9;
    transform: scale(0.7);
  }
  to {
    opacity: 0;
    transform: scale(1.9);
  }
}
.keys {
  position: absolute;
  top: 0;
  left: 0;
  width: 1px;
  height: 1px;
  padding: 0;
  border: 0;
  outline: none;
  resize: none;
  opacity: 0;
  pointer-events: none;
}

.veil {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  /* The last picture, dimmed far enough for cream words on any screen. */
  background: rgb(43 22 20 / 0.78);
  animation: veil 200ms cubic-bezier(0.22, 1, 0.36, 1) both;
}
.veil-solid {
  background: var(--color-bark);
}
/* On the page the phone can get small (a low window, a big zoom). Its words stay whole: tighter
   first, and past that they scroll. */
.veil-page {
  container-type: inline-size;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: rgb(255 244 223 / 0.35) transparent;
}
@container (max-width: 240px) {
  .veil-words {
    padding-inline: 12px;
  }
  .veil-words h1 {
    font-size: 15px;
  }
  .veil-words ul,
  .veil-words p {
    font-size: 12px;
  }
}
@keyframes veil {
  from {
    opacity: 0;
  }
}
/* The logo's phone hangs from the bar by its stalk, which sits a little right of its middle. */
.veil-art {
  margin-top: min(14vh, 96px);
  translate: -7% 0;
  transform-origin: 57% -60px;
}

.edge {
  position: absolute;
  inset: 0;
  border-radius: inherit;
  pointer-events: none;
  box-shadow: inset 0 0 0 1px rgb(255 244 223 / 0.16);
  transition: box-shadow 150ms cubic-bezier(0.22, 1, 0.36, 1);
}
.edge-keys {
  box-shadow:
    inset 0 0 0 2px var(--color-brand),
    inset 0 0 0 3px rgb(43 22 20 / 0.55);
}

@media (prefers-reduced-motion: reduce) {
  .tap {
    animation: none;
    opacity: 0.9;
  }
  .veil {
    animation: none;
  }
  .edge {
    transition: none;
  }
}
</style>
