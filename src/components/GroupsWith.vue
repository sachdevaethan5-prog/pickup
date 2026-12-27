<script setup lang="ts">
// Beside Call in a person's own conversation: the groups they're in too. Nothing when there are none.
import { computed, ref } from "vue";
import { Users } from "lucide-vue-next";
import { firstName, isNameless, relativeTime, type Conversation } from "../lib/format";
import { groupFaces, peopleCount } from "../lib/groups";
import { useTugStore } from "../stores/tug";
import GroupAvatar from "./GroupAvatar.vue";
import GroupTitle from "./GroupTitle.vue";
import HeaderSheet from "./HeaderSheet.vue";

const props = defineProps<{ person: Conversation; all: Conversation[] }>();
const emit = defineEmits<{ select: [key: string] }>();

const tug = useTugStore();
const shown = ref(false);
const groups = computed(() =>
  props.all.flatMap((c) => {
    const g = tug.textGroups.find((x) => x.id === c.groupId);
    return g?.members.some((m) => props.person.addresses.includes(m.who)) ? [{ c, g }] : [];
  }),
);
const label = computed(() => `Groups with ${isNameless(props.person.contact) ? "this number" : firstName(props.person.contact)}`);
</script>

<template>
  <template v-if="groups.length">
    <button data-sheet class="btn-icon size-8 text-ink aria-expanded:bg-surface-card" :aria-expanded="shown" :title="label" :aria-label="label" @click="shown = !shown">
      <Users :size="17" />
    </button>
    <HeaderSheet v-if="shown" :title="label" :label="label" @close="shown = false">
      <button
        v-for="{ c, g } in groups"
        :key="c.key"
        class="flex min-h-12 w-full items-center gap-2.5 rounded-lg px-2 text-left hover:bg-surface-soft hover:[--ring:var(--color-surface-soft)]"
        @click="emit('select', c.key)"
      >
        <GroupAvatar :faces="groupFaces(g)" :photo="tug.contactPhoto" size="sm" />
        <span class="preview-private min-w-0 flex-1">
          <GroupTitle :title="c.contact" class="text-[14px] leading-5 font-medium text-ink" />
          <span class="block text-[12px] leading-4 text-muted tabular-nums">{{ peopleCount(g) }}</span>
        </span>
        <span
          v-if="tug.newCount(c.key, c.notifications)"
          class="flex h-[18px] min-w-[18px] shrink-0 items-center justify-center rounded-full bg-primary px-1 text-[12px] leading-none font-semibold text-on-primary tabular-nums"
        >
          {{ tug.newCount(c.key, c.notifications) }}
        </span>
        <span v-else class="shrink-0 text-[12px] text-muted tabular-nums">{{ relativeTime(c.latest.at) }}</span>
      </button>
    </HeaderSheet>
  </template>
</template>
