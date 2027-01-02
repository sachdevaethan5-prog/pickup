<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { Check, Copy, MessageCircle } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { recentCodes, type RecentCode } from "../lib/codeFeed";
import { clockTime, dayLabel, relativeTime } from "../lib/format";
import { useNow } from "../lib/useNow";
import AppAvatar from "./AppAvatar.vue";
import AuthenticatorCodes from "./AuthenticatorCodes.vue";
import EmptyState from "./EmptyState.vue";

// Every sign-in code of the last week, newest first, whether it came as a text or in an app's
// notification (lib/codeFeed). Copying goes the same private way as everywhere else.
const tug = useTugStore();
const now = useNow(() => true, 30_000);
const codes = computed(() => recentCodes(tug.messages, tug.notifications, { now: now.value, contacts: tug.contacts }));
/** Codes rarely work after ten minutes, so only a newer one gets the main button. */
const FRESH_MS = 10 * 60_000;
const fresh = (c: RecentCode) => now.value - c.at < FRESH_MS;
const when = (at: number) => {
  const d = new Date(at);
  if (now.value - at < 3_600_000) return relativeTime(d, now.value) === "now" ? "Just now" : `${relativeTime(d, now.value)} ago`;
  return `${dayLabel(d, new Date(now.value))} ${clockTime(d)}`;
};

const copied = ref<string | null>(null);
let timer: number | undefined;
async function copy(c: RecentCode) {
  if (!(await tug.copyCode(c.code.code, c.from))) return;
  copied.value = c.key;
  window.clearTimeout(timer);
  timer = window.setTimeout(() => (copied.value = null), 1500);
}
onUnmounted(() => window.clearTimeout(timer));
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col bg-page">
    <header class="page-head">
      <h1 class="page-title flex-1">Codes</h1>
      <p v-if="codes.length" class="pb-1 text-[12px] text-muted"><kbd class="key font-sans">Ctrl+Shift+C</kbd> copies the newest</p>
    </header>

    <div class="flex min-h-0 flex-1 flex-col overflow-y-auto">
      <AuthenticatorCodes class="shrink-0" />
      <EmptyState v-if="codes.length === 0" title="No codes yet">Texted sign-in codes land here, ready to copy.</EmptyState>
      <div v-else class="page-col shrink-0 pb-8">
        <ul class="panel-rows">
          <li v-for="(c, i) in codes" :key="c.key" :class="['code-row', i === 0 && fresh(c) && 'code-row-fresh']">
            <AppAvatar :app-id="c.appId" :label="c.sender" :person="c.conversationKey !== null" />
            <div class="min-w-0 flex-1">
              <p class="flex items-baseline gap-2 text-[13px]">
                <span class="preview-private truncate font-medium text-ink">{{ c.sender }}</span>
                <span class="shrink-0 text-[12px] text-muted tabular-nums">{{ when(c.at) }}</span>
              </p>
              <p :class="['preview-private selectable digits my-1', !fresh(c) && 'text-muted!']">{{ c.code.shown }}</p>
              <p class="preview-private mt-0.5 truncate text-[12px] text-muted">{{ c.body }}</p>
            </div>
            <button
              v-if="c.conversationKey !== null"
              class="btn-icon size-8"
              :aria-label="`Open the conversation with ${c.sender}`"
              title="Open the conversation"
              @click="tug.openThread(c.conversationKey)"
            >
              <MessageCircle :size="16" />
            </button>
            <button
              :class="[i === 0 && fresh(c) ? 'btn-primary' : 'btn-secondary', 'btn-sm w-24 shrink-0 max-two:w-9 max-two:px-0']"
              :title="copied === c.key ? 'Copied' : 'Copy'"
              :aria-label="copied === c.key ? 'Copied' : `Copy code ${c.code.code}`"
              @click="copy(c)"
            >
              <component :is="copied === c.key ? Check : Copy" :size="14" />
              <span class="max-two:hidden">{{ copied === c.key ? "Copied" : "Copy" }}</span>
            </button>
          </li>
        </ul>
      </div>
    </div>
  </div>
</template>
