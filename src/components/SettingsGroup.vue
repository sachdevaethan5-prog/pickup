<script setup lang="ts">
// A group of settings, as on a phone: rows in one block, a title over it and a line under it when
// they're needed.
defineProps<{ title?: string; note?: string }>();
</script>

<template>
  <section class="mt-6 first:mt-0" :aria-label="title">
    <h2 v-if="title" class="mb-1.5 px-4 text-[12px] font-normal text-muted">{{ title }}</h2>
    <div class="panel-rows"><slot /></div>
    <p v-if="note" class="mt-1.5 px-4 text-[12px] leading-snug text-muted">{{ note }}</p>
  </section>
</template>
