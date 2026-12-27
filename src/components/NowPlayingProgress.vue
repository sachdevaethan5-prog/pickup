<script setup lang="ts">
// How far into the song: the only part of Now Playing that changes every second, so it ticks on
// its own (lib/useNow) and the rest stays still. Paused or hidden, no timer runs.
import { computed } from "vue";
import type { NowPlaying } from "../types/protocol";
import { duration } from "../lib/format";
import { elapsedSeconds, positionMoves } from "../lib/media";
import { useNow } from "../lib/useNow";

const props = defineProps<{ np: NowPlaying }>();
const now = useNow(() => positionMoves(props.np), 1000);
const elapsed = computed(() => elapsedSeconds(props.np, now.value));
const percent = computed(() => (elapsed.value != null && props.np.duration ? (elapsed.value / props.np.duration) * 100 : 0));
</script>

<template>
  <!-- A full-width fill slid left, stepped once a second with no transition: easing it kept the
       window drawing every frame for as long as music played. -->
  <div class="h-[3px] overflow-hidden rounded-full bg-cream/25" :title="`${duration(elapsed)} of ${duration(np.duration)}`">
    <div class="h-full w-full rounded-full bg-cream" :style="{ transform: `translateX(${percent - 100}%)` }" />
  </div>
</template>
