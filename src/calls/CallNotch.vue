<script setup lang="ts">
// A phone call in the notch. Small it's one row: where the call is, who, how long, and Record. When it has
// something to ask, that's a second row under it, and the first stays as it is. Open, one strip carries the
// recording and the one button that changes it, and under it is where the call plays, and mute. What it says is decided in `callNotch`, when and for how long in
// `useCallNotch`. Classes start with "c-" where the app has one of the same name. `desk`: in the call
// window (src/call), which never has the keyboard, so notes are written in Pickup.
import { computed, onMounted, onUpdated, ref, watch } from "vue";
import { Check, ChevronDown, ChevronUp, Clock, ExternalLink, Laptop, Mic, MicOff, Phone, PhoneOff, Smartphone, Square, User, X } from "lucide-vue-next";
import { avatarTone, duration, initials, isNameless } from "../lib/format";
import { isAway, isLive, type StripButton } from "./callNotch";
import type { CallNotch } from "./useCallNotch";

const props = defineProps<{ call: CallNotch; desk?: boolean }>();
const emit = defineEmits<{ note: [] }>();
const tug = props.call.app;
const root = ref<HTMLElement | null>(null);

const v = computed(() => props.call.view.value!);
const s = computed(() => v.value.strip);
const over = computed(() => !isLive(v.value.phase));
const calling = computed(() => v.value.phase === "calling");
const lost = computed(() => v.value.call.state === "unknown");
const away = computed(() => !over.value && isAway(v.value.call));
const shape = computed(() => (v.value.open ? "card" : s.value?.question ? "ask" : "small"));
const seconds = computed(() => props.call.seconds.value);
const time = computed(() => (seconds.value === null || calling.value ? null : duration(seconds.value)));
const photo = computed(() => (tug.previewsHidden ? null : tug.contactPhoto(v.value.who.name)));
const plain = computed(() => tug.previewsHidden || v.value.who.hidden || isNameless(v.value.who.name));
/** On the desktop a shared screen names nobody, where the app blurs it. */
const nameless = computed(() => props.desk && tug.previewsHidden);
const detail = computed(() => {
  const { where, detail } = nameless.value ? { where: "", detail: "" } : v.value.who;
  if (v.value.two && v.value.phase === "call") return "2 calls at once";
  if (!over.value && !calling.value) return detail;
  const now = over.value ? "call ended" : `calling on ${away.value ? "your iPhone" : "this PC"}…`;
  return where ? `${where}, ${now}` : now[0].toUpperCase() + now.slice(1);
});
const NOTE = "Note for this call";
const noteAsk = computed(() => v.value.phase === "call" && v.value.crm);
const MUTE_THERE = "Mute it on your iPhone while the call is there";
const crmLabel = computed(() => {
  if (!v.value.crm) return null;
  if (v.value.phase === "saved" || v.value.phase === "ended") return "Open in CRM";
  if (v.value.phase === "waiting") return "Open your CRM";
  return over.value ? null : v.value.call.inCrm ? "Open in CRM" : "Open your CRM";
});
// Which of the two places is on. Without the line nothing can be moved from here.
const fixed = computed(() => v.value.call.here === null);
const LABEL: Record<StripButton, string> = { stop: "Stop recording", record: "Record", again: "Try again", cancel: "Don't record", no: "Not now" };
/** Record has its own button in the small shape too, so it's one press. */
const records = computed(() => (s.value?.question ? undefined : s.value?.buttons.find((b) => b === "record" || b === "again")));
/** Pressed while it still rings there: it says so, and a click takes it back. */
const will = computed(() => s.value?.buttons.includes("cancel") === true);
const recordTip = computed(() => (calling.value ? "Records from when they answer" : away.value ? "Brings the call to this PC and records it" : "Record this call"));
/** What the sign says that isn't where the call is. */
const loud = computed(() => (s.value && (over.value || s.value.look !== "off") ? s.value : null));

// When the row is as wide as it may be, the sign gives way before the name is cut.
function fits() {
  const row = root.value?.querySelector<HTMLElement>(".n-pair");
  row?.classList.remove("tight");
  const name = row?.querySelector<HTMLElement>(".nm");
  if (name && name.scrollWidth > name.clientWidth && name.clientWidth < 170) row!.classList.add("tight");
}
onMounted(fits);
onUpdated(fits);

