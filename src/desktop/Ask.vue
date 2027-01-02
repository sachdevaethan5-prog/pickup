<script setup lang="ts">
// What an AI tool asks before it texts someone, sends files or touches the iPhone, on the desktop instead of
// in Pickup's own window (components/ToolConfirmCard.vue is that one). All of it is there to read: the whole
// message, every file, every step, what is typed, and the phone's screen with the spot, small and close up.
// When yes and no work, and that an answer is for this one, is in `useDesktop`. The window never has the
// keyboard, so it's the mouse alone. All of the text was written by other people and is shown as text.
import { computed, onScopeDispose, ref } from "vue";
import { EyeOff, LoaderCircle } from "lucide-vue-next";
import { askerName, countdown, fileFrom, filesQuestion, secondsLeft } from "../lib/devtools";
import { formatAddress } from "../lib/format";
import { formatSize } from "../lib/tugboat";
import type { useDesktop } from "./useDesktop";

const props = defineProps<{ win: ReturnType<typeof useDesktop> }>();
const { ask, asking, sure, clock, answered, refused } = props.win;

/** The close-up is this many times as wide as it's high. */
const CLOSE = 3.2;

const now = ref(Date.now());
const ticking = window.setInterval(() => (now.value = Date.now()), 500);
onScopeDispose(() => window.clearInterval(ticking));
const left = computed(() => (ask.value ? countdown(secondsLeft(ask.value.expiresAt, now.value)) : ""));

const phone = computed(() => (ask.value?.kind === "phone" ? ask.value : null));
const sends = computed(() => !!ask.value && ask.value.kind !== "phone");
const number = computed(() => (ask.value?.kind === "text" ? formatAddress(ask.value.toAddress) : ""));
const pressed = computed(() => answered.value === asking.value);
/** The picture is on the screen, and how high it is for its width. */
const shape = ref<number | null>(null);
const there = computed(() => shape.value !== null && !!phone.value?.image && props.win.drawn.value === phone.value.image);
function drew(e: Event) {
  const img = e.target as HTMLImageElement;
  shape.value = img.naturalHeight / (img.naturalWidth || 1);
  props.win.drawn.value = phone.value?.image ?? "";
}
const spot = computed(() => {
  const m = phone.value?.mark;
  return m ? { left: `${m.x / 10}%`, top: `${m.y / 10}%`, width: `${m.w / 10}%`, height: `${m.h / 10}%` } : null;
});
/** The same picture, moved and enlarged so the spot is in the middle of a low box and its words can be read. */
const close = computed(() => {
  const m = phone.value?.mark;
  if (!m || !there.value) return null;
  // Never less than about the size it has on the phone, so a small button isn't blown up.
  const part = Math.min(1, Math.max(0.62, m.w / 1000 + 0.12));
  const high = (shape.value! * CLOSE) / part;
  const at = (middle: number, size: number) => Math.min(0, Math.max(100 - size * 100, 50 - middle * size * 100));
  return { width: `${100 / part}%`, left: `${at((m.x + m.w / 2) / 1000, 1 / part)}%`, top: `${at((m.y + m.h / 2) / 1000, high)}%` };
});

/** Whether the box holds more than it shows. */
const more = ref(false);
const box = (el: unknown) => void (more.value = el instanceof HTMLElement && el.scrollHeight > el.clientHeight + 1);
</script>

