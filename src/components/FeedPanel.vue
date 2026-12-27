<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { dayLabel, entryLatest, groupFeed, notificationTime, type FeedEntry } from "../lib/format";
import { optionalNudge } from "../lib/connectFlow";
import type { CodeEntry } from "../lib/codeFeed";
import { preservedScrollTop } from "../lib/scroll";
import { reuseUnchanged, sameFeedEntry } from "../lib/stableList";
import { createFeedPager } from "../lib/feedPaging";
import EmptyState from "./EmptyState.vue";
import CodeFeedRow from "./CodeFeedRow.vue";
import FeedEntryRow from "./FeedEntryRow.vue";
import WelcomeBackCard from "./WelcomeBackCard.vue";
import { useWelcomeBackStore } from "../stores/welcomeBack";
import { usePickupsStore } from "../stores/pickups";

const tug = useTugStore();
const welcome = useWelcomeBackStore();
const pickups = usePickupsStore();
void pickups.load();

// The feed is what's still waiting: anything cleared (here, on the phone or the
// watch) leaves it. History stays in Messages and in search. Notification rows and code-text rows
// (codes that arrived as texts with no notification) are interleaved by time, newest first.
type Row =
  | { kind: "entry"; key: string; at: number; entry: FeedEntry }
  | { kind: "code"; key: string; at: number; code: CodeEntry };

// Grouped on their own (not with the code rows below, which tick each minute), and kept stable: a
// row whose notifications didn't change keeps its entry object, so one new notification or text
// re-renders that row only, not the whole Feed (lib/stableList).
const entries = computed<FeedEntry[]>((prev) =>
  reuseUnchanged(prev, groupFeed(tug.notifications.filter((n) => n.removedAt == null)), sameFeedEntry),
);

const rows = computed<Row[]>(() => {
  const list: Row[] = entries.value.map((entry) => ({
    kind: "entry",
    key: entry.key,
    at: notificationTime(entryLatest(entry)).getTime(),
    entry,
  }));
  for (const code of tug.codeFeed) list.push({ kind: "code", key: code.key, at: code.at, code });
  return list.sort((a, b) => b.at - a.at);
});

const entryGroups = computed(() => {
  const out: { label: string; rows: Row[] }[] = [];
  for (const r of rows.value) {
    const label = dayLabel(new Date(r.at));
    const last = out.at(-1);
    if (last?.label === label) last.rows.push(r);
    else out.push({ label, rows: [r] });
  }
  return out;
});

// Hold the reader's place as the feed changes under them. The list is newest-first, so a new
// notification, a bump or a cleared row lands at or near the top: left alone the viewport would
// slide. Measure before the DOM updates (this watcher runs pre-flush), then restore afterwards:
// stay at the top if they were at the top (so the newest is seen), otherwise keep the rows under
// their eye still. Paging older history in at the bottom isn't a top change, so it's left be.
const feedScroller = ref<HTMLElement | null>(null);
const firstKey = (groups: { rows: Row[] }[]): string | undefined => groups[0]?.rows[0]?.key;
watch(entryGroups, async (next, prev) => {
  const el = feedScroller.value;
  if (!el) return;
  const prevTop = el.scrollTop;
  const prevHeight = el.scrollHeight;
  const prependedAtTop = firstKey(next) !== firstKey(prev ?? []);
  await nextTick();
  const after = feedScroller.value;
  if (!after) return;
  const top = preservedScrollTop({ prevTop, prevHeight, newHeight: after.scrollHeight, prependedAtTop });
  if (top !== null) after.scrollTop = top;
});


