<script setup lang="ts">
// How long an authenticator code has left: a thin ring that empties.
import { computed } from "vue";
import { useNow } from "../lib/useNow";

const props = defineProps<{ endsAt: number; period: number }>();
const now = useNow(() => true, 1000);
const left = computed(() => Math.min(props.period, Math.max(0, Math.ceil((props.endsAt - now.value) / 1000))));
/** The ring's length, so the dash can be the share that's left. */
const ROUND = 2 * Math.PI * 8;
</script>

<template>
  <svg viewBox="0 0 20 20" class="size-5 shrink-0 -rotate-90" role="img" :aria-label="`${left} seconds left`">
    <circle cx="10" cy="10" r="8" fill="none" stroke-width="2.5" class="stroke-surface-strong" />
    <circle
      cx="10"
      cy="10"
      r="8"
      fill="none"
      stroke-width="2.5"
      stroke-linecap="round"
      :stroke-dasharray="`${(ROUND * left) / period} ${ROUND}`"
      :class="left <= 5 ? 'stroke-warning' : 'stroke-muted'"
    />
  </svg>
</template>