<template>
  <section :class="['ask bark hang', !ask && 'covered', shape !== null && shape < 1 && 'turned']" role="alertdialog" aria-labelledby="ask-what" aria-describedby="ask-all">
    <template v-if="!ask">
      <div class="a-cover">
        <span class="a-sign" aria-hidden="true"><EyeOff :size="17" /></span>
        <p><b id="ask-what">An AI tool asks something</b><span id="ask-all">Covered while your screen is shared.</span></p>
      </div>
      <p v-if="refused" class="a-bad" role="status">{{ refused }}</p>
      <div class="a-two">
        <button class="a-btn a-no" :disabled="pressed" @click="win.answer(asking!, false)">Don't do it</button>
        <button class="a-btn a-no" :disabled="pressed" @click="win.uncover()">Show it</button>
      </div>
    </template>

    <template v-else>
      <div v-if="phone" class="a-pic">
        <img v-if="phone.image" :src="phone.image" alt="Your iPhone's screen now" draggable="false" @load="drew" />
        <p v-else role="status"><LoaderCircle :size="16" class="animate-spin" />Getting your screen</p>
        <i v-if="spot && there" class="a-spot dims" :style="spot" />
      </div>

      <div class="a-col">
        <p class="a-who">{{ askerName(ask.tool) }} {{ ask.kind === "text" ? "wants to text" : "asks" }}</p>
        <p id="ask-what" class="a-what">
          <template v-if="ask.kind === 'text'">{{ ask.toName }}<span v-if="number !== ask.toName" class="a-num">{{ number }}</span></template>
          <template v-else-if="ask.kind === 'files'">{{ filesQuestion(ask.files) }}</template>
          <template v-else>{{ ask.sentence }}</template>
        </p>

        <div id="ask-all" class="a-all">
          <p v-if="ask.kind === 'text'" :ref="box" class="a-box" aria-label="The message">{{ ask.message }}</p>
          <ul v-else-if="ask.kind === 'files'" :ref="box" class="a-box" aria-label="The files">
            <li v-for="(f, i) in ask.files" :key="i">
              <span class="a-file"><span>{{ f.name }}</span><span>{{ formatSize(f.size) }}</span></span>
              <span class="a-from">{{ fileFrom(f) }}</span>
            </li>
          </ul>
          <ol v-else-if="ask.steps.length" :ref="box" class="a-box" aria-label="The steps">
            <li v-for="(s, i) in ask.steps" :key="i"><span class="a-n">{{ i + 1 }}</span><span>{{ s.sentence }}<span v-if="s.text !== null" class="a-typed">{{ s.text }}</span></span></li>
          </ol>
          <p v-else-if="ask.text !== null" :ref="box" class="a-box" aria-label="What will be typed">{{ ask.text }}</p>
          <p v-if="more" class="a-note warn">
            {{ ask.kind === "files" ? "More files than fit. Scroll through all of them before you send." : ask.kind === "phone" && ask.steps.length ? "More steps than fit. Scroll through all of them before you say yes." : `Longer than the box. Scroll through all of it before you ${sends ? "send" : "say yes"}.` }}
          </p>
          <p v-if="phone?.steps.length" class="a-note">You're asked again before it sends, buys, deletes or changes anything.</p>
          <div v-if="spot" class="a-close" aria-hidden="true">
            <div v-if="close" :style="close"><img :src="phone!.image" alt="" draggable="false" /><i class="a-spot" :style="spot" /></div>
          </div>
        </div>

        <p v-if="refused" class="a-bad" role="status">{{ refused }}</p>
        <p class="a-note a-left">Closes in <span>{{ left }}</span> without {{ sends ? "sending" : "doing it" }}.</p>
        <div class="a-two">
          <button class="a-btn a-no" :disabled="pressed" @click="win.answer(ask.id, false)">{{ sends ? "Don't send" : "Don't do it" }}</button>
          <button class="a-btn a-yes" :disabled="pressed || !sure" @click="win.answer(ask.id, true)">
            <i v-if="!sure && (!phone || there)" :key="clock" class="a-fill" />{{ sends ? "Send" : "Do it" }}
          </button>
        </div>
      </div>
    </template>
  </section>
</template>

<style scoped>
.ask { --ease: cubic-bezier(0.2, 0.8, 0.2, 1); display: flex; gap: 12px; width: 400px; padding: 12px; text-align: left; }
.ask.covered, .ask.turned { flex-direction: column; }
.a-col { display: flex; flex: 1; flex-direction: column; min-width: 0; }

