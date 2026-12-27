<script setup lang="ts">
// One conversation in the Messages list (known ones, and the Unknown senders section).
import { computed } from "vue";
import { X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { cleanName, firstName, formatAddress, relativeTime, type Conversation, type ConversationItem } from "../lib/format";
import { itemContent, previewOf } from "../lib/messageType";
import { groupFaces } from "../lib/groups";
import AppAvatar from "./AppAvatar.vue";
import GroupAvatar from "./GroupAvatar.vue";
import GroupTitle from "./GroupTitle.vue";

const props = defineProps<{ c: Conversation; active: boolean }>();
defineEmits<{ select: [] }>();

const tug = useTugStore();
const faces = computed(() => {
  const g = tug.textGroups.find((x) => x.id === props.c.groupId);
  return g ? groupFaces(g) : [];
});
/** In a group, who wrote the latest one. */
const by = (c: Conversation) =>
  c.groupId != null && c.latest.kind === "message" && c.latest.m.direction === "in"
    ? `${firstName(cleanName(c.latest.m.contactName ?? formatAddress(c.latest.m.address)))}: `
    : "";
const outgoing = (i: ConversationItem) => i.kind === "message" && i.m.direction === "out";
</script>

<template>
  <div class="group relative">
    <button
      :class="['flex w-full items-center gap-3 rounded-lg p-2 text-left', active ? 'bg-surface-card [--ring:var(--color-surface-card)]' : 'hover:bg-surface-soft hover:[--ring:var(--color-surface-soft)]']"
      :aria-current="active ? 'true' : undefined"
      @click="$emit('select')"
    >
      <GroupAvatar v-if="c.groupId != null" :faces="faces" :photo="tug.contactPhoto" />
      <AppAvatar v-else :app-id="c.appId" :label="c.contact" :photo-key="c.address ?? undefined" person />
      <span class="min-w-0 flex-1">
        <span class="flex items-baseline gap-2">
          <span :class="['preview-private min-w-0 truncate text-[14px] text-ink', tug.newCount(c.key, c.notifications) ? 'font-semibold' : 'font-medium']">
            <GroupTitle v-if="c.groupId != null" :title="c.contact" />
            <template v-else>{{ c.contact }}</template>
          </span>
          <span
            v-if="c.items.length"
            class="ml-auto shrink-0 text-[12px] text-muted tabular-nums group-focus-within:opacity-0 group-hover:opacity-0"
          >
            {{ relativeTime(c.latest.at) }}
          </span>
        </span>
        <span class="flex items-center gap-2">
          <span class="preview-private min-w-0 flex-1 truncate text-[13px] text-muted">
            <template v-if="!c.items.length">New message</template>
            <template v-else-if="outgoing(c.latest)">You: </template>{{ by(c) }}{{ c.items.length ? previewOf(itemContent(c.latest)) : "" }}
          </span>
          <span
            v-if="tug.newCount(c.key, c.notifications)"
            class="flex h-[18px] min-w-[18px] shrink-0 items-center justify-center rounded-full bg-primary px-1 text-[12px] leading-none font-semibold text-on-primary tabular-nums"
          >
            {{ tug.newCount(c.key, c.notifications) }}
          </span>
        </span>
      </span>
    </button>
    <!-- Delete from tug (not the phone); Undo in the toast. -->
    <button
      v-if="c.items.length"
      class="btn-icon absolute top-1.5 right-1.5 size-6 opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 hover:bg-surface-strong focus-visible:opacity-100"
      :aria-label="c.groupId != null ? `Delete the texts in ${c.contact}` : `Delete conversation with ${c.contact}`"
      :title="`Delete from Pickup (your iPhone keeps it)`"
      @click.stop="tug.deleteConversation(c)"
    >
      <X :size="14" />
    </button>
  </div>
</template>
