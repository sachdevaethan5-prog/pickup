<script setup lang="ts">
// One line of a settings group: what it is on the left, its control on the right.
defineProps<{ label: string; description?: string }>();
</script>

<template>
  <div class="flex min-h-11 items-center gap-4 px-4 py-2">
    <div class="min-w-0 flex-1">
      <p class="text-[13px] text-ink">{{ label }}</p>
      <p v-if="description" class="text-[12px] leading-snug text-muted">{{ description }}</p>
      <slot name="below" />
    </div>
    <div class="shrink-0"><slot /></div>
  </div>
</template>