// The button that was pressed is often gone afterwards. The keyboard stays in the notch all the same,
// so Esc still folds it.
let inside = false;
const look = () => `${shape.value} ${s.value?.title}`;
watch(look, () => (inside = root.value?.contains(document.activeElement) ?? false), { flush: "sync" });
watch(
  look,
  () => {
    const at = document.activeElement;
    if (!inside || (at !== document.body && root.value?.contains(at))) return;
    root.value?.querySelector<HTMLElement>(shape.value === "card" ? ".n-card" : "[data-open]")?.focus({ preventScroll: true });
  },
  { flush: "post" },
);
const open = (to: boolean) => props.call.open(to);
function onKey(e: KeyboardEvent) {
  if (e.key !== "Escape" || e.defaultPrevented || shape.value !== "card" || over.value) return;
  e.preventDefault();
  open(false);
}
function onEnter(e: KeyboardEvent) {
  if (e.isComposing) return;
  (e.target as HTMLElement).blur();
}
</script>

<template>
  <div ref="root" class="c-notch" @mouseenter="call.point(true)" @mouseleave="call.point(false)" @keydown="onKey">
    <div v-if="shape !== 'card'" :class="s?.question && 'n-ask'">
      <div data-row :class="!over && (desk || s?.question || records || will || (v.call.muted && !away)) && 'n-pair'">
        <button data-open class="n-row" :title="over ? 'Open' : 'Open the call'" @click="open(true)">
          <span v-if="loud" :class="['sign', `is-${loud.look}`]">
            <i v-if="loud.look === 'rec'" class="dot" />
            <i v-else-if="loud.look === 'off'" class="ring" />
            <i v-else-if="loud.look === 'busy'" class="spin" />
            <component :is="loud.look === 'ok' ? Check : Clock" v-else :size="15" />
            {{ loud.sign ?? loud.title }}
          </span>
          <span v-else :class="['sign is-off', !away && !calling && 'talks']">
            <component :is="away ? Smartphone : calling ? Laptop : Phone" :size="14" />
            <span v-if="calling">Calling<span class="spare"> on {{ away ? "iPhone" : "this PC" }}</span></span>
            <span v-else-if="away">On iPhone</span>
            <span v-else class="spare">On a call</span>
          </span>
          <span v-if="!nameless" class="nm preview-private">{{ v.who.name }}</span>
          <span v-if="time" class="t">{{ time }}</span>
          <ChevronDown :size="15" class="end" />
        </button>
        <button v-if="records" class="pb pb-txt" :title="recordTip" @click="call.strike(records)"><i class="dot still" />Record</button>
        <button v-else-if="will" class="sign is-rec" :title="`${s!.title}. Click to not record`" @click="call.strike('cancel')"><i class="dot still" />Will record</button>
        <!-- Its room stays while the question is up, so End call is in the same place before, during and after it. -->
        <span v-else-if="s?.question" class="pb pb-txt held" aria-hidden="true"><i class="dot still" />Record</span>
        <!-- Its own button, so one click unmutes without opening the card. -->
        <button v-if="v.call.muted && !over && !away" class="sign is-muted" title="Unmute" @click="call.mute()"><MicOff :size="14" />Muted</button>
        <button v-else-if="desk && v.phase === 'call' && !away" class="pb" aria-label="Mute" title="Mute" @click="call.mute()"><Mic :size="15" /></button>
        <button v-if="desk && !over" class="pb pb-end" aria-label="End call" :title="lost ? 'End it on your iPhone' : v.call.ending ? 'Ending' : 'End call'" :disabled="lost || v.call.ending" @click="call.end()"><PhoneOff :size="15" /></button>
      </div>
      <div v-if="s?.question" data-below class="n-q" role="group" :aria-label="s.title">
        <i class="ring" />
        <div class="txt">
          <b>{{ s.title }}</b>
          <span v-if="s.text">{{ s.text }}</span>
        </div>
        <button v-for="b in s.buttons" :key="b" :class="['c-btn c-sm', b === 'no' ? 'c-quiet' : 'c-secondary']" @click="call.strike(b)"><i v-if="b !== 'no'" class="dot still" />{{ LABEL[b] }}</button>
      </div>
    </div>

    <div v-else class="n-card" role="group" tabindex="-1" :aria-label="over ? 'Call ended' : 'On a call'">
      <div class="who">
        <img v-if="photo" :src="photo" alt="" class="av object-cover" />
        <span v-else :class="['av', plain ? 'plain' : avatarTone(v.who.name.trim().toLowerCase())]" aria-hidden="true">
          <Phone v-if="tug.previewsHidden || v.who.hidden" :size="20" />
          <User v-else-if="plain" :size="22" />
          <template v-else>{{ initials(v.who.name) }}</template>
        </span>
        <div class="txt">
          <p class="name preview-private">{{ nameless ? "On a call" : v.who.name }}</p>
          <p v-if="detail" class="detail preview-private">{{ detail }}</p>
        </div>
        <div class="side">
          <span v-if="time" :class="['t t-big', (over || lost) && 'dim']">{{ time }}</span>
          <button v-if="over" class="c-icon" title="Close" aria-label="Close" @click="call.close()"><X :size="16" /></button>
          <button v-else class="c-icon" :title="desk ? 'Make it small' : 'Make it small (Esc)'" aria-label="Make it small" @click="open(false)"><ChevronUp :size="16" /></button>
        </div>
      </div>

      <div v-if="s" :class="['strip', `is-${s.look}`]">
        <i v-if="s.look === 'rec'" class="dot" />
        <i v-else-if="s.look === 'off'" class="ring" />
        <i v-else-if="s.look === 'busy'" class="spin" />
        <component :is="s.look === 'ok' ? Check : Clock" v-else :size="15" class="mark" />
        <div class="txt">
          <b v-if="s.title">{{ s.title }}</b>
          <span v-if="s.text">{{ s.text }}</span>
        </div>
        <button v-for="b in s.buttons" :key="b" :class="['c-btn c-sm', b === 'cancel' || b === 'no' ? 'c-quiet' : 'c-secondary']" @click="call.strike(b)">
          <Square v-if="b === 'stop'" :size="11" fill="currentColor" />
          <i v-else-if="b === 'record' || b === 'again'" class="dot still" />
          {{ LABEL[b] }}
        </button>
      </div>

      <div v-if="v.phase === 'call'" class="sound">
        <div class="place" role="group" aria-label="Where the call is">
          <button :aria-pressed="!away" title="The call is on this PC" :disabled="fixed || lost" @click="call.here(true)"><Laptop :size="15" />This PC</button>
          <button :aria-pressed="away" title="Move the call to your iPhone" :disabled="fixed || lost" @click="call.here(false)"><Smartphone :size="15" />iPhone</button>
        </div>
        <button
          :class="['c-btn c-sm mute', v.call.muted && !away ? 'is-muted' : 'c-secondary']"
          :aria-pressed="v.call.muted && !away"
          :disabled="away"
          :title="away ? MUTE_THERE : undefined"
          @click="call.mute()"
        >
          <component :is="v.call.muted && !away ? MicOff : Mic" :size="15" />{{ v.call.muted && !away ? "Muted" : "Mute" }}
        </button>
      </div>

      <button v-if="desk && noteAsk" class="note-btn" title="Opens Pickup, where you can type" @click="emit('note')">{{ NOTE }}<ExternalLink :size="14" /></button>
      <input
        v-else-if="!desk && noteAsk"
        class="c-input preview-private"
        :placeholder="NOTE"
        :aria-label="NOTE"
        :value="call.draft.value"
        @input="call.type(($event.target as HTMLInputElement).value)"
        @focus="call.typing(true)"
        @blur="call.typing(false)"
        @keydown.enter.prevent="onEnter"
      />

      <div v-if="!over || crmLabel" class="acts">
        <button v-if="!over" class="c-btn c-big c-end" :disabled="lost || v.call.ending" :title="lost ? 'End it on your iPhone' : undefined" @click="call.end()"><PhoneOff :size="17" />{{ v.call.ending ? "Ending" : "End call" }}</button>
        <button v-if="crmLabel" class="c-btn c-big c-secondary" @click="call.openCrm()">{{ crmLabel }}<ExternalLink :size="15" /></button>
      </div>
    </div>
  </div>
