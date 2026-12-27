<script setup lang="ts">
import { computed, nextTick, onMounted, ref } from "vue";
import RingingCard from "../calls/RingingCard.vue";
import { useTugStore } from "../stores/tug";
import { useFocusTrap } from "../lib/focusTrap";
import { AnswerGate, type CallKeyTarget } from "../lib/callKeys";
import { cleanName } from "../lib/format";
import type { PhoneNotification } from "../types/protocol";

// The phone is ringing: the notch grown over everything, answered or declined on the iPhone (ANCS
// actions). It goes as soon as the phone stops ringing, from here or anywhere else.
const props = defineProps<{ call: PhoneNotification }>();
const tug = useTugStore();
const card = ref<InstanceType<typeof RingingCard> | null>(null);
const root = computed(() => card.value?.root ?? null);
const busy = ref<"answer" | "decline" | "record" | null>(null);

async function respond(answer: boolean, record = false) {
  if (busy.value) return;
  busy.value = record ? "record" : answer ? "answer" : "decline";
  await tug.respondToCall(props.call, answer, record);
  busy.value = null;
}

// Esc only hides the card (the phone keeps ringing), as Esc closes everything else in tug: a
// reflex must never hang up on someone. Focus stays on the card, never on Answer (a focused
// button fires on Space or Enter), so a keypress meant for whatever you were typing when the
// call came in can't pick it up. Space never answers or declines; Enter answers only after the
// card has been up for a moment with no keystrokes (lib/callKeys.ts). Otherwise, click.
useFocusTrap(root, () => tug.hideCall(props.call.id));
const gate = new AnswerGate(Date.now());
function keyTarget(e: KeyboardEvent): CallKeyTarget {
  if (e.target === root.value) return "card";
  if (e.target === card.value?.answerButton) return "answer";
  if (e.target === card.value?.declineButton) return "decline";
  return "other";
}
function onKey(e: KeyboardEvent) {
  const type = e.type === "keyup" ? "keyup" : "keydown";
  const action = gate.key({ key: e.key, repeat: e.repeat, isComposing: e.isComposing, type }, keyTarget(e), Date.now());
  if (action === "block" || action === "answer") {
    e.preventDefault();
    e.stopPropagation();
  }
  if (action === "answer" && props.call.flags.positiveAction) void respond(true);
}
onMounted(async () => {
  await nextTick();
  root.value?.focus();
});
</script>

<template>
  <div class="fixed inset-0 z-50 flex items-start justify-center bg-scrim backdrop-blur-[3px]">
    <RingingCard
      ref="card"
      :call="call"
      :photo="tug.contactPhoto(cleanName(call.title) || 'Unknown caller')"
      :hidden="tug.previewsHidden"
      :busy="busy"
      tabindex="-1"
      class="animate-hang-in"
      @keydown.capture="onKey"
      @keyup.capture="onKey"
      @respond="respond"
      @hide="tug.hideCall(call.id)"
    />
  </div>
</template>
