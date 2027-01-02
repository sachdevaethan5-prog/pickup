<script setup lang="ts">
import { X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { MESSAGES_APP, relativeTime } from "../lib/format";
import type { CodeEntry } from "../lib/codeFeed";
import AppAvatar from "./AppAvatar.vue";
import CodeChip from "./CodeChip.vue";

// A verification code that arrived as a text with no notification behind it. The row looks like a
// conversation (the body opens it in Messages), with a prominent Copy code and a Clear that hides
// the row without touching the text.
const props = defineProps<{ entry: CodeEntry }>();
const tug = useTugStore();

const when = () => relativeTime(new Date(props.entry.at));
</script>

<template>
  <div>
    <div
      role="button"
      tabindex="0"
      class="group relative flex w-full cursor-default items-center gap-x-3 gap-y-1.5 max-two:flex-wrap rounded-lg px-2 py-2.5 text-left hover:bg-surface-soft active:bg-surface-card"
      @click="tug.openThread(entry.conversationKey)"
      @keydown.enter.self="tug.openThread(entry.conversationKey)"
      @keydown.space.self.prevent="tug.openThread(entry.conversationKey)"
    >
      <AppAvatar :app-id="MESSAGES_APP" :label="entry.sender" person size="sm" />
      <span class="min-w-0 flex-1">
        <span class="flex items-baseline gap-2">
          <span class="preview-private truncate text-[14px] font-medium text-ink">{{ entry.sender }}</span>
          <span class="shrink-0 text-[12px] text-muted">Sign-in code</span>
        </span>
        <span class="preview-private mt-0.5 block truncate text-[13px] text-ink">{{ entry.body }}</span>
      </span>
      <span class="contents max-two:order-last max-two:flex max-two:w-full max-two:flex-wrap max-two:gap-2 max-two:pl-11"><CodeChip :code="entry.code.code" /></span>
      <span class="w-12 shrink-0 text-right text-[12px] text-muted tabular-nums">{{ when() }}</span>
      <span class="row-actions">
        <span
          role="button"
          tabindex="0"
          class="btn-icon"
          title="Clear it from here (the text stays in Messages)"
          @click.stop="tug.clearCode(entry)"
          @keydown.enter.stop="tug.clearCode(entry)"
          @keydown.space.stop.prevent="tug.clearCode(entry)"
        >
          <X :size="14" />
        </span>
      </span>
    </div>
  </div>
</template>
