<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { Check, Copy, Eye, LoaderCircle, X } from "lucide-vue-next";
import { api, errorMessage, on } from "../lib/ipc";
import { appLabel, avatarTone, initials, MESSAGES_APP } from "../lib/format";
import type { SignIn, SignInDoing } from "../types/protocol";
import AuthenticatorCard from "./AuthenticatorCard.vue";

const request = ref<SignIn | null>(null);
const icon = ref<string | null>(null);
const shown = ref(false);
const answered = ref<"" | "sending" | "sent" | "approved" | "denied">("");
/** What was pressed last, for saying what's happening. */
const pressed = ref(true);
/** How far it is. Empty until the phone has answered. */
const doing = ref<SignInDoing | "">("");
/** What the owner has to unlock on the phone first. */
const unlock = ref<string | null>(null);
const progress = computed(() => {
  if (unlock.value) return unlock.value;
  switch (doing.value) {
    case "opening":
      return "Opening the request on your iPhone";
    case "pressing":
      return `Pressing ${pressed.value ? "Approve" : "Deny"} on your iPhone`;
    case "checking":
      return "Checking that it went through";
    default:
      return "Connecting to your iPhone";
  }
});
/** The phone wants the number the browser shows before it lets this through. */
const wantsNumber = ref(false);
const number = ref("");
const numberBox = ref<HTMLInputElement | null>(null);
const problem = ref("");
/** Off for a moment after it comes up, so a click meant for what was under it can't approve anything. */
const armed = ref(false);
let armTimer: number | undefined;
const stops: (() => void)[] = [];

onMounted(async () => {
  stops.push(await on("sign-in", (s) => (request.value = s)));
  stops.push(await on("sign-in-doing", (d) => (doing.value = d)));
  stops.push(await on("phone-waiting", (what) => (unlock.value = what)));
  const now = await api.signInShowing();
  request.value ??= now;
});
onUnmounted(() => stops.forEach((stop) => stop()));

const app = computed(() => (request.value ? appLabel(request.value) : ""));
const from = computed(() => request.value?.from || app.value);
const covered = computed(() => !!request.value?.hidden && !shown.value);

// A newer sign-in took this one's place (the same one marked copied keeps what's on screen).
watch(
  () => request.value && `${request.value.notificationId} ${request.value.code} ${request.value.text}`,
  () => {
    shown.value = false;
    answered.value = "";
    problem.value = "";
    wantsNumber.value = false;
    number.value = "";
    armed.value = false;
    window.clearTimeout(armTimer);
    armTimer = window.setTimeout(() => (armed.value = true), 700);
  },
);
watch(
  () => request.value?.appId,
  async (id) => {
    icon.value = null;
    // A texted code is from its sender, not from the Messages app: their letter, not its icon.
    if (!id || id === MESSAGES_APP) return;
    const uri = await api.appIcon(id).catch(() => null);
    if (request.value?.appId === id) icon.value = uri;
  },
);

const say = (e: unknown) => (problem.value = errorMessage(e));

async function copy() {
  if (!request.value?.code) return;
  problem.value = "";
  await api.copyCodePrivately(request.value.code).catch(say);
}

/** Pressed on the phone's own screen, which takes a few seconds. */
async function answerOnScreen(approve: boolean) {
  const about = request.value;
  if (!about || !armed.value || answered.value) return;
  problem.value = "";
  pressed.value = approve;
  doing.value = "";
  answered.value = "sending";
  const typed = approve && wantsNumber.value ? number.value.trim() : null;
  const same = () => request.value?.notificationId === about.notificationId;
  try {
    const how = await api.signInAnswer(approve, typed);
    if (!same()) return;
    answered.value = how === "needsNumber" ? "" : how;
    if (how === "needsNumber") {
      wantsNumber.value = true;
      await nextTick();
      numberBox.value?.focus();
    }
  } catch (e) {
    if (!same()) return;
    answered.value = "";
    say(e);
    // The box is there again, to type another number.
    await nextTick();
    numberBox.value?.focus();
  }
}

async function answer(positive: boolean) {
  if (request.value?.onScreen) return answerOnScreen(positive);
  const id = request.value?.notificationId;
  if (id == null || !armed.value || answered.value) return;
  problem.value = "";
  answered.value = "sending";
  try {
    await api.performAction(id, positive);
    answered.value = "sent";
  } catch (e) {
    answered.value = "";
    say(e);
  }
}
</script>

