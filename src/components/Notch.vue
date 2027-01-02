<script setup lang="ts">
// The notch: what is happening on the iPhone right now. While nothing is, there is no notch at all.
// It drops out of the top edge of the window for one thing at a time (lib/notch): something to unlock
// on the phone, a fresh code, a Drop transfer, a text that just came in, a song that just started, and goes back up after. A
// ringing call comes down the same way (IncomingCall).
// How the phone is doing (its name, battery, music controls, switches) is the phone panel's.
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from "vue";
import { Check, Copy, FolderDown, LoaderCircle, Music2, Pause, Play, ScanFace, X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useTugboatStore } from "../stores/tugboat";
import { useAlbumArtStore } from "../stores/albumArt";
import { recentCodes } from "../lib/codeFeed";
import { senderName, threadKey } from "../lib/format";
import { previewOf, textContent } from "../lib/messageType";
import { on } from "../lib/ipc";
import { playPauseCommand } from "../lib/media";
import { dropLine, MOMENT_MS } from "../lib/notch";
import { useNow } from "../lib/useNow";
import CallNotch from "../calls/CallNotch.vue";
import { useCallNotch } from "../calls/useCallNotch";

const tug = useTugStore();
const tugboat = useTugboatStore();
const albumArt = useAlbumArtStore();
const root = ref<HTMLElement | null>(null);

// ---- What Pickup waits for the owner to unlock, for as long as it waits ----
const unlock = ref<string | null>(null);
let stop: (() => void) | undefined;
onMounted(async () => {
  const waiting = await on("phone-waiting", (what) => (unlock.value = what));
  // From the call window, which has no keyboard.
  const note = await on("call-note", async () => {
    call.open(true);
    await nextTick();
    root.value?.querySelector<HTMLElement>(".c-input")?.focus();
  });
  stop = () => (waiting(), note());
});

// ---- A fresh code: until it's copied (from anywhere) or put away, for as long as codes last ----
const FRESH_MS = 10 * 60_000;
const now = useNow(() => true, 15_000);
const putAway = ref(new Set<string>());
const code = computed(() => {
  const c = recentCodes(tug.messages, tug.notifications, { now: now.value, contacts: tug.contacts })[0];
  return c && now.value - c.at < FRESH_MS && !putAway.value.has(c.key) ? c : null;
});
const dismiss = (key: string) => (putAway.value = new Set([...putAway.value, key]));
const copied = computed(() => code.value !== null && tug.lastCopied === code.value.code.code);
let copiedTimer: number | undefined;
watch(copied, (yes) => {
  window.clearTimeout(copiedTimer);
  const key = code.value?.key;
  if (yes && key) copiedTimer = window.setTimeout(() => dismiss(key), 1500);
});

// ---- A moment: a text that just came in, or a song that just started. Shown, then gone. ----
const moment = ref<"text" | "track" | null>(null);
let momentTimer: number | undefined;
function show(what: "text" | "track") {
  moment.value = what;
  window.clearTimeout(momentTimer);
  momentTimer = window.setTimeout(() => (moment.value = null), MOMENT_MS);
}
function rest() {
  window.clearTimeout(momentTimer);
  moment.value = null;
}

const text = computed(() => tug.newText);
const textKey = computed(() => (text.value ? threadKey(text.value) : null));
watch(
  () => text.value?.id,
  (id) => {
    // Not for the conversation that's open in front of you.
    if (id == null || (textKey.value && tug.threadInFront(textKey.value))) return;
    show("text");
  },
);
function openText() {
  if (textKey.value) tug.openThread(textKey.value);
  rest();
}

const playing = computed(() => tug.status.services.media && tug.nowPlaying.title != null && tug.nowPlaying.state === "playing");
watch(
  () => (playing.value ? tug.nowPlaying.title : null),
  (title, before) => {
    if (title && before !== undefined) show("track");
    else if (!title && moment.value === "track") rest();
  },
);
function playPause() {
  tug.media(playPauseCommand(tug.nowPlaying));
  show("track");
}

const drop = computed(() => dropLine(tugboat.status));
const happening = () => ({
  unlock: unlock.value !== null,
  code: code.value !== null,
  drop: drop.value !== null && !tugboat.open,
  text: moment.value === "text" && text.value !== null,
  track: moment.value === "track" && tug.nowPlaying.title != null,
});
// Behind another window it lets a call go: that has its own window on the desktop then.
const call = useCallNotch(happening, () => code.value?.key ?? null, tug, () => !tug.windowFocused);
const state = computed(call.decide);
/** The shape it has: a state that comes in more than one says which. */
const shape = () => `${state.value} ${state.value === "call" ? call.shape.value : ""}`;
// What it shows, kept while it goes back up so it leaves with its content still in it.
const live = computed(() => ({ state: state.value, unlock: unlock.value, code: code.value, drop: drop.value, text: text.value }));
const v = shallowRef(live.value);
watch(live, (x) => x.state !== "rest" && (v.value = x));

/** Read out when it changes; the parts on screen change too often to be read themselves. */
const spoken = computed(() => {
  if (state.value === "call") return call.spoken.value;
  if (state.value === "unlock") return unlock.value ?? "";
  if (state.value === "code") return `New code from ${tug.previewsHidden ? "a message" : code.value?.sender}`;
  if (state.value === "drop") return "Drop is moving files";
  if (state.value === "text") return tug.previewsHidden ? "New text" : `New text from ${senderName(text.value?.title ?? "")}`;
  return state.value === "track" ? `Now playing ${tug.trackView.title ?? ""}` : "";
});

