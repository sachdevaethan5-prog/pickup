<script setup lang="ts">
// What a group is called, in one line. Where there's no room, "and others" isn't what goes.
import { computed } from "vue";
import { cutName } from "../lib/groups";

const props = defineProps<{ title: string }>();
const parts = computed(() => cutName(props.title));
</script>

<template>
  <span class="flex min-w-0" :title="title"><span class="truncate">{{ parts[0] }}</span><span v-if="parts[1]" class="shrink-0 whitespace-pre">{{ parts[1] }}</span></span>
</template>
