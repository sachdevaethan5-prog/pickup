<script setup lang="ts">
import { computed, onUnmounted, ref } from "vue";
import { Phone, PhoneOff, UserRound, X } from "lucide-vue-next";
import { appLabel, avatarTone, callApp, cleanName, duration, initials, isNameless } from "../lib/format";
import { callerLine } from "../lib/sharePrivacy";
import { useCallsStore } from "./calls";
import type { PhoneNotification } from "../types/protocol";

// Who is ringing, with Answer, Decline and Record: in Pickup's window (IncomingCall) and in the call window
// (`desk`), which has no keyboard.
const props = defineProps<{
  call: PhoneNotification;
  photo: string | null;
  /** While the screen is shared or presented it says only that a call is ringing (lib/sharePrivacy). */
  hidden: boolean;
  busy: "answer" | "decline" | "record" | null;
  desk?: boolean;
  /** Why answering or declining didn't work. */
  problem?: string;
}>();
const emit = defineEmits<{ respond: [answer: boolean, record?: boolean]; hide: [] }>();
const root = ref<HTMLElement | null>(null);
const answerButton = ref<HTMLButtonElement | null>(null);
const declineButton = ref<HTMLButtonElement | null>(null);
defineExpose({ root, answerButton, declineButton });

const name = computed(() => cleanName(props.call.title) || "Unknown caller");
const shownName = computed(() => callerLine(name.value, props.hidden));
const source = computed(() => appLabel(props.call));
// iOS puts "mobile", "iPhone" and the like here; a bare "Incoming Call" says nothing new.
const detail = computed(() => {
  // Which app matters more than which of their numbers.
  if (callApp(props.call)) return source.value;
  if (onPc.value?.place) return onPc.value.place;
  const d = props.call.subtitle || props.call.message;
  return d && !/^incoming (voice |video )?call$/i.test(d.trim()) ? d : "";
});
// With the iPhone's calls on this PC: whose company it is, and the call's sound comes here when it's
// answered here.
const calls = useCallsStore();
type Ringing = (typeof calls.now.calls)[number] | null;
const onPc = computed<Ringing>((was) => {
  if (callApp(props.call)) return null;
  const found = calls.now.calls.find((c) => c.state === "ringing" && c.otherApp === null && c.here !== null);
  // Pressed, and it doesn't ring any more: the words stay as they were until the card has gone.
  return found ?? (props.busy && was ? was : null);
});
const answersHere = computed(() => onPc.value !== null && calls.now.canPlayHere);
const canAnswer = computed(() => props.call.flags.positiveAction);
const canDecline = computed(() => props.call.flags.negativeAction);
/** Answers it, brings its sound to this PC and records. */
const canRecord = computed(() => canAnswer.value && calls.now.crm && !callApp(props.call));

// How long it's been ringing, ticking.
const now = ref(Date.now());
const ticker = window.setInterval(() => (now.value = Date.now()), 1000);
const ringingFor = computed(() => duration(Math.max(0, (now.value - props.call.receivedAt) / 1000)));

onUnmounted(() => window.clearInterval(ticker));

/** Where answering puts the call. */
const where = computed(() => (answersHere.value ? "Answer on this PC" : props.desk ? "Answer on iPhone" : "Answer"));
const tip = computed(() => (answersHere.value ? "Answer on this PC" : props.desk ? "Answer on your iPhone" : "Answer") + (props.desk ? "" : " (Enter)"));
</script>

<template>
  <div
    ref="root"
    role="alertdialog"
    aria-modal="true"
    aria-labelledby="call-name"
    aria-describedby="call-detail"
    class="bark hang w-[400px] max-w-[calc(100vw-24px)] p-4 outline-none"
  >
    <div class="flex items-center gap-3">
      <div class="relative size-12 shrink-0" aria-hidden="true">
        <span class="animate-call-ring absolute inset-0 rounded-full border-2 border-success" />
        <img v-if="photo && !hidden" :src="photo" alt="" class="relative size-12 rounded-full object-cover" />
        <span
          v-else
          :class="['relative grid size-12 place-items-center rounded-full text-[14px] font-medium', hidden || isNameless(name) ? 'bg-surface-strong text-ink' : avatarTone(name.trim().toLowerCase())]"
        >
          <Phone v-if="hidden" :size="20" />
          <UserRound v-else-if="isNameless(name)" :size="22" />
          <template v-else>{{ initials(name) }}</template>
        </span>
      </div>
      <div class="min-w-0 flex-1">
        <p id="call-name" class="headline text-[20px] leading-tight wrap-anywhere">{{ shownName }}</p>
        <p id="call-detail" class="mt-0.5 truncate text-[13px] text-muted">
          <template v-if="!hidden">{{ detail || source }}, </template>Ringing <span class="tabular-nums">{{ ringingFor }}</span>
        </p>
        <p v-if="problem" role="status" class="mt-0.5 text-[13px] leading-[18px] text-balance text-error">{{ problem }}</p>
      </div>
      <button
        class="-mt-1 -mr-1 flex h-7 shrink-0 items-center gap-1 self-start rounded-md px-2 text-[12px] text-muted transition-colors hover:bg-surface-card hover:text-ink"
        :title="`Hide this card${desk ? '' : ' (Esc)'}. Your iPhone keeps ringing`"
        @click="emit('hide')"
      >
        <X :size="14" aria-hidden="true" /> Hide
      </button>
    </div>

    <!-- Answer and record is under Answer and only there: a click that falls short of Decline hits nothing. -->
    <div :class="['mt-4 grid gap-2', canDecline && canAnswer && 'grid-cols-2']">
      <button
        v-if="canDecline"
        ref="declineButton"
        class="btn h-10 rounded-[10px] bg-decline text-white hover:opacity-90 disabled:opacity-60"
        :disabled="busy !== null"
        @click="emit('respond', false)"
      >
        <PhoneOff :size="17" />
        {{ busy === "decline" ? "Declining…" : "Decline" }}
      </button>
      <button
        v-if="canAnswer"
        ref="answerButton"
        class="btn h-10 rounded-[10px] bg-answer text-white hover:opacity-90 disabled:opacity-60"
        :disabled="busy !== null"
        :title="tip"
        @click="emit('respond', true)"
      >
        <Phone :size="17" />
        {{ busy === "answer" ? "Answering…" : where }}
      </button>
      <button v-if="canRecord" :class="['btn-secondary h-10 rounded-[10px]', canDecline && 'col-start-2']" :disabled="busy !== null" title="Answers on this PC and records the call" @click="emit('respond', true, true)">
        <i class="size-2.5 shrink-0 rounded-full bg-[var(--color-rec,#ff5f47)]" aria-hidden="true" />
        {{ busy === "record" ? "Answering…" : "Answer and record" }}
      </button>
    </div>
    <p v-if="!canAnswer && !canDecline" class="text-[13px] text-muted">Answer it on your iPhone.</p>
  </div>
</template>
