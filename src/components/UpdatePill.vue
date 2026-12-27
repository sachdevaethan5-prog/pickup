<script setup lang="ts">
// The Update button, like Teams': it only appears once a new version has downloaded and been
// checked ("Update"), or on the portable exe once one is out ("Update available. Download"). Pressing Update
// asks before anything restarts (UpdateConfirm); tug never restarts by itself.
import { computed } from "vue";
import { ArrowUp } from "lucide-vue-next";
import { useUpdateStore } from "../stores/update";

const update = useUpdateStore();
const pill = computed(() => update.pill);
</script>

<template>
  <button
    v-if="pill"
    class="inline-flex h-6 shrink-0 items-center gap-1 rounded-md bg-primary px-2 text-[12px] font-medium text-on-primary transition-colors hover:bg-primary-active"
    :title="pill.title"
    :aria-label="pill.title"
    @click="update.pressPill()"
  >
    <ArrowUp :size="13" aria-hidden="true" />
    {{ pill.label }}
  </button>
</template>
