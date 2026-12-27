<script setup lang="ts">
// A settings row that opens a page: what it is, how it's set now, and a way in.
import { ChevronRight } from "lucide-vue-next";
import type { Component } from "vue";
defineProps<{ label: string; icon: Component; value?: string }>();
</script>

<template>
  <button class="flex h-11 w-full items-center gap-3 px-4 text-left transition-colors hover:bg-surface-card">
    <component :is="icon" :size="17" class="shrink-0 text-muted" />
    <span class="flex-1 text-[13px] text-ink">{{ label }}</span>
    <span class="text-[13px] text-muted">{{ value }}</span>
    <ChevronRight :size="15" class="-mr-1 shrink-0 text-muted" />
  </button>
</template>
