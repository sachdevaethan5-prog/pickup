<script setup lang="ts">
// A click on a number in the CRM brings Pickup up with one question and one button.
// Only a press on Call dials; the link itself never does.
import { computed, nextTick, onMounted, ref } from "vue";
import { Phone, User, X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useFocusTrap } from "../lib/focusTrap";
import { AnswerGate } from "../lib/callKeys";
import { avatarTone, formatAddress, initials } from "../lib/format";
import { callQuestion, useCallsStore, type AskedCall } from "./calls";

const props = defineProps<{ card: AskedCall }>();
const tug = useTugStore();
const calls = useCallsStore();
const root = ref<HTMLElement | null>(null);
const callButton = ref<HTMLButtonElement | null>(null);

const hidden = computed(() => tug.previewsHidden);
const photo = computed(() => (hidden.value || !props.card.name ? null : tug.contactPhoto(props.card.name)));
const ready = computed(() => calls.now.line === "ready");

const busy = ref(false);
async function answer(call: boolean) {
  if (busy.value || (call && !ready.value)) return;
  busy.value = true;
  const wrong = await calls.card(call);
  busy.value = false;
  if (wrong) tug.notify("error", wrong);
}

// As on the ringing card: Enter counts only once the card has been up for a moment without a keystroke,
// so one meant for whatever you were typing can't call anybody.
useFocusTrap(root, () => void answer(false));
const gate = new AnswerGate(Date.now());
function onKey(e: KeyboardEvent) {
  const target = e.target === root.value ? "card" : e.target === callButton.value ? "answer" : "other";
  const type = e.type === "keyup" ? "keyup" : "keydown";
  const action = gate.key({ key: e.key, repeat: e.repeat, isComposing: e.isComposing, type }, target, Date.now());
  if (action === "block" || action === "answer") {
    e.preventDefault();
    e.stopPropagation();
  }
  if (action === "answer") void answer(true);
}
onMounted(async () => {
  await nextTick();
  root.value?.focus();
});
</script>

<template>
  <div class="fixed inset-0 z-50 flex items-start justify-center bg-scrim backdrop-blur-[3px]" @click.self="answer(false)">
    <div
      ref="root"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="ask-name"
      aria-describedby="ask-detail"
      tabindex="-1"
      :class="['bark hang animate-hang-in w-[400px] max-w-[calc(100vw-24px)] p-4 outline-none', hidden && 'previews-hidden']"
      @keydown.capture="onKey"
      @keyup.capture="onKey"
    >
      <div class="flex items-center gap-3">
        <img v-if="photo" :src="photo" alt="" class="size-12 shrink-0 rounded-full object-cover" />
        <span
          v-else
          :class="['grid size-12 shrink-0 place-items-center rounded-full text-[14px] font-medium', hidden || !card.name ? 'bg-surface-strong text-ink' : avatarTone(card.name.trim().toLowerCase())]"
          aria-hidden="true"
        >
          <User v-if="hidden || !card.name" :size="22" />
          <template v-else>{{ initials(card.name) }}</template>
        </span>
        <div class="min-w-0 flex-1">
          <p id="ask-name" class="headline preview-private text-[20px] leading-tight wrap-anywhere">{{ callQuestion(card) }}</p>
          <div id="ask-detail" class="text-[13px] leading-[18px] text-muted">
            <p v-if="card.name" class="preview-private mt-0.5 truncate">{{ formatAddress(card.number) }}</p>
            <p v-if="!ready" class="mt-0.5 text-balance">Connecting to your iPhone…</p>
          </div>
        </div>
        <button
          class="-mt-1 -mr-1 flex h-7 shrink-0 items-center gap-1 self-start rounded-md px-2 text-[12px] text-muted transition-colors hover:bg-surface-card hover:text-ink"
          title="Cancel (Esc)"
          @click="answer(false)"
        >
          <X :size="14" aria-hidden="true" /> Cancel
        </button>
      </div>
      <button
        ref="callButton"
        class="btn mt-4 h-10 w-full rounded-[10px] bg-answer text-white hover:opacity-90 disabled:opacity-60"
        :disabled="busy || !ready"
        title="Call (Enter)"
        @click="answer(true)"
      >
        <Phone :size="17" /> Call
      </button>
    </div>
  </div>
</template>
