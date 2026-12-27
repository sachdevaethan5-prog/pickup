<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { MessageCircle, Phone, PhoneIncoming, PhoneMissed, PhoneOutgoing } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { callsEmptyHint } from "../lib/availability";
import { callLabels } from "../lib/commands";
import { callApp, callKey, callKeys, callName, callTime, clockTime, dayLabel, formatAddress, MESSAGES_APP } from "../lib/format";
import { preservedScrollTop } from "../lib/scroll";
import { useRevealMore } from "../lib/useRevealMore";
import type { CallDirection, CallRecord } from "../types/protocol";
import AppAvatar from "./AppAvatar.vue";
import EmptyState from "./EmptyState.vue";

// Recents from the iPhone (PBAP call history): who, which way, when. Message anyone back.
// Click a person to call them: back from their missed call, or by dialing when this PC can (Settings › Calls).
const tug = useTugStore();
// Calls placed on the phone send nothing tug can see, so while this list is open (and tug is
// on screen) ask for it every few seconds; the backend keeps pulls at least 10 s apart.
const LIVE_MS = 10_000;
let live: number | undefined;
onMounted(() => {
  tug.refreshCalls();
  live = window.setInterval(() => document.visibilityState === "visible" && tug.refreshCalls(), LIVE_MS);
});
onUnmounted(() => window.clearInterval(live));

const nameFor = computed(() => new Map(tug.contacts.map((c) => [c.address, c.name])));
// A page of calls at first, more as you scroll (the phone can list hundreds): opening Calls then
// builds the rows on screen, not the whole history.
const scroller = ref<HTMLElement | null>(null);
const limit = useRevealMore(scroller, "callsEnd", 40);
const missedOnly = ref(false);
const listed = computed(() => (missedOnly.value ? tug.calls.filter((c) => c.direction === "missed") : tug.calls));
const rows = computed(() => listed.value.slice(0, limit.value));

// A stable key per call so a new call at the top doesn't re-key (and so re-render) every row below
// it. Built from the same objects the list shows, so a per-render identity lookup is enough.
const keyMap = computed(() => {
  const keys = callKeys(tug.calls);
  const m = new Map<CallRecord, string>();
  tug.calls.forEach((c, i) => m.set(c, keys[i]));
  return m;
});
const keyOf = (c: CallRecord) => keyMap.value.get(c) ?? callKey(c);

// Arriving from search (Ctrl+K's "Show in Calls", `c<key>`): reveal the call if it's further down
// than the rows built so far, scroll to it and briefly highlight it.
const flashed = ref<string | null>(null);
watch(
  () => tug.focusItem,
  async (item) => {
    if (!item?.startsWith("c")) return;
    tug.focusItem = null;
    const key = item.slice(1);
    const at = tug.calls.findIndex((c) => keyOf(c) === key);
    if (at < 0) return;
    missedOnly.value = false;
    limit.value = Math.max(limit.value, at + 1);
    await nextTick();
    // After the place-keeping below has settled the rows just revealed, or it would undo the scroll.
    window.setTimeout(() => {
      const row = [...(scroller.value?.querySelectorAll<HTMLElement>("[data-call]") ?? [])].find((el) => el.dataset.call === key);
      if (!row) return;
      row.scrollIntoView({ block: "center" });
      flashed.value = key;
      window.setTimeout(() => (flashed.value = null), 1800);
    });
  },
  { immediate: true },
);

// Hold the reader's place as calls arrive. The list is newest-first, so a new call lands at the top:
// left alone the viewport would slide down by the new row's height. Measure before the DOM updates
// (this watcher runs pre-flush), then restore — stay pinned at the top if they were already there
// (so the newest call is seen), otherwise keep the rows under their eye still.
const topKey = (calls: CallRecord[]): string | undefined => (calls[0] ? callKey(calls[0]) : undefined);
watch(rows, async (next, prev) => {
  const el = scroller.value;
  if (!el) return;
  const prevTop = el.scrollTop;
  const prevHeight = el.scrollHeight;
  const prependedAtTop = topKey(next) !== topKey(prev ?? []);
  await nextTick();
  const after = scroller.value;
  if (!after) return;
  const top = preservedScrollTop({ prevTop, prevHeight, newHeight: after.scrollHeight, prependedAtTop });
  if (top !== null) after.scrollTop = top;
});

