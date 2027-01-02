<script setup lang="ts">
// "<tool> wants to text <name>", "Send report.pdf (2.1 MB) to your iPhone?" or "Tap "Share" in
// Notes.": the only way a text or a file from an AI tool (or `tug text`, `pickup drop`) is sent, or
// anything is pressed on the phone for one. Focus starts on Don't send
// and Esc means Don't send, so a stray Enter can't send anything. Send stays disabled for a
// moment after the card appears (and after the phone's picture, which comes a little later) and whenever tug's window isn't in front, so a click or key
// press meant for something else can't land on it. Every answer carries this card's id: it can
// never answer a different card. After 2 minutes it closes as not sent (Rust decides; the
// countdown is only for show).
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { FileUp, LoaderCircle, MessageSquareText, Smartphone } from "lucide-vue-next";
import { useDevToolsStore } from "../stores/devtools";
import { useFocusTrap } from "../lib/focusTrap";
import { askerName, countdown, fileFrom, filesQuestion, secondsLeft, sendArmed } from "../lib/devtools";
import { formatAddress } from "../lib/format";
import { formatSize } from "../lib/tugboat";
import type { DevToolsConfirm } from "../types/protocol";

const props = defineProps<{ request: DevToolsConfirm }>();
const devtools = useDevToolsStore();
const root = ref<HTMLElement | null>(null);
const dontSend = ref<HTMLButtonElement | null>(null);
const messageBox = ref<HTMLElement | null>(null);
const answer = (send: boolean) => void devtools.answer(props.request.id, send);
useFocusTrap(root, () => answer(false));

const now = ref(Date.now());
/** Whether all of it is there to see, and since when. */
const whole = computed(() => props.request.kind !== "phone" || props.request.image !== "");
const shownAt = ref(now.value);
watch(whole, () => (shownAt.value = Date.now()));
const focused = ref(document.hasFocus());
const overflowing = ref(false);
const onFocus = () => {
  focused.value = true;
  now.value = Date.now();
};
const onBlur = () => (focused.value = false);
let timer: number | undefined;
onMounted(async () => {
  window.addEventListener("focus", onFocus);
  window.addEventListener("blur", onBlur);
  // Ticks often enough to arm Send on time; the countdown only needs seconds.
  timer = window.setInterval(() => {
    now.value = Date.now();
    focused.value = document.hasFocus();
    if (now.value >= props.request.expiresAt && devtools.confirm?.id === props.request.id) devtools.confirm = null;
  }, 250);
  await nextTick();
  dontSend.value?.focus();
  const box = messageBox.value;
  overflowing.value = !!box && box.scrollHeight > box.clientHeight + 1;
});
onUnmounted(() => {
  window.clearInterval(timer);
  window.removeEventListener("focus", onFocus);
  window.removeEventListener("blur", onBlur);
});

const armed = computed(() => whole.value && sendArmed(shownAt.value, now.value, focused.value));
const left = computed(() => countdown(secondsLeft(props.request.expiresAt, now.value)));
const number = computed(() => (props.request.kind === "text" ? formatAddress(props.request.toAddress) : ""));
const markStyle = computed(() => {
  const m = props.request.kind === "phone" ? props.request.mark : null;
  return m && { left: `${m.x / 10}%`, top: `${m.y / 10}%`, width: `${m.w / 10}%`, height: `${m.h / 10}%` };
});
const showNumber = computed(() => props.request.kind === "text" && number.value !== props.request.toName);
</script>

