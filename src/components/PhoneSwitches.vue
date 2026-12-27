<script setup lang="ts">
// The switches this PC needs on the iPhone (lib/phoneSwitches), as rows that tick themselves off.
// Each is on, off, checking (briefly) or waiting (can't be read right now, with the reason): never
// shown as off before the phone has answered.
import { Check, LoaderCircle } from "lucide-vue-next";
import type { PhoneSwitch } from "../lib/phoneSwitches";
defineProps<{ switches: PhoneSwitch[] }>();
defineEmits<{ recheck: [] }>();
const WORD: Record<PhoneSwitch["state"], string> = { on: "On", off: "Off", checking: "Checking", waiting: "Waiting" };
</script>

<template>
  <ul class="divide-y divide-hairline">
    <li v-for="x in switches" :key="x.label" class="flex min-h-11 items-center gap-4 px-4 py-2">
      <span class="min-w-0 flex-1">
        <span class="block text-[13px] text-ink">{{ x.label }}</span>
        <span class="block text-[12px] leading-snug text-muted">
          {{ x.state === "on" || !x.note ? x.why + (x.required ? "" : ", optional") : x.note }}
          <button v-if="x.recheck" class="font-medium text-primary-ink underline-offset-2 hover:underline" @click="$emit('recheck')">Check again</button>
        </span>
      </span>
      <span :class="['flex shrink-0 items-center gap-1.5 text-[12px]', x.state === 'on' ? 'text-success' : 'text-muted']">
        <Check v-if="x.state === 'on'" :size="16" />
        <LoaderCircle v-else-if="x.state === 'checking'" :size="14" class="animate-spin" />
        {{ WORD[x.state] }}
      </span>
    </li>
  </ul>
</template>