const DIRECTION: Record<CallDirection, { label: string; icon: typeof Phone }> = {
  incoming: { label: "Incoming", icon: PhoneIncoming },
  outgoing: { label: "Outgoing", icon: PhoneOutgoing },
  missed: { label: "Missed", icon: PhoneMissed },
};

// Each call's name and call route, worked out once when the calls, contacts or notifications
// change rather than several times per row on every render.
const names = computed(() => new Map(tug.calls.map((c) => [c, callName(c, nameFor.value)])));
const routes = computed(() => new Map(tug.calls.map((c) => [c, tug.callRoute(name(c), c.number, c)])));
const name = (c: CallRecord) => names.value.get(c) ?? callName(c, nameFor.value);
const route = (c: CallRecord) => (routes.value.has(c) ? routes.value.get(c)! : tug.callRoute(name(c), c.number, c));
/** "FaceTime", for a call that came through an app other than Phone. */
const via = (c: CallRecord) => (callApp(c) ? tug.appNameFor(callApp(c)!) : null);
const labels = (c: CallRecord) => callLabels(name(c), c, route(c), via(c));
// Every row with a number can be clicked: it calls when tug can, and says why when it can't
// (rows that look tappable but do nothing were confusing).
// A row places a call with one click, so a stray click mustn't: not the second click of a
// double-click (a Ctrl+K result double-clicked lands its second click on whatever row is under the
// pointer here), and not one in the moment after Calls opens or a search jumps into it.
const SETTLE_MS = 700;
let shownAt = Date.now();
watch(
  () => [tug.view, tug.focusItem],
  () => (shownAt = Date.now()),
);
function callFrom(c: CallRecord, e?: MouseEvent) {
  if ((e && e.detail > 1) || Date.now() - shownAt < SETTLE_MS) return;
  if (c.number) void tug.callPerson(name(c), c.number, c);
}
// The number goes under the name only when the name isn't the number already.
const showNumber = (c: CallRecord) => !!c.number && name(c) !== formatAddress(c.number);
const time = (c: CallRecord) => {
  const at = callTime(c);
  return at ? clockTime(at) : "";
};
// The rows on screen, a block per day, newest day first (the list already is).
const days = computed(() => {
  const out: Array<{ day: string; calls: CallRecord[] }> = [];
  for (const c of rows.value) {
    const at = callTime(c);
    const day = at ? dayLabel(at) : "Earlier";
    if (out.at(-1)?.day === day) out.at(-1)!.calls.push(c);
    else out.push({ day, calls: [c] });
  }
  return out;
});
const missed = computed(() => tug.calls.reduce((n, c) => n + (c.direction === "missed" ? 1 : 0), 0));

