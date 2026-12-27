<script setup lang="ts">
// The iPhone page: the phone itself, live, in Pickup's own window. It is the logo's phone at full
// size, hanging from the top of the page by its stalk, with the iPhone's screen (LiveScreen) in
// its frame and a leaf that's green while the picture is live. Its buttons stand beside it, or
// under it when it's turned or the page is narrow (lib/liveLook `stageFit`). Keys go to the phone
// only once it's clicked or tabbed to, the line beside it says so, and F6 steps out again.
// "Own window" sends the phone out into its small window (src/live); while it's there this page
// says so and can bring it back. The picture runs only while this page is in sight.
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { GalleryHorizontalEnd, House, PictureInPicture2, Search } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useLiveStore } from "../stores/live";
import { useCallsStore } from "../calls/calls";
import { errorMessage } from "../lib/ipc";
import type { LiveButton } from "../lib/livePhone";
import { cornerShare, openLivePhone, STAGE, stageFit } from "../lib/liveLook";
import LiveScreen from "./LiveScreen.vue";

const tug = useTugStore();
const calls = useCallsStore();
const onCall = computed(() => calls.now.calls.some((c) => c.state !== "over"));
const live = useLiveStore();

const stage = ref<HTMLElement | null>(null);
const side = ref<HTMLElement | null>(null);
const screen = ref<InstanceType<typeof LiveScreen> | null>(null);

// ---- As big as the page has room for ----
const room = ref({ width: 0, height: 0 });
const watcher = new ResizeObserver(([entry]) => (room.value = { width: entry.contentRect.width, height: entry.contentRect.height }));
const size = computed(() => live.phone?.size.value ?? { width: 393, height: 852 });
const fit = computed(() => stageFit(room.value, size.value));
/** A phone that doesn't reach the foot of the page hangs a little lower, on a longer stalk. */
const stalk = computed(() => {
  const used = STAGE.stalk + 2 * STAGE.frame + fit.value.height + STAGE.pad + (fit.value.beside ? 0 : STAGE.gap + STAGE.row);
  return STAGE.stalk + Math.max(0, Math.floor((room.value.height - used) * 0.4));
});
const frameRadius = computed(() => `${cornerShare(size.value) * Math.min(fit.value.width, fit.value.height) + STAGE.frame}px`);

// ---- In its page, or out in its own window ----
/** "Own window" was pressed and that window hasn't said yet that it's there. */
const leaving = ref(false);
const out = computed(() => live.windowState !== null || leaving.value);
watch(
  () => live.windowState,
  (s) => s !== null && (leaving.value = false),
);
async function ownWindow() {
  leaving.value = true; // the page lets go of the phone first
  try {
    await openLivePhone();
    window.setTimeout(() => (leaving.value = false), 4000);
  } catch (e) {
    leaving.value = false;
    tug.notify("error", errorMessage(e));
  }
}
const showWindow = () => void openLivePhone().catch((e) => tug.notify("error", errorMessage(e)));
function bringBack() {
  live.closeWindow();
  // A window that's gone without saying so doesn't keep the phone.
  window.setTimeout(() => (live.windowState = null), 1500);
}

const isLive = computed(() => !out.value && live.phone?.state.value === "live");
const BUTTONS: Array<{ id: LiveButton; label: string; keys: string; icon: typeof House }> = [
  { id: "home", label: "Home", keys: "Ctrl+1", icon: House },
  { id: "switcher", label: "App switcher", keys: "Ctrl+2", icon: GalleryHorizontalEnd },
  { id: "spotlight", label: "Search", keys: "Ctrl+3", icon: Search },
];
const note = computed(() => (!isLive.value ? "" : screen.value?.keysOn ? "Keys go to your iPhone. F6 steps out." : "Click the phone to type."));

// F6 on the phone: to its buttons. F6 or Esc on the buttons: back to the phone.
const toSide = () => side.value?.querySelector<HTMLElement>("button:not(:disabled)")?.focus();
function sideKey(e: KeyboardEvent) {
  if (e.key !== "F6" && e.key !== "Escape") return;
  e.preventDefault();
  e.stopPropagation();
  screen.value?.focus();
}

onMounted(() => {
  if (stage.value) watcher.observe(stage.value);
  void live.ready();
});
onUnmounted(() => watcher.disconnect());
</script>

