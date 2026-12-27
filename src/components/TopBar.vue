<script setup lang="ts">
// The strip over the pages: search, notifications and the update button on the right. Its middle
// is the notch's (Notch.vue). On first run it's empty: there's nothing to search yet.
import { Bell, Search } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useTugboatStore } from "../stores/tugboat";
import { useWelcomeBackStore } from "../stores/welcomeBack";
import UpdatePill from "./UpdatePill.vue";

defineProps<{ bare?: boolean }>();
const tug = useTugStore();
const tugboat = useTugboatStore();
const welcome = useWelcomeBackStore();
function notifications() {
  tugboat.leave();
  tug.view = "feed";
}
</script>

<template>
  <header class="flex h-12 shrink-0 items-center justify-end gap-2 px-4">
    <UpdatePill />
    <template v-if="!bare">
      <button
        class="flex h-8 w-[168px] items-center gap-2 rounded-lg bg-ink/6 px-2.5 text-left text-[13px] text-muted transition-colors hover:bg-ink/10 hover:text-ink"
        aria-label="Search people, texts and notifications"
        @click="tug.searchOpen = true"
      >
        <Search :size="15" class="shrink-0" />
        <span class="flex-1">Search</span>
        <kbd class="font-sans text-[12px]">Ctrl+K</kbd>
      </button>
      <button
        :class="['btn-icon relative size-8', tug.view === 'feed' && !tugboat.open ? 'bg-rail-raised text-primary-ink shadow-lift' : 'hover:bg-ink/8']"
        :aria-label="welcome.card ? 'Notifications (new since you were away)' : 'Notifications'"
        title="Notifications"
        :aria-current="tug.view === 'feed' && !tugboat.open ? 'page' : undefined"
        @click="notifications"
      >
        <Bell :size="16" :fill="tug.view === 'feed' && !tugboat.open ? 'currentColor' : 'none'" />
        <span v-if="welcome.card" class="absolute top-1.5 right-1.5 size-2 rounded-full bg-primary" aria-hidden="true" />
      </button>
    </template>
  </header>
</template>