onUnmounted(() => {
  stop?.();
  window.clearTimeout(copiedTimer);
  window.clearTimeout(momentTimer);
});

// It grows from the shape it had to the one it needs, rather than jumping (transform only).
let before: DOMRect | undefined;
watch(shape, () => (before = root.value?.getBoundingClientRect()), { flush: "sync" });
watch(shape, async (to, was) => {
  await nextTick();
  const el = root.value;
  if (!el || !before || was.startsWith("rest") || to.startsWith("rest") || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const after = el.getBoundingClientRect();
  const from = `scale(${before.width / after.width}, ${before.height / after.height})`;
  el.animate([{ transform: from }, { transform: "none" }], { duration: 220, easing: "cubic-bezier(0.22, 1, 0.36, 1)" });
});
</script>

<template>
  <!-- In a narrow window it hangs between the rail and the top strip's buttons. A call is wider
       than that room, and has the middle of the window as before. -->
  <div :class="['pointer-events-none fixed inset-x-0 top-0 z-40 flex justify-center', v.state !== 'call' && 'max-two:right-[92px] max-two:left-16']">
    <p class="sr-only" role="status">{{ spoken }}</p>
    <Transition enter-active-class="animate-hang-in" leave-active-class="animate-hang-out">
      <section
        v-if="state !== 'rest'"
        ref="root"
        aria-label="Happening on your iPhone"
        :class="['bark hang pointer-events-auto max-w-[min(440px,100%)] min-w-0', tug.previewsHidden && 'previews-hidden']"
      >
      <p v-if="v.state === 'unlock' && v.unlock" class="flex h-9 items-center gap-2 px-4 text-[13px] font-medium text-ink">
        <ScanFace :size="15" class="shrink-0" />
        <span class="truncate">{{ v.unlock }}</span>
      </p>

      <div v-else-if="v.state === 'code' && v.code" class="flex h-12 items-center gap-1 pr-2 pl-4">
        <span class="preview-private max-w-[120px] min-w-0 truncate text-[12px] text-muted max-two:hidden">{{ v.code.sender }}</span>
        <span class="preview-private selectable digits mx-2 max-two:ml-0">{{ v.code.code.shown }}</span>
        <button class="btn-primary btn-sm w-24 shrink-0 max-two:w-9 max-two:px-0" :title="copied ? 'Copied' : 'Copy'" @click="tug.copyCode(v.code.code.code, v.code.from)">
          <component :is="copied ? Check : Copy" :size="14" />
          <span class="max-two:sr-only">{{ copied ? "Copied" : "Copy" }}</span>
        </button>
        <button class="btn-icon" aria-label="Put this code away" title="Put away. It stays in Codes" @click="dismiss(v.code.key)">
          <X :size="15" />
        </button>
      </div>

      <button
        v-else-if="v.state === 'drop' && v.drop"
        class="flex h-9 w-[280px] max-w-full items-center gap-2 rounded-b-[20px] px-4 text-left text-[13px] font-medium text-ink"
        title="Open Drop"
        @click="tugboat.show()"
      >
        <FolderDown :size="15" class="shrink-0" />
        <span class="preview-private min-w-0 flex-1 truncate">{{ v.drop.text }}</span>
        <LoaderCircle v-if="v.drop.percent === null" :size="14" class="shrink-0 animate-spin text-muted" />
        <template v-else>
          <span class="h-1 w-16 shrink-0 overflow-hidden rounded-full bg-surface-strong" aria-hidden="true">
            <span class="block h-full origin-left bg-success transition-transform duration-300" :style="{ transform: `scaleX(${v.drop.percent / 100})` }" />
          </span>
          <span class="w-8 shrink-0 text-right text-[12px] tabular-nums">{{ v.drop.percent }}%</span>
        </template>
      </button>

      <div v-else-if="v.state === 'text' && v.text" class="flex h-11 w-[360px] max-w-full items-center gap-1 pr-2">
        <button class="flex h-full min-w-0 flex-1 flex-col justify-center rounded-bl-[20px] pl-4 text-left leading-tight" title="Open the conversation" @click="openText">
          <span class="preview-private truncate text-[12px] font-medium text-ink">{{ senderName(v.text.title) }}</span>
          <span class="preview-private truncate text-[12px] text-muted">{{ previewOf(textContent(v.text.message)) }}</span>
        </button>
        <button class="btn-icon" aria-label="Put this text away" title="Put away. It stays in Messages" @click="rest">
          <X :size="15" />
        </button>
      </div>

      <div v-else-if="v.state === 'track'" class="flex h-9 w-[240px] max-w-full items-center gap-2 pr-2 pl-3 text-[13px] font-medium text-ink">
        <img v-if="albumArt.src" :src="albumArt.src" alt="" class="size-6 shrink-0 rounded object-cover" />
        <Music2 v-else :size="15" class="shrink-0" />
        <span class="min-w-0 flex-1 truncate">{{ tug.trackView.title }}</span>
        <button class="btn-icon text-ink" :aria-label="playing ? 'Pause' : 'Play'" @click="playPause">
          <component :is="playing ? Pause : Play" :size="16" fill="currentColor" stroke-width="1" />
        </button>
      </div>
      <CallNotch v-else-if="v.state === 'call' && call.view.value" :call="call" />
      </section>
    </Transition>
  </div>
</template>