<template>
  <section ref="stage" class="live-stage" aria-label="Your iPhone">
    <div v-if="room.height" :class="['live-set', fit.beside ? 'live-beside' : 'live-under', isLive && 'live-on']" :style="{ '--stalk': `${stalk}px` }">
      <div class="live-phone">
        <!-- The logo's stalk, stem and leaf. -->
        <span class="live-stalk" aria-hidden="true" />
        <svg class="live-stem" viewBox="56 14 144 62" aria-hidden="true">
          <path transform="matrix(-1 0 0 1 256 0)" d="M130 56C128 28 154 14 200 18C198 46 172 62 130 56Z" class="live-leaf" />
          <path d="M117 76V40A11 11 0 0 1 139 40V76Z" />
        </svg>
        <div class="live-frame" :style="{ borderRadius: frameRadius }">
          <LiveScreen
            ref="screen"
            :phone="live.phone"
            page
            :held="out || !tug.pageVisible"
            :on-call="onCall"
            :style="{ width: `${fit.width}px`, height: `${fit.height}px` }"
            @out="toSide"
            @settings="tug.openSettings('developer')"
          >
            <section v-if="out" class="live-out" role="status">
              <div class="my-auto flex flex-col items-center gap-2 px-3 py-4 text-center">
                <h1 class="headline text-[17px] leading-tight">In its own window</h1>
                <p class="max-w-[260px] text-[13px] leading-snug text-body">Your iPhone is in a small window of its own right now.</p>
                <button class="btn-primary btn-sm mt-2" @click="bringBack">Bring it back here</button>
                <button class="btn-secondary btn-sm" @click="showWindow">Show the window</button>
              </div>
            </section>
          </LiveScreen>
        </div>
      </div>

      <div ref="side" class="live-side" role="toolbar" aria-label="iPhone buttons" @keydown="sideKey">
        <div class="live-buttons">
          <button v-for="b in BUTTONS" :key="b.id" class="live-button" :disabled="!isLive" :aria-label="b.label" :title="`${b.label} (${b.keys})`" @mousedown.prevent @click="screen?.press(b.id)">
            <component :is="b.icon" :size="17" class="shrink-0" /><span class="live-label">{{ b.label }}</span>
          </button>
        </div>
        <p class="live-note" aria-hidden="true">{{ note }}</p>
        <button v-if="!out" class="live-button" aria-label="Own window" title="Move your iPhone into a small window of its own" @mousedown.prevent @click="ownWindow">
          <PictureInPicture2 :size="17" class="shrink-0" /><span class="live-label">Own window</span>
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.live-stage {
  position: relative;
  min-height: 0;
  flex: 1;
  overflow: hidden;
}
/* Its frame, stalk and stem are bark, as in the logo. On the dark page bark would disappear, so
   there they are lighter: 3 to 1 against the page and against the screen. */
.live-set {
  --frame: var(--color-bark);
  --leaf: color-mix(in srgb, var(--color-muted) 72%, transparent);
  position: absolute;
  inset: 0;
  display: flex;
  justify-content: center;
  gap: 16px;
  padding: 0 16px 16px;
}
:root[data-theme="dark"] .live-set {
  --frame: #96655c;
}
.live-on {
  --leaf: var(--color-leaf);
}
.live-under {
  flex-direction: column;
  align-items: center;
  justify-content: flex-start;
}

.live-phone {
  position: relative;
  flex-shrink: 0;
  padding-top: var(--stalk);
}
.live-stalk {
  position: absolute;
  top: 0;
  left: calc(50% - 2.5px);
  width: 5px;
  height: calc(var(--stalk) - 26px);
  background: var(--frame);
}
.live-stem {
  position: absolute;
  top: calc(var(--stalk) - 39px);
  left: calc(50% - 46px);
  width: 92px;
  height: 40px;
  fill: var(--frame);
}
.live-leaf {
  fill: var(--leaf);
  transition: fill 400ms cubic-bezier(0.22, 1, 0.36, 1);
}
.live-frame {
  padding: 8px;
  background: var(--frame);
}

/* Out in its own window: what the page says in the empty screen. It scrolls if the phone is small. */
.live-out {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  overflow-y: auto;
  scrollbar-width: thin;
  scrollbar-color: rgb(255 244 223 / 0.35) transparent;
}

/* Its buttons, in the menu's own rows. */
.live-side {
  display: flex;
  width: 148px;
  flex-shrink: 0;
  flex-direction: column;
  gap: 8px;
  padding-top: calc(var(--stalk) + 28px);
}
.live-buttons {
  display: flex;
  flex-direction: column;
  gap: 2px;
}
.live-button {
  display: flex;
  height: 36px;
  align-items: center;
  gap: 10px;
  border-radius: 10px;
  padding: 0 10px;
  color: var(--color-body);
  font-size: 13px;
  font-weight: 500;
  white-space: nowrap;
  transition: background-color 150ms cubic-bezier(0.22, 1, 0.36, 1);
}
.live-button:hover:not(:disabled) {
  background: color-mix(in srgb, var(--color-ink) 6%, transparent);
  color: var(--color-ink);
}
.live-button:active:not(:disabled) {
  background: color-mix(in srgb, var(--color-ink) 10%, transparent);
}
.live-button:disabled {
  opacity: 0.55;
}
.live-note {
  margin-top: auto;
  padding: 0 10px;
  color: var(--color-muted);
  font-size: 12px;
  line-height: 1.4;
}

/* Under the phone: its buttons as one row of icons in the middle, and the line below them. */
.live-under .live-side {
  display: grid;
  width: auto;
  height: 64px;
  grid-template-columns: auto auto;
  align-content: start;
  justify-content: center;
  gap: 2px 10px;
  padding-top: 0;
}
.live-under .live-buttons {
  flex-direction: row;
}
.live-under .live-side > .live-button {
  grid-area: 1 / 2;
}
.live-under .live-note {
  grid-area: 2 / 1 / auto / -1;
  min-height: 17px;
  margin: 0;
  padding: 0;
  text-align: center;
}
.live-under .live-label {
  display: none;
}
.live-under .live-button {
  width: 36px;
  justify-content: center;
  padding: 0;
}

@media (prefers-reduced-motion: reduce) {
  .live-leaf,
  .live-button {
    transition: none;
  }
}
</style>
