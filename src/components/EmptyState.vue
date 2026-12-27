<script setup lang="ts">
// Nothing here yet: the tomato phone from the logo, hanging from the top of the page like a fruit
// not picked yet, and one short line on what to do about it. `title` says what's missing.
import PhoneArt from "./PhoneArt.vue";
import { useTugStore } from "../stores/tug";
defineProps<{ title?: string }>();
const tug = useTugStore();
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col items-center overflow-hidden px-8 pb-8 text-center">
    <PhoneArt :height="132" :on="tug.status.connection === 'connected'" hang class="mt-[min(10vh,84px)] text-brand" />
    <p v-if="title" class="headline mt-6 text-[15px]">{{ title }}</p>
    <p :class="['max-w-[340px] text-[13px] text-muted', title ? 'mt-1' : 'mt-6']"><slot /></p>
  </div>
</template>
