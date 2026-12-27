<script setup lang="ts">
// The sign-in window with this PC's own authenticator codes: one account's code, or a choice when
// the site has two. Pressing one types it into the box that asked.
import { computed, ref } from "vue";
import { Check, Eye, X } from "lucide-vue-next";
import { api, errorMessage } from "../lib/ipc";
import { avatarTone, initials } from "../lib/format";
import type { LiveCodes } from "../types/protocol";
import CodeRing from "../components/CodeRing.vue";

const props = defineProps<{ live: LiveCodes; hidden: boolean }>();
const seen = ref(false);
const problem = ref("");
const covered = computed(() => props.hidden && !seen.value);
const one = computed(() => (props.live.codes.length === 1 ? props.live.codes[0] : null));
const USED = { typed: "Filled in", copied: "Copied" } as const;
const note = computed(() => {
  if (problem.value) return problem.value;
  if (props.live.tool) return `${props.live.tool} used this code.`;
  if (!props.live.near) return "Pickup makes codes only while it's near.";
  if (covered.value) return "Hidden while you're sharing your screen.";
  return one.value?.used === "copied" ? "Paste it into the box." : "From your authenticator codes in Pickup.";
});
const digits = (shown: string) => (covered.value ? shown.replace(/\d/g, "•") : shown);

/** It may wait a few seconds for the next code, so one press at a time. */
const busy = ref(false);
async function use(id: number) {
  if (busy.value) return;
  busy.value = true;
  problem.value = "";
  await api.authenticatorUse(id).catch((e) => (problem.value = errorMessage(e)));
  busy.value = false;
}
</script>

<template>
  <main role="alert" class="bark flex h-full flex-col p-4 shadow-none">
    <header class="flex items-center gap-3">
      <div
        v-if="one"
        aria-hidden="true"
        :class="[avatarTone(one.site), 'flex size-9 shrink-0 items-center justify-center rounded-lg text-[12px] font-medium']"
      >
        {{ initials(one.name).slice(0, 1) }}
      </div>
      <div class="min-w-0 flex-1 leading-tight">
        <p class="truncate text-[14px] font-medium text-ink">{{ one ? one.name : "Which account?" }}</p>
        <p class="mt-0.5 truncate text-[12px] text-muted">{{ (one ?? live.codes[0]).site }}</p>
      </div>
      <button v-if="covered && !one" type="button" class="btn-secondary btn-sm" @click="seen = true"><Eye :size="14" /> Show</button>
      <button type="button" aria-label="Close" class="btn-icon -mt-3 -mr-1" @click="api.signInDismiss()"><X :size="15" /></button>
    </header>

    <template v-if="one">
      <div class="mt-3 flex h-10 items-center gap-3">
        <template v-if="one.shown">
          <p class="selectable digits">{{ digits(one.shown) }}</p>
          <CodeRing :ends-at="one.endsAt" :period="one.period" />
          <button v-if="covered" type="button" class="btn-secondary btn-sm ml-auto" @click="seen = true"><Eye :size="14" /> Show</button>
          <p v-else-if="one.used" class="ml-auto flex shrink-0 items-center gap-1.5 text-[13px] text-ink">
            <Check :size="15" class="text-success" /> {{ USED[one.used] }}
          </p>
          <button v-else-if="!live.tool" type="button" class="btn-primary btn-sm ml-auto" :disabled="busy" @click="use(one.id)">Fill in</button>
        </template>
        <p v-else class="text-[14px] font-medium text-ink">Bring your iPhone closer</p>
      </div>
      <p :class="['mt-2.5 line-clamp-2 text-[13px] leading-[1.45]', problem ? 'text-error' : 'text-muted']">{{ note }}</p>
    </template>

    <p v-else-if="!live.near" class="mt-4 text-[14px] font-medium text-ink">Bring your iPhone closer</p>
    <template v-else>
      <p v-if="problem" class="mt-1 truncate text-[12px] text-error">{{ problem }}</p>
      <ul class="-mx-2 mt-2 min-h-0 flex-1 overflow-y-auto">
        <li v-for="c in live.codes" :key="c.id">
          <button
            type="button"
            class="flex h-11 w-full items-center gap-3 rounded-lg px-2 text-left transition-colors hover:bg-surface-card active:bg-surface-strong"
            @click="use(c.id)"
          >
            <span class="min-w-0 flex-1 truncate text-[13px] text-ink">{{ c.name }}</span>
            <span v-if="c.used" class="flex shrink-0 items-center gap-1.5 text-[13px] text-ink">
              <Check :size="15" class="text-success" /> {{ USED[c.used] }}
            </span>
            <template v-else-if="c.shown">
              <span class="digits text-[18px]!">{{ digits(c.shown) }}</span>
              <CodeRing :ends-at="c.endsAt" :period="c.period" />
            </template>
          </button>
        </li>
      </ul>
    </template>
  </main>
</template>