<template>
  <AuthenticatorCard v-if="request?.authenticator" :live="request.authenticator" :hidden="request.hidden" />
  <main v-else-if="request" role="alert" class="bark flex h-full flex-col p-4 shadow-none">
    <header class="flex items-center gap-3">
      <img
        v-if="icon"
        :src="icon"
        alt=""
        draggable="false"
        class="size-9 shrink-0 rounded-lg object-cover"
        @error="icon = null"
      />
      <div
        v-else
        aria-hidden="true"
        :class="[avatarTone(request.appId === MESSAGES_APP ? from.toLowerCase() : request.appId), 'flex size-9 shrink-0 items-center justify-center rounded-lg text-[13px] font-medium']"
      >
        {{ initials(request.appId === MESSAGES_APP ? from : app).slice(0, 1) }}
      </div>
      <div class="min-w-0 flex-1 leading-tight">
        <p class="truncate text-[14px] font-medium text-ink">{{ from }}</p>
        <p v-if="from !== app" class="mt-0.5 truncate text-[12px] text-muted">{{ app }}</p>
      </div>
      <button
        type="button"
        aria-label="Close"
        class="btn-icon -mt-3 -mr-1"
        @click="api.signInDismiss()"
      >
        <X :size="15" />
      </button>
    </header>

    <template v-if="request.code">
      <div class="mt-3 flex h-10 items-center justify-between gap-3">
        <p class="selectable digits">
          {{ covered ? "•".repeat(request.code.length) : request.shown }}
        </p>
        <button v-if="covered" type="button" class="btn-secondary btn-sm" @click="shown = true"><Eye :size="14" /> Show</button>
        <p v-else-if="request.copied" class="flex shrink-0 items-center gap-1.5 text-[13px] text-ink">
          <Check :size="15" class="text-success" /> Copied
        </p>
        <button v-else type="button" class="btn-primary btn-sm" @click="copy"><Copy :size="14" /> Copy</button>
      </div>
      <p :class="['mt-2.5 line-clamp-2 text-[13px] leading-[1.45] break-words', problem ? 'text-error' : 'text-muted']">
        {{ problem || (covered ? "Hidden while you're sharing your screen." : request.text) }}
      </p>
    </template>

    <template v-else>
      <!-- The question is the whole window: it fills the room between who asks and the answer. -->
      <p class="flex min-h-0 flex-1 items-center py-2 text-[15px] leading-[1.35] break-words text-ink">
        <span v-if="request.onScreen && problem" role="status" class="line-clamp-3 text-error">{{ problem }}</span>
        <span v-else-if="wantsNumber && !answered">Your iPhone wants the number your browser is showing.</span>
        <span v-else class="line-clamp-3">{{ covered ? "Hidden while you're sharing your screen." : request.text }}</span>
      </p>
      <p v-if="problem && !request.onScreen" class="mt-auto text-[13px] text-error">{{ problem }}</p>
      <p v-else-if="answered === 'sent'" class="mt-auto flex h-8 items-center gap-1.5 text-[13px] text-ink">
        <Check :size="15" class="text-success" /> Sent to your iPhone
      </p>
      <p v-else-if="answered === 'approved' || answered === 'denied'" role="status" class="mt-auto flex h-8 items-center gap-1.5 text-[13px] text-ink">
        <Check :size="15" class="text-success" /> {{ answered === "approved" ? "Approved" : "Denied" }} on your iPhone
      </p>
      <p v-else-if="request.onScreen && answered === 'sending'" role="status" class="mt-auto flex h-8 items-center gap-1.5 text-[13px] text-muted">
        <LoaderCircle :size="15" class="animate-spin motion-reduce:animate-none" /> {{ progress }}
      </p>
      <form v-else-if="wantsNumber" class="mt-auto flex gap-2" @submit.prevent="number.trim() && answer(true)">
        <input
          ref="numberBox"
          v-model="number"
          inputmode="numeric"
          autocomplete="off"
          maxlength="8"
          aria-label="Number from your browser"
          placeholder="Number"
          class="input h-8 min-w-0 flex-1 tabular-nums"
        />
        <button type="button" class="btn-secondary btn-sm" @click="answer(false)">Deny</button>
        <button type="submit" class="btn btn-sm bg-answer text-white hover:opacity-90 disabled:bg-surface-card disabled:text-muted" :disabled="!number.trim()">Approve</button>
      </form>
      <div v-else-if="request.onScreen" class="mt-auto grid grid-cols-2 gap-2">
        <button type="button" class="btn-secondary btn-sm" :disabled="!armed" @click="answer(false)">Deny</button>
        <button type="button" class="btn btn-sm bg-answer text-white hover:opacity-90 disabled:bg-surface-card disabled:text-muted" :disabled="!armed" @click="answer(true)">Approve</button>
      </div>
      <div v-else-if="request.approve && request.deny" class="mt-auto grid grid-cols-2 gap-2">
        <button type="button" class="btn-secondary btn-sm" :disabled="!armed || !!answered" @click="answer(false)">{{ request.deny }}</button>
        <button type="button" class="btn btn-sm bg-answer text-white hover:opacity-90 disabled:bg-surface-card disabled:text-muted" :disabled="!armed || !!answered" @click="answer(true)">
          {{ request.approve }}
        </button>
      </div>
      <p v-else class="mt-auto text-[13px] text-muted">Answer it on your iPhone.<template v-if="request.offerScreen"> To do it from here, set up Phone screen in Settings › AI tools.</template></p>
    </template>
  </main>
</template>