<template>
  <div class="fixed inset-0 z-50 flex items-start justify-center bg-scrim">
    <div
      ref="root"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="confirm-title"
      aria-describedby="confirm-message"
      :class="['bark hang animate-hang-in max-h-[calc(100vh-12px)] max-w-[calc(100vw-24px)] overflow-y-auto p-5', request.kind === 'phone' ? 'flex w-[620px] gap-4 two:gap-6' : 'w-[420px]']"
    >
      <div class="flex min-w-0 flex-1 flex-col">
        <template v-if="request.kind === 'text'">
          <p class="caption flex items-center gap-2 text-muted">
            <MessageSquareText :size="14" /> Send a text?
          </p>
          <p id="confirm-title" class="mt-2 headline text-[20px] leading-tight">
            {{ askerName(request.tool) }} wants to text {{ request.toName }}
          </p>
          <p v-if="showNumber" class="mt-1 text-[13px] text-muted tabular-nums">{{ number }}</p>

          <p
            id="confirm-message"
            ref="messageBox"
            tabindex="0"
            class="selectable mt-5 max-h-48 overflow-y-auto rounded-lg bg-surface-card px-4 py-3 text-[14px] leading-snug whitespace-pre-wrap break-words text-ink"
          >{{ request.message }}</p>
          <p v-if="overflowing" class="mt-2 text-[12px] text-warning">
            This message is longer than the box. Scroll through all of it before you send.
          </p>
        </template>

        <template v-else-if="request.kind === 'files'">
          <p class="caption flex items-center gap-2 text-muted">
            <FileUp :size="14" /> Send files to your iPhone?
          </p>
          <p id="confirm-title" class="mt-2 headline text-[20px] leading-tight break-words">
            {{ filesQuestion(request.files) }}
          </p>
          <p class="mt-1 text-[13px] text-muted">{{ askerName(request.tool) }} is asking. They'll go to your iPhone with Wi-Fi Drop.</p>

          <ul
            id="confirm-message"
            ref="messageBox"
            tabindex="0"
            class="selectable mt-5 max-h-48 space-y-2 overflow-y-auto rounded-lg bg-surface-card px-4 py-3"
          >
            <li v-for="(f, i) in request.files" :key="i" class="min-w-0">
              <p class="flex items-baseline gap-2 text-[14px] leading-snug text-ink">
                <span class="min-w-0 flex-1 break-words">{{ f.name }}</span>
                <span class="shrink-0 text-[13px] text-muted">{{ formatSize(f.size) }}</span>
              </p>
              <p class="font-mono text-[12px] break-all text-muted">{{ fileFrom(f) }}</p>
            </li>
          </ul>
          <p v-if="overflowing" class="mt-2 text-[12px] text-warning">
            There are more files than fit in the box. Scroll through all of them before you send.
          </p>
        </template>

        <template v-else>
          <p class="caption flex items-center gap-2 text-muted">
            <Smartphone :size="14" /> Do this on your iPhone?
          </p>
          <p id="confirm-title" class="mt-2 headline text-[20px] leading-tight break-words">
            {{ request.sentence }}
          </p>
          <p id="confirm-message" class="mt-1 text-[13px] text-muted">
            {{ askerName(request.tool) }} is asking.{{ markStyle ? " The picture shows where it will touch." : "" }}
          </p>
          <template v-if="request.steps.length">
            <ol
              ref="messageBox"
              tabindex="0"
              aria-label="The steps"
              class="selectable mt-4 max-h-[min(38vh,260px)] space-y-2 overflow-y-auto rounded-lg bg-surface-card px-4 py-3 text-[14px] leading-snug text-ink"
            >
              <li v-for="(s, i) in request.steps" :key="i" class="flex gap-3">
                <span class="w-4 shrink-0 text-right text-muted tabular-nums">{{ i + 1 }}</span>
                <span class="min-w-0 break-words">
                  {{ s.sentence }}
                  <span v-if="s.text !== null" class="mt-0.5 block whitespace-pre-wrap">{{ s.text }}</span>
                </span>
              </li>
            </ol>
            <p v-if="overflowing" class="mt-2 text-[12px] text-warning">
              There are more steps than fit in the box. Scroll through all of them before you say yes.
            </p>
            <p class="mt-3 text-[13px] text-muted">
              You're asked again before it sends, buys, deletes or changes anything.
            </p>
          </template>
          <template v-else-if="request.text !== null">
            <p
              ref="messageBox"
              tabindex="0"
              aria-label="What will be typed"
              class="selectable mt-5 max-h-48 overflow-y-auto rounded-lg bg-surface-card px-4 py-3 text-[14px] leading-snug whitespace-pre-wrap break-words text-ink"
            >{{ request.text }}</p>
            <p v-if="overflowing" class="mt-2 text-[12px] text-warning">
              This is longer than the box. Scroll through all of it before you say yes.
            </p>
          </template>
        </template>

        <p :class="['text-[13px] text-muted', request.kind === 'phone' ? 'mt-auto pt-4' : 'mt-4']">
          <template v-if="request.kind === 'phone'">Nothing happens on your iPhone unless you click Do it. This closes in {{ left }}.</template>
          <template v-else>Nothing is sent unless you click Send. This closes in {{ left }}.</template>
        </p>

        <div class="mt-5 grid grid-cols-2 gap-2">
          <button ref="dontSend" class="btn-secondary" @click="answer(false)">{{ request.kind === "phone" ? "Don't do it" : "Don't send" }}</button>
          <button class="btn-primary" :disabled="!armed" @click="armed && answer(true)">{{ request.kind === "phone" ? "Do it" : "Send" }}</button>
        </div>
      </div>
      <div v-if="request.kind === 'phone'" class="relative shrink-0 self-start overflow-hidden rounded-xl">
        <div v-if="!whole" role="status" class="flex aspect-[9/19.5] h-[min(68vh,480px)] max-two:h-[min(56vh,300px)] flex-col items-center justify-center gap-3 bg-surface-card text-[13px] text-muted">
          <LoaderCircle :size="18" class="animate-spin" />
          Getting your screen
        </div>
        <img v-else :src="request.image" alt="Your iPhone's screen now" draggable="false" class="block max-h-[min(68vh,480px)] w-auto max-two:max-h-[min(56vh,300px)]" />
        <div v-if="whole && markStyle" class="phone-mark absolute rounded-md" :style="markStyle" />
      </div>
    </div>
  </div>
</template>

<style scoped>
/* The spot stays as it is and everything around it darkens, so it's clear on any screen. */
.phone-mark {
  box-shadow:
    0 0 0 3px var(--color-warning),
    0 0 0 2000px rgb(0 0 0 / 45%);
}
</style>
