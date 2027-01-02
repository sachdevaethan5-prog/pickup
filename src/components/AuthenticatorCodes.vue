<script setup lang="ts">
// The owner's own authenticator codes, live, at the top of the Codes page. Nothing here without a
// saved account.
import { onUnmounted, ref } from "vue";
import { Check, Copy } from "lucide-vue-next";
import { api, errorMessage } from "../lib/ipc";
import { avatarTone, initials } from "../lib/format";
import { useLiveCodes } from "../lib/liveCodes";
import CodeRing from "./CodeRing.vue";

const live = useLiveCodes((l) => l?.codes.length !== 0);
const copied = ref<number | null>(null);
const problem = ref("");
let timer: number | undefined;
async function copy(id: number) {
  problem.value = "";
  try {
    await api.authenticatorCopy(id);
  } catch (e) {
    problem.value = errorMessage(e);
    return;
  }
  copied.value = id;
  window.clearTimeout(timer);
  timer = window.setTimeout(() => (copied.value = null), 1500);
}
onUnmounted(() => window.clearTimeout(timer));
</script>

<template>
  <section v-if="live?.codes.length" aria-label="Authenticator" class="page-col mb-5">
    <h2 class="caption mb-1.5 px-4 text-muted">Authenticator</h2>
    <p v-if="!live.near || problem" role="status" class="mb-2 px-4 text-[13px] text-ink">
      {{ live.near ? problem : "Bring your iPhone closer to see your codes." }}
    </p>
    <ul class="panel-rows">
      <li v-for="c in live.codes" :key="c.id" class="code-row">
        <div
          aria-hidden="true"
          :class="[avatarTone(c.site), 'flex size-10 shrink-0 items-center justify-center rounded-[10px] text-[14px] font-medium']"
        >
          {{ initials(c.name).slice(0, 1) }}
        </div>
        <div class="min-w-0 flex-1">
          <p class="truncate text-[13px] font-medium text-ink">{{ c.name }}</p>
          <div v-if="c.shown" class="mt-1 flex items-center gap-3">
            <p class="preview-private selectable digits">{{ c.shown }}</p>
            <CodeRing :ends-at="c.endsAt" :period="c.period" />
          </div>
          <p v-else class="truncate text-[12px] text-muted">{{ c.site }}</p>
        </div>
        <button
          v-if="c.shown"
          class="btn-secondary btn-sm w-24 shrink-0 max-two:w-9 max-two:px-0"
          :title="copied === c.id ? 'Copied' : 'Copy'"
          :aria-label="copied === c.id ? 'Copied' : `Copy the code for ${c.name}`"
          @click="copy(c.id)"
        >
          <component :is="copied === c.id ? Check : Copy" :size="14" />
          <span class="max-two:hidden">{{ copied === c.id ? "Copied" : "Copy" }}</span>
        </button>
      </li>
    </ul>
  </section>
</template>
