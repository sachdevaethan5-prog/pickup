<script setup lang="ts">
// One round picture is a person, two that overlap are a group: the first two people in it, with one letter
// each. The second one has a ring in the colour behind it, `--ring`.
import { computed } from "vue";
import { UserRound } from "lucide-vue-next";
import { avatarTone, initials, isNameless } from "../lib/format";

const props = defineProps<{
  faces: string[];
  /** 40 px, 32 px, and 36 px on the desktop. */
  size?: "md" | "sm" | "desk";
  photo: (name: string) => string | null;
}>();
const SIZES = { md: ["size-10", "size-6"], sm: ["size-8", "size-[19px]"], desk: ["size-9", "size-[22px]"] };
const size = computed(() => SIZES[props.size ?? "md"]);
const two = computed(() =>
  [props.faces[0] ?? "", props.faces[1] ?? ""].map((name) => ({ name, nameless: isNameless(name), photo: isNameless(name) ? null : props.photo(name) })),
);
</script>

<template>
  <span :class="['preview-private relative block shrink-0', size[0]]" aria-hidden="true">
    <span
      v-for="(p, i) in two"
      :key="i"
      :class="[
        'absolute grid place-items-center overflow-hidden rounded-full text-[12px] leading-none font-medium',
        size[1],
        i ? 'right-0 bottom-0 shadow-[0_0_0_2px_var(--ring,var(--color-canvas))]' : 'top-0 left-0',
        p.nameless ? 'bg-surface-strong text-ink' : avatarTone(p.name.toLowerCase()),
      ]"
    >
      <img v-if="p.photo" :src="p.photo" alt="" class="size-full object-cover" draggable="false" />
      <UserRound v-else-if="p.nameless" :size="13" />
      <template v-else>{{ initials(p.name).slice(0, 1) }}</template>
    </span>
  </span>
</template>
