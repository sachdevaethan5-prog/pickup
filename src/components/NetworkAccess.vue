<script setup lang="ts">
// Pickup's own card before Windows' permission box (lib/networkAccess): what it's for, which
// Wi-Fi, what Windows shows next, and one button. Used where Drop would turn on and where pairing
// without a cable would start. When Windows said yes it says `allowed` and its place goes on.
import { computed, nextTick, ref } from "vue";
import { LoaderCircle, Shield, Wifi } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { accessWords, allowNetwork, type AccessFor, type AccessStep, type AllowAnswer, type NetworkAccess } from "../lib/networkAccess";

const props = defineProps<{ access: NetworkAccess; what: AccessFor }>();
const emit = defineEmits<{ allowed: [] }>();

const tug = useTugStore();
const step = ref<AccessStep>("asking");
const words = computed(() => accessWords(props.access, step.value, props.what));
const button = ref<HTMLButtonElement | null>(null);

async function allow() {
  if (step.value === "waiting") return;
  step.value = "waiting";
  let answer: AllowAnswer;
  try {
    answer = await allowNetwork();
  } catch {
    answer = "failed";
  }
  if (answer === "ok") return emit("allowed");
  step.value = answer;
  // The button was off while Windows had its box up, which drops the focus.
  await nextTick();
  button.value?.focus();
}
</script>

<template>
  <section class="net-access" :aria-label="words.title" aria-live="polite">
    <h3 class="text-[14px] leading-tight font-medium text-ink">{{ words.title }}</h3>
    <p class="mt-1.5 text-[13px] leading-snug text-body">{{ words.body }}</p>

    <!-- Which Wi-Fi this is about. It stays through every step, so the card keeps its place. -->
    <div class="mt-3 flex items-center gap-2.5 rounded-[10px] bg-surface-strong/45 px-3 py-2">
      <Wifi :size="16" class="shrink-0 text-ink" aria-hidden="true" />
      <div class="min-w-0">
        <p class="truncate text-[13px] leading-tight font-medium text-ink">{{ access.network ?? "This network" }}</p>
        <p class="mt-0.5 text-[12px] leading-tight text-muted">Do this on your own Wi-Fi only.</p>
      </div>
    </div>

    <ul v-if="words.next.length" class="mt-3 space-y-1.5 text-[12px] leading-snug text-muted">
      <li v-for="line in words.next" :key="line">{{ line }}</li>
    </ul>

    <div class="mt-3.5 flex flex-wrap items-center gap-2">
      <button ref="button" type="button" class="btn-primary btn-sm" :disabled="words.waiting" @click="allow">
        <LoaderCircle v-if="words.waiting" :size="13" class="animate-spin motion-reduce:animate-none" aria-hidden="true" />
        <Shield v-else :size="13" aria-hidden="true" />
        {{ words.button }}
      </button>
      <button v-if="words.settings" type="button" class="btn-secondary btn-sm" @click="tug.openWindowsSettings('network')">Open Windows settings</button>
      <!-- The place it sits in can add its own way out (Cancel). -->
      <slot />
    </div>
  </section>
</template>