// Infinite scroll through older history. A page can be all cleared notifications and add nothing to
// the screen, so the pager keeps going while the end of the list is still in view (lib/feedPaging).
const sentinel = ref<HTMLElement | null>(null);
function sentinelInView(): boolean {
  const el = sentinel.value;
  const box = feedScroller.value;
  if (!el || !box || !tug.hasMore) return false;
  const r = el.getBoundingClientRect();
  const b = box.getBoundingClientRect();
  return r.top <= b.bottom && r.bottom >= b.top;
}
const pager = createFeedPager({
  load: () => tug.loadMore(),
  canLoad: sentinelInView,
  settle: () => nextTick(),
});
let observer: IntersectionObserver | undefined;
onMounted(() => {
  observer = new IntersectionObserver((entries) => {
    if (entries.some((e) => e.isIntersecting)) void pager.kick();
  });
  watch(
    sentinel,
    (el, old) => {
      if (old) observer?.unobserve(old);
      if (el) observer?.observe(el);
    },
    { immediate: true },
  );
});
onUnmounted(() => observer?.disconnect());

// Once notifications are working, the optional switches (texts, contacts) still off show as a
// compact, dismissible nudge at the top of the Feed instead of blocking the way in. Dismiss lasts
// the session; it comes back next launch if the switch is still off.
const nudge = computed(() => optionalNudge(tug.status));
const nudgeDismissed = ref(false);
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col bg-page">
    <header class="page-head">
      <h1 class="page-title flex-1">Notifications</h1>
      <p v-if="pickups.greetingLine" class="truncate pb-1 text-[12px] text-muted">{{ pickups.greetingLine }}</p>
    </header>

    <!-- Optional switches still off, once notifications work: a nudge, not a blocker. -->
    <div v-if="nudge.length && !nudgeDismissed" class="flex items-center gap-3 border-b border-hairline bg-surface-soft px-4 py-2.5">
      <p class="min-w-0 flex-1 text-[13px] text-body">
        Turn on {{ nudge.map((x) => x.label).join(" and ") }} for this PC on your iPhone: Settings › Bluetooth, then ⓘ.
      </p>
      <button class="btn-icon" aria-label="Dismiss" @click="nudgeDismissed = true">
        <X :size="14" />
      </button>
    </div>

    <div ref="feedScroller" class="flex min-h-0 flex-1 flex-col overflow-y-auto pb-4">
      <!-- Back after a while: what arrived meanwhile, above everything else (lib/welcomeBack). -->
      <Transition
        mode="out-in"
        enter-active-class="transition duration-200 ease-out motion-reduce:transition-none"
        enter-from-class="opacity-0 -translate-y-1"
        leave-active-class="transition duration-150 ease-in motion-reduce:transition-none"
        leave-to-class="opacity-0"
      >
        <div v-if="welcome.card" :key="welcome.card.until" class="page-col mt-2">
          <WelcomeBackCard :scroller="feedScroller" />
        </div>
      </Transition>

      <!-- Not while older pages are still coming in: "all caught up" only once it's true. -->
      <EmptyState v-if="entryGroups.length === 0 && !pager.busy.value" :title="tug.notifications.length ? 'Nothing new' : 'Nothing yet'">
        {{
          tug.notifications.length
            ? "Search (Ctrl+K) still has the ones you cleared."
            : tug.connected
              ? "Settings › Notifications picks which apps come through."
              : "Connect your iPhone to see its notifications here."
        }}
      </EmptyState>

      <!-- A card a day, like Calls. -->
      <div class="page-col">
        <section v-for="g in entryGroups" :key="g.label" class="mt-5 first:mt-1" :aria-label="g.label">
          <h2 class="caption mb-1.5 px-4 text-muted">{{ g.label }}</h2>
          <div class="panel-rows p-1.5">
            <template v-for="r in g.rows" :key="r.key">
              <CodeFeedRow v-if="r.kind === 'code'" :entry="r.code" />
              <FeedEntryRow v-else :entry="r.entry" />
            </template>
          </div>
        </section>
      </div>
      <div v-if="tug.hasMore && tug.notifications.length > 0" ref="sentinel" class="h-10" />
    </div>
  </div>
</template>
