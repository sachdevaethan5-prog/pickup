<script setup lang="ts">
import { nextTick, onMounted, ref } from "vue";
import { useTugStore } from "../stores/tug";
import { useFocusTrap } from "../lib/focusTrap";

const tug = useTugStore();
const root = ref<HTMLElement | null>(null);
const cancel = ref<HTMLButtonElement | null>(null);
// Esc cancels; focus starts on Cancel so a stray Enter can't approve a pairing.
useFocusTrap(root, () => void tug.confirmPairing(false));
onMounted(async () => {
  await nextTick();
  cancel.value?.focus();
});
</script>

<template>
  <div class="fixed inset-0 z-50 flex items-start justify-center bg-scrim">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      aria-labelledby="pairing-title"
      class="bark hang animate-hang-in w-[380px] max-w-[calc(100vw-24px)] p-5"
    >
      <!-- ConfirmOnly: Windows has accepted; the user confirms on the iPhone. Nothing to do here. -->
      <template v-if="tug.pairingRequest?.confirmOnPhone">
        <p id="pairing-title" class="headline text-[20px] leading-tight">
          Tap Pair on your iPhone
        </p>
        <p class="mt-1 text-[14px] text-muted">{{ tug.pairingRequest?.deviceName }}</p>
        <p class="mt-4 text-[13px] text-muted">Pickup carries on once you do.</p>
        <div class="mt-6 flex justify-end">
          <button ref="cancel" class="btn-secondary" @click="tug.confirmPairing(false)">Close</button>
        </div>
      </template>
      <template v-else>
        <p id="pairing-title" class="headline text-[20px] leading-tight">
          {{ tug.pairingRequest?.pin ? "Same code on your iPhone?" : "Pair with this phone?" }}
        </p>
        <p class="mt-1 text-[14px] text-muted">{{ tug.pairingRequest?.deviceName }}</p>

        <p v-if="tug.pairingRequest?.pin" class="digits my-6 text-center">
          {{ tug.pairingRequest.pin }}
        </p>
        <p class="text-[13px] text-muted">
          {{
            tug.pairingRequest?.pin
              ? "If it is, press Pair here and on the phone."
              : "Press Pair here, then on your iPhone."
          }}
        </p>

        <div class="mt-5 grid grid-cols-2 gap-2">
          <button ref="cancel" class="btn-secondary" @click="tug.confirmPairing(false)">Cancel</button>
          <button class="btn-primary" @click="tug.confirmPairing(true)">Pair</button>
        </div>
      </template>
    </div>
  </div>
</template>