/* The phone's screen, whole: where on it the spot is. */
.a-pic { position: relative; flex: none; align-self: flex-start; overflow: hidden; border-radius: 4px; box-shadow: 0 0 0 1px var(--color-hairline); }
.a-pic img { display: block; width: auto; height: 200px; }
.turned .a-pic img { width: 100%; height: auto; }
.a-pic p { display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; width: 92px; height: 200px; padding: 0 8px; background: var(--color-surface-card); color: var(--color-muted); font-size: 12px; line-height: 16px; text-align: center; }
/* Always this yellow with a dark line around it, so it shows on any screen. */
.a-spot { position: absolute; border-radius: 3px; box-shadow: 0 0 0 2px #fce100, 0 0 0 3px rgb(0 0 0 / 70%); }
.a-spot.dims { box-shadow: 0 0 0 2px #fce100, 0 0 0 3px rgb(0 0 0 / 70%), 0 0 0 999px rgb(0 0 0 / 45%); }
/* And the spot close up: what's written on it. The room is kept while the picture comes. */
.a-close { position: relative; aspect-ratio: 3.2; overflow: hidden; border-radius: 4px; background: var(--color-surface-card); box-shadow: 0 0 0 1px var(--color-hairline); }
.a-close > div { position: absolute; }
.a-close img { display: block; width: 100%; }

.a-who { overflow: hidden; font-size: 12px; line-height: 16px; color: var(--color-muted); text-overflow: ellipsis; white-space: nowrap; }
.a-what { margin-top: 2px; overflow-wrap: anywhere; font-size: 16px; line-height: 22px; font-weight: 600; color: var(--color-ink); }
.a-num { margin-left: 8px; font-size: 14px; font-weight: 400; color: var(--color-muted); font-variant-numeric: tabular-nums; }
.a-all { display: flex; flex-direction: column; gap: 8px; margin: 8px 0; }
.a-box { max-height: 132px; padding: 6px 10px; overflow: hidden auto; overflow-wrap: anywhere; border-radius: 4px; background: var(--color-surface-card); color: var(--color-ink); font-size: 14px; line-height: 20px; white-space: pre-wrap; }
ol.a-box { max-height: 172px; }
.a-box li { display: flex; gap: 8px; white-space: normal; }
ul.a-box li { flex-direction: column; gap: 0; }
ul.a-box li + li { margin-top: 6px; }
.a-n { flex: none; width: 12px; color: var(--color-muted); font-variant-numeric: tabular-nums; }
.a-typed { display: block; white-space: pre-wrap; font-weight: 600; }
.a-file { display: flex; align-items: baseline; gap: 8px; }
.a-file > :first-child { flex: 1; min-width: 0; }
.a-file > :last-child, .a-from { color: var(--color-muted); }
.a-from { font-family: ui-monospace, "Cascadia Mono", Consolas, monospace; font-size: 12px; line-height: 16px; }
.a-note, .a-bad { font-size: 12px; line-height: 16px; color: var(--color-muted); }
.a-note.warn { color: var(--color-warning); }
.a-bad { margin-bottom: 6px; color: var(--color-error); }
.a-left { margin-top: auto; }
.a-left span { font-variant-numeric: tabular-nums; }

/* No on the left, yes on the right, always. */
.a-two { display: grid; grid-template-columns: 1fr 1fr; gap: 6px; margin-top: 8px; }
.a-btn { position: relative; height: 32px; overflow: hidden; border-radius: 4px; font-size: 14px; white-space: nowrap; transition: background-color 0.08s linear; }
.a-no { background: var(--color-raised); box-shadow: inset 0 0 0 1px var(--color-hairline); color: var(--color-ink); }
.a-no:hover:enabled { background: var(--hover); }
.a-yes { background: var(--accent); color: var(--on-accent); font-weight: 600; }
.a-yes:hover:enabled { background: color-mix(in srgb, var(--accent) 88%, var(--color-ink)); }
.a-btn:disabled { cursor: default; }
.a-yes:disabled { background: var(--color-surface-soft); box-shadow: inset 0 0 0 1px var(--color-hairline); color: var(--off); }
/* It fills while a press would still do nothing, and starts over with that moment. */
.a-fill { position: absolute; inset: 0; transform-origin: left; background: color-mix(in srgb, var(--accent) 30%, transparent); animation: a-fill 1.5s linear both; }
@keyframes a-fill { from { transform: scaleX(0); } }

/* Covered: that there's a question, and nothing of it. */
.a-cover { display: flex; align-items: center; gap: 10px; }
.a-cover p { display: flex; flex-direction: column; min-width: 0; font-size: 12px; line-height: 16px; color: var(--color-muted); }
.a-cover b { font-size: 14px; line-height: 20px; font-weight: 600; color: var(--color-ink); }
.a-sign { display: grid; place-items: center; flex: none; width: 36px; height: 36px; border-radius: 50%; background: var(--color-surface-card); color: var(--color-ink); }
.covered .a-two { margin-top: 0; }
@media (prefers-reduced-motion: reduce) { .a-fill { display: none; } }
</style>