// Same answer as the Sync Contacts switch (lib/availability): never "turn it on" while it's on.
const emptyHint = computed(() => callsEmptyHint(tug.status, tug.switchContext));
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col bg-page">
    <header class="page-head">
      <h1 class="page-title flex-1">Calls</h1>
      <div v-if="tug.calls.length" class="flex rounded-lg bg-surface-card p-0.5" role="group" aria-label="Which calls to show">
        <button
          v-for="m in [false, true]"
          :key="String(m)"
          :class="['h-7 rounded-md px-3 text-[12px] font-medium tabular-nums transition-colors', missedOnly === m ? 'bg-raised text-ink shadow-lift' : 'text-muted hover:text-ink']"
          :aria-pressed="missedOnly === m"
          @click="missedOnly = m"
        >
          {{ m ? `Missed ${missed}` : "All" }}
        </button>
      </div>
    </header>

    <EmptyState v-if="tug.calls.length === 0" title="No calls yet">{{ emptyHint }}</EmptyState>
    <EmptyState v-else-if="listed.length === 0" title="No missed calls">You picked up every one.</EmptyState>

    <div v-else ref="scroller" class="min-h-0 flex-1 overflow-y-auto">
      <div class="page-col pb-8">
        <section v-for="d in days" :key="d.day" class="mt-5 first:mt-1" :aria-label="d.day">
          <h2 class="caption mb-1.5 px-4 text-muted">{{ d.day }}</h2>
          <ul class="panel-rows">
            <li
              v-for="c in d.calls"
              :key="keyOf(c)"
              :data-call="keyOf(c)"
              :class="[
                'group flex h-[60px] items-center gap-3 px-4 first:rounded-t-xl last:rounded-b-xl',
                c.number ? 'cursor-pointer hover:bg-surface-soft' : '',
                flashed === keyOf(c) ? 'ring-2 ring-primary-ink ring-inset' : '',
              ]"
              :title="c.number ? labels(c).title : undefined"
              @click="callFrom(c, $event)"
            >
              <!-- A number finds the photo most reliably, then the name. -->
              <AppAvatar :app-id="MESSAGES_APP" :label="name(c)" :photo-key="c.number ?? name(c)" person />
              <div class="min-w-0 flex-1 leading-tight">
                <p :class="['preview-private truncate text-[14px] font-medium', c.direction === 'missed' ? 'text-error' : 'text-ink']">
                  {{ name(c) }}
                </p>
                <p v-if="showNumber(c) || via(c)" class="mt-1 truncate text-[12px] text-muted tabular-nums">
                  {{ via(c) }}<template v-if="showNumber(c) && via(c)"> · </template><span v-if="showNumber(c)" class="preview-private">{{ formatAddress(c.number!) }}</span>
                </p>
              </div>
              <button
                v-if="c.number"
                class="btn-icon size-8 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 focus-visible:opacity-100"
                :aria-label="`Message ${name(c)}`"
                :title="`Message ${name(c)}`"
                @click.stop="tug.startConversation(c.number, name(c))"
              >
                <MessageCircle :size="16" />
              </button>
              <p :class="['flex w-[92px] shrink-0 items-center gap-1.5 text-[12px] tabular-nums', c.direction === 'missed' ? 'text-error' : 'text-muted']">
                <component :is="DIRECTION[c.direction].icon" :size="14" class="shrink-0" role="img" :aria-label="DIRECTION[c.direction].label" />
                {{ time(c) }}
              </p>
              <button
                v-if="c.number"
                :class="[
                  'inline-flex size-8 shrink-0 items-center justify-center rounded-[10px] transition-colors disabled:cursor-not-allowed',
                  tug.calling === c.number ? 'bg-on text-on-primary' : 'bg-surface-card text-ink hover:bg-surface-strong',
                ]"
                :disabled="tug.calling !== null"
                :aria-label="tug.calling === c.number ? `Calling ${name(c)}` : labels(c).spoken"
                @click.stop="callFrom(c)"
              >
                <Phone :size="15" />
              </button>
              <span v-else class="size-8 shrink-0" />
            </li>
          </ul>
        </section>
        <div v-if="limit < listed.length" ref="callsEnd" class="h-10" />

        <p class="px-4 pt-4 text-[12px] text-muted">
          <template v-if="!tug.overLine">You talk on your iPhone, not here.</template>
          <button v-if="!tug.canDial && !tug.settings.notificationsOnly" class="font-medium text-primary-ink underline underline-offset-2" @click="tug.openSettings('calls')">
            Set up calling from Pickup
          </button>
        </p>
      </div>
    </div>
  </div>
</template>
