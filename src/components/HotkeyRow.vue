<script setup lang="ts">
// Which keys a shortcut uses, and other ones to press when an app already has them.
import { CircleAlert } from "lucide-vue-next";
import { hotkeyLabel } from "../lib/codeFill";
import SettingsRow from "./SettingsRow.vue";
defineProps<{ options: readonly string[]; inUse: boolean; alternatives: string[] }>();
const keys = defineModel<string>({ required: true });
</script>

<template>
  <SettingsRow label="Shortcut">
    <template v-if="inUse" #below>
      <div class="mt-1 flex flex-wrap items-center gap-1.5 text-[12px] text-ink" role="alert">
        <CircleAlert :size="14" class="shrink-0 text-error" /> Another app has it. Try
        <button v-for="h in alternatives" :key="h" class="btn-secondary btn-sm" :aria-label="`Use ${hotkeyLabel(h)}`" @click="keys = h">
          {{ hotkeyLabel(h) }}
        </button>
      </div>
    </template>
    <select v-model="keys" class="select" aria-label="Shortcut">
      <option v-for="h in options" :key="h" :value="h">{{ hotkeyLabel(h) }}</option>
    </select>
  </SettingsRow>
</template>