</template>

<style scoped>
/* Only what's inside. The bark, its corners and the drop are the notch's own (Notch.vue). */
.c-notch {
  --rec: #ff5f47;
  --ease: cubic-bezier(0.22, 1, 0.36, 1);
  text-align: left;
}
.t { font-variant-numeric: tabular-nums; color: var(--color-ink); }

/* The recording light and its quiet opposite */
.dot, .ring { position: relative; display: inline-block; width: 10px; height: 10px; flex: none; border-radius: 50%; }
.dot { background: var(--rec); }
.dot::after { content: ""; position: absolute; inset: 0; border-radius: 50%; background: var(--rec); animation: light 2s var(--ease) infinite; }
.dot.still { width: 9px; height: 9px; }
.dot.still::after { content: none; }
.ring { box-shadow: inset 0 0 0 1.5px var(--color-muted); }
.spin { width: 12px; height: 12px; flex: none; border-radius: 50%; border: 1.5px solid var(--color-muted); border-top-color: transparent; animation: turn 0.8s linear infinite; }
@keyframes turn { to { transform: rotate(360deg); } }
@keyframes light { 0% { transform: scale(1); opacity: 0.6; } 70%, 100% { transform: scale(2.6); opacity: 0; } }

/* Small shape: sign, who, time */
.n-row { display: flex; align-items: center; gap: 10px; height: 36px; padding: 0 10px 0 6px; border-radius: 0 0 20px 20px; color: var(--color-body); font-size: 13px; font-weight: 500; }
.n-row:hover { background: #341c19; }
.n-row .nm { max-width: 170px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.n-row .end { flex: none; color: var(--color-muted); }
.sign { display: inline-flex; flex: none; align-items: center; gap: 7px; height: 24px; padding: 0 10px 0 8px; border-radius: 12px; color: var(--color-ink); white-space: nowrap; }
.is-rec { background: color-mix(in srgb, var(--color-brand) 30%, var(--color-bark)); }
.is-off, .is-busy { background: var(--color-surface-soft); }
.sign.is-off, .sign.is-busy { background: var(--color-surface-card); }
.is-ok { background: color-mix(in srgb, var(--color-success) 14%, var(--color-bark)); }
.is-wait { background: color-mix(in srgb, var(--color-warning) 14%, var(--color-bark)); }
.is-ok > svg { color: var(--color-success); }
.is-wait > svg { color: var(--color-warning); }

/* What it asks, under its row */
.n-ask .n-row { flex: 1 1 auto; border-radius: 0; }
.n-q { display: flex; align-items: center; gap: 10px; min-height: 45px; padding: 6px 8px 6px 14px; border-top: 1px solid var(--color-hairline); }
.txt { flex: 1; min-width: 0; }
.txt b { display: block; font-size: 13px; line-height: 18px; font-weight: 600; color: var(--color-ink); }
.txt > span { display: block; font-size: 13px; line-height: 18px; color: var(--color-body); text-wrap: balance; white-space: pre-line; }

/* Open shape: the ringing card without the scrim */
.n-card { width: 400px; padding: 16px; outline: none; }
.who { display: flex; align-items: center; gap: 12px; }
.av { display: grid; place-items: center; width: 48px; height: 48px; flex: none; border-radius: 50%; font-size: 14px; font-weight: 500; }
.av.plain { background: var(--color-surface-strong); color: var(--color-ink); }
.name { margin: 0; font-size: 20px; line-height: 1.2; font-weight: 600; letter-spacing: -0.01em; color: var(--color-ink); overflow-wrap: anywhere; text-wrap: balance; }
.detail { margin: 2px 0 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-size: 13px; line-height: 18px; color: var(--color-muted); }
.side { display: flex; align-items: center; gap: 4px; align-self: flex-start; margin: -2px -4px 0 0; }
.t-big { font-size: 20px; line-height: 28px; font-weight: 600; }
.t-big.dim { color: var(--color-muted); }
.strip { display: flex; align-items: center; gap: 10px; min-height: 44px; margin-top: 14px; padding: 6px 6px 6px 12px; border-radius: 10px; }
.strip .txt { padding: 4px 0; }
.strip .mark { flex: none; }
.strip.is-rec b { font-size: 15px; }
.c-input { display: block; width: 100%; height: 36px; margin-top: 8px; padding: 0 12px; border: 1px solid var(--color-hairline); border-radius: 8px; background: var(--color-raised); color: var(--color-ink); font-size: 14px; }
.c-input::placeholder { color: var(--color-muted); }
/* Where the call is, and mute */
.sound { display: flex; align-items: center; justify-content: space-between; gap: 8px; margin-top: 8px; }
.place { display: inline-flex; padding: 2px; border-radius: 8px; background: var(--color-surface-soft); }
.place button { display: inline-flex; align-items: center; gap: 6px; height: 28px; padding: 0 12px 0 10px; border-radius: 6px; color: var(--color-muted); font-size: 13px; font-weight: 500; }
.place button:hover:enabled { color: var(--color-ink); }
.place button[aria-pressed="true"] { background: var(--color-surface-strong); color: var(--color-ink); }
.place button:disabled { cursor: default; }
.mute { min-width: 92px; }
.is-muted { background: color-mix(in srgb, var(--color-warning) 24%, var(--color-bark)); color: var(--color-ink); }
.c-btn.is-muted { box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--color-warning) 50%, var(--color-bark)); }
.is-muted > svg { color: var(--color-warning); }
.n-pair { display: flex; align-items: center; padding-right: 6px; }
.n-pair .n-row { border-radius: 0 0 0 20px; }
.n-pair .n-row, .n-pair .nm { min-width: 0; }
.n-ask .n-pair .n-row { border-radius: 0; }
.tight .spare { display: none; }
.tight .talks { padding: 0 7px; }
.n-pair > button.sign { margin-left: 2px; }
/* In the call window: Mute and End call in the small shape, so neither needs the card */
.pb { display: grid; place-items: center; width: 28px; height: 28px; flex: none; border-radius: 8px; color: var(--color-body); }
.pb:hover:enabled { background: var(--color-surface-card); color: var(--color-ink); }
.pb:disabled { color: var(--color-surface-strong); cursor: default; }
/* Record: the light and the word */
.pb-txt { display: inline-flex; align-items: center; gap: 7px; width: auto; margin-left: 2px; padding: 0 10px 0 9px; background: var(--color-raised); box-shadow: inset 0 0 0 1px var(--color-hairline); font-size: 13px; font-weight: 500; white-space: nowrap; }
.pb-txt.held { visibility: hidden; }
.pb-end, .pb-end:hover:enabled { width: 36px; margin-left: 6px; border-radius: 8px 8px 14px 8px; background: var(--color-decline); color: #fff; }
.pb-end:hover:enabled { opacity: 0.9; }
.pb-end:disabled { background: var(--color-surface-card); color: var(--color-muted); }
.floats .n-row { border-radius: 20px; }
.floats .n-pair .n-row { border-radius: 20px 0 0 20px; }
.floats .pb-end { border-radius: 8px 14px 14px 8px; }
.note-btn { display: flex; align-items: center; justify-content: space-between; width: 100%; height: 36px; margin-top: 8px; padding: 0 12px; border: 1px solid var(--color-hairline); border-radius: 8px; background: var(--color-raised); color: var(--color-muted); font-size: 14px; }
.note-btn:hover { background: var(--color-surface-card); color: var(--color-ink); }
button.sign { font-size: 13px; font-weight: 500; }
.acts { display: flex; gap: 8px; margin-top: 12px; }

.c-btn { display: inline-flex; align-items: center; justify-content: center; gap: 7px; flex: none; height: 36px; padding: 0 16px; border-radius: 8px; font-size: 13px; font-weight: 500; white-space: nowrap; transition: background-color 0.12s, opacity 0.12s; }
.c-sm { height: 32px; padding: 0 12px; border-radius: 6px; }
.c-big { height: 40px; flex: 1; border-radius: 10px; }
.c-secondary { background: var(--color-raised); color: var(--color-ink); box-shadow: inset 0 0 0 1px var(--color-hairline); }
.c-secondary:hover { background: var(--color-surface-card); }
.c-quiet { color: var(--color-ink); }
.c-quiet:hover { background: var(--color-surface-card); }
.c-btn + .c-quiet { margin-left: -4px; }
.c-end { background: var(--color-decline); color: #fff; }
.c-end:hover { opacity: 0.9; }
.c-btn:disabled { background: var(--color-surface-card); color: var(--color-muted); cursor: default; opacity: 1; }
.c-icon { display: grid; place-items: center; width: 28px; height: 28px; flex: none; border-radius: 6px; color: var(--color-muted); }
.c-icon:hover { background: var(--color-surface-card); color: var(--color-ink); }
@media (prefers-reduced-motion: reduce) { .dot::after, .spin { animation: none; } }
</style>
