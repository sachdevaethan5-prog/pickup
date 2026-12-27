<script setup lang="ts">
// Settings › AI tools › Phone screen › Pair without a cable. iPhones can only see and pair with this
// PC while this is on the page (phone_link/air_pair.rs). The owner does it on the phone: this says
// what to tap and shows the code.
import { computed, onMounted, onUnmounted, ref } from "vue";
import { LoaderCircle } from "lucide-vue-next";
import { airPair, spaced, wrongCode } from "../lib/airPair";
import { networkAccess, PUBLIC_NETWORK, type NetworkAccess as Access } from "../lib/networkAccess";
import type { AirPairing } from "../types/protocol";
import NetworkAccess from "./NetworkAccess.vue";

const emit = defineEmits<{ paired: [phone: string]; close: [] }>();

const now = ref<AirPairing | null>(null);
/** Windows has to let the iPhone reach this PC first: Pickup asks (NetworkAccess), then pairing starts. */
const access = ref<Access | null>(null);
const over = computed(() => now.value?.state === "stopped");
let stop = () => {};
let gone = false;
const ask = () => networkAccess().catch(() => null);
async function start() {
  stop();
  now.value = null;
  const a = await ask();
  if (gone) return;
  access.value = a?.needed ? a : null;
  if (access.value) return;
  stop = airPair(async (s) => {
    // The backend found the network set to Public after all: the same card asks.
    if (s.state === "publicNetwork") access.value = { ...((await ask()) ?? PUBLIC_NETWORK), needed: true };
    else now.value = s;
    if (s.state === "paired") emit("paired", s.phone);
  });
}

const root = ref<HTMLElement | null>(null);
onMounted(() => {
  start();
  // The button that opened this is gone.
  root.value?.focus();
});
onUnmounted(() => {
  gone = true;
  stop();
});
</script>

<template>
  <div ref="root" tabindex="-1" role="group" aria-label="Pair without a cable" class="text-[13px] text-ink outline-none">
    <NetworkAccess v-if="access" :access="access" what="pair" class="max-w-[420px]" @allowed="start">
      <button type="button" class="btn-secondary btn-sm" @click="emit('close')">Cancel</button>
    </NetworkAccess>
    <div v-else aria-live="polite">
      <p v-if="!now || now.state === 'paired'" class="flex items-center gap-2 text-muted">
        <LoaderCircle :size="14" aria-hidden="true" class="animate-spin motion-reduce:animate-none" /> Getting ready…
      </p>

      <template v-else-if="now.state === 'waiting'">
        <p v-if="now.wrong" class="mb-2 text-error">{{ wrongCode(now.wrong, now.name) }}</p>
        <p>Unlock your iPhone and use the same Wi-Fi as this PC. Then, on the iPhone:</p>
        <ol class="mt-2 list-decimal space-y-1 pl-5 marker:text-muted">
          <li>Open Settings › Privacy &amp; Security › Developer Mode › Remote Device Pairing.</li>
          <li>Tap <span class="font-medium">{{ now.name }}</span>, and Pair if it asks.</li>
          <li>Type the code that shows up here.</li>
        </ol>
        <details class="mt-3 text-[12px]">
          <summary class="cursor-pointer text-muted select-none hover:text-ink">Can't find it?</summary>
          <ul class="mt-2 list-disc space-y-1 pl-5">
            <li>It's new in iOS 27.</li>
            <li>Turn Developer Mode on first. The iPhone restarts once.</li>
            <li>Turn off a VPN on the iPhone or this PC.</li>
          </ul>
        </details>
      </template>

      <template v-else-if="now.state === 'code'">
        <p>Type this code on your iPhone:</p>
        <p class="digits my-4 text-[40px]!">{{ spaced(now.code) }}</p>
      </template>

      <p v-else-if="now.state === 'stopped'">{{ now.why }}</p>
    </div>

    <div v-if="!access" class="mt-3 flex flex-wrap items-center gap-2">
      <button v-if="over" type="button" class="btn-primary btn-sm" @click="start">Start again</button>
      <button type="button" class="btn-secondary btn-sm" @click="emit('close')">{{ over ? "Close" : "Cancel" }}</button>
      <p v-if="now?.state === 'waiting'" class="min-w-40 flex-1 text-[12px] text-muted">Stops by itself after 3 minutes.</p>
    </div>
  </div>
</template>
