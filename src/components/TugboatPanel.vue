<script setup lang="ts">
// Wi-Fi Drop: a QR code the iPhone's camera opens as a small page in Safari. Files and text go both
// ways over the home Wi-Fi while it's on. Leaving this page keeps it on only while a phone is
// connected or files are on offer (stores/tugboat leave).
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { Check, LoaderCircle, WifiOff, X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useTugboatStore } from "../stores/tugboat";
import { copyText } from "../lib/clipboard";
import {
  capitalised,
  clipLine,
  closeWarning,
  codeCaption,
  folderBlockMessage,
  formatSize,
  percent,
  showConnectHelp,
  skippedMessage,
} from "../lib/tugboat";
import NetworkAccess from "./NetworkAccess.vue";
import PhoneArt from "./PhoneArt.vue";
import SettingsGroup from "./SettingsGroup.vue";
import SettingsRow from "./SettingsRow.vue";

const tug = useTugStore();
const tugboat = useTugboatStore();
const s = computed(() => tugboat.status);

// Esc turns it off, unless something over the page (search, the notch, a dialog) took the key.
function onKey(e: KeyboardEvent) {
  if (e.key !== "Escape" || e.defaultPrevented || s.value.phase === "off") return;
  e.preventDefault();
  requestClose();
}
onMounted(() => window.addEventListener("keydown", onKey));
onUnmounted(() => window.removeEventListener("keydown", onKey));

// The "Can't connect?" help appears once the code has been up ~30 s with no phone.
const now = ref(Date.now());
let clock: number | undefined;
onMounted(() => (clock = window.setInterval(() => (now.value = Date.now()), 1000)));
onUnmounted(() => window.clearInterval(clock));
const help = computed(() => showConnectHelp(s.value, tugboat.shownAt, now.value));
// The phone as its page reported it ("iPhone", "Android phone"…); just "phone" until one connects.
const phoneName = computed(() => s.value.phone ?? "phone");
/** Once a phone is connected the code steps aside (it can be shown again). After a network
 * change the PC waits for a fresh scan, so the panel is back to "waiting" and shows the code. */
const showCode = ref(false);
watch(
  () => s.value.phase,
  (p) => {
    if (p !== "connected") showCode.value = false;
  },
);

// Closing while files are moving either way, or with offered files the phone hasn't saved yet,
// asks first; otherwise it just closes. The question goes away once nothing is pending.
const confirmClose = ref(false);
const pending = computed(() => closeWarning(s.value));
watch(pending, (w) => {
  if (!w) confirmClose.value = false;
});
function requestClose() {
  if (pending.value && !confirmClose.value) {
    confirmClose.value = true;
    return;
  }
  void tugboat.close();
}

const copiedLink = ref(false);
async function copyLink() {
  // Copied in Rust, kept out of Windows' clipboard history and sync: the link carries the secret.
  if (await tugboat.copyLink()) {
    copiedLink.value = true;
    window.setTimeout(() => (copiedLink.value = false), 1500);
  } else tug.notify("error", "Couldn't copy the link.");
}

const copiedText = ref<number | null>(null);
async function copyPhoneText(id: number, text: string) {
  if (await copyText(text)) copiedText.value = id;
  else tug.notify("error", "Couldn't copy that text.");
}

async function choose() {
  const msg = skippedMessage(await tugboat.pickFiles());
  if (msg) tug.notify("info", msg);
}

const draft = ref("");
async function sendText() {
  const text = draft.value.trim();
  if (!text) return;
  if (await tugboat.sendText(text)) draft.value = "";
  else tug.notify("error", "Couldn't send that text.");
}

const hasIncoming = computed(() => s.value.incoming.length > 0 || s.value.texts.length > 0);
// Windows Security (Controlled folder access) refused Pictures: say so, and where files go now.
const blockNote = computed(() => folderBlockMessage(s.value));

// The last clipboard sent with "Send clipboard" (here, Ctrl+K or the tray): only "on your iPhone"
// once the phone said it has it, with the time left while it waits.
const clipText = computed(() => clipLine(s.value.clip, s.value, now.value));
const clipWaiting = computed(() => s.value.clip?.state === "waiting");
</script>

<template>
  <div class="flex h-full min-h-0 flex-col bg-page">
    <header class="page-head max-w-[908px]!">
      <h1 class="page-title">Drop</h1>
      <p class="min-w-0 flex-1 truncate pb-1 text-[12px] text-muted max-two:invisible">Files and text between your phone and this PC, over your own Wi-Fi</p>
      <button v-if="s.phase !== 'off'" class="btn-secondary btn-sm" title="Turn Drop off (Esc)" @click="requestClose">Turn off</button>
    </header>

    <div v-if="confirmClose" class="mx-auto mb-3 flex w-[calc(100%-32px)] max-w-[860px] shrink-0 items-center two:w-[calc(100%-48px)] gap-3 rounded-xl bg-raised px-4 py-3 shadow-lift" role="alert">
      <p class="flex-1 text-[13px] text-ink">
        {{ pending === "unsaved" ? `Your ${phoneName} hasn't saved every file yet.` : "Files are still moving." }} Turn off anyway?
      </p>
      <button class="btn-secondary btn-sm" @click="confirmClose = false">Keep on</button>
      <button class="btn-primary btn-sm" @click="requestClose">Turn off</button>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto px-4 pb-6 two:px-6">
      <div class="mx-auto grid max-w-[860px] grid-cols-1 items-start gap-4 two:grid-cols-[minmax(0,1fr)_272px]">
        <div>
          <SettingsGroup :title="`To your ${phoneName}`">
            <div class="p-2">
              <div
                :class="[
                  'flex h-36 flex-col items-center justify-center gap-3 rounded-lg border border-dashed transition-colors',
                  tugboat.dragging ? 'border-primary-ink bg-primary/5' : 'border-surface-strong',
                ]"
              >
                <p class="text-[14px] text-ink">{{ tugboat.dragging ? "Let go to send" : "Drag files here" }}</p>
                <button class="btn-secondary btn-sm" :disabled="s.phase === 'off'" @click="choose">Choose files</button>
              </div>
            </div>
            <div v-for="o in s.outgoing" :key="o.id" class="flex min-h-11 items-center gap-3 px-4 py-2">
              <p class="min-w-0 flex-1 truncate text-[13px] text-ink">{{ o.name }}</p>
              <p class="flex shrink-0 items-center gap-1 text-[12px] text-muted">
                <template v-if="o.downloads > 0"><Check :size="13" class="text-success" /> Saved</template>
                <template v-else>{{ formatSize(o.size) }}</template>
              </p>
              <button class="btn-icon -mr-2" :aria-label="`Stop offering ${o.name}`" @click="tugboat.removeOffer(o.id)"><X :size="15" /></button>
            </div>
            <form class="flex items-center gap-2 p-2" @submit.prevent="sendText">
              <textarea
                v-model="draft"
                rows="1"
                class="input field-sizing-content h-auto max-h-32 min-h-9 resize-none py-[7px]"
                placeholder="Text or a link"
                :aria-label="`Text for your ${phoneName}`"
                :disabled="s.phase === 'off'"
                @keydown.ctrl.enter="sendText"
              />
              <button class="btn-primary shrink-0" :disabled="!draft.trim() || s.phase === 'off'">Send</button>
            </form>
            <SettingsRow label="This PC's clipboard" :description="clipText || (s.sentText ? `On your ${phoneName} now: “${s.sentText}”` : undefined)">
              <button class="btn-secondary btn-sm" :disabled="tugboat.clipSending" @click="tugboat.sendClipboard()">
                <LoaderCircle v-if="clipWaiting && s.phoneActive" :size="13" class="animate-spin" /> Send
              </button>
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup :title="`From your ${phoneName}`" :note="`Saved in ${s.folderBlock === 'fallback' ? 'Downloads' : 'Pictures'}.`">
            <p v-if="blockNote" class="px-4 py-3 text-[13px] text-ink" role="status">{{ blockNote }}</p>
            <p v-if="!hasIncoming" class="px-4 py-3 text-[13px] text-muted">Nothing yet.</p>
            <div v-for="(t, i) in s.texts" :key="t.id" class="flex min-h-11 items-center gap-3 px-4 py-2">
              <div class="min-w-0 flex-1">
                <p class="selectable line-clamp-4 text-[13px] break-words whitespace-pre-wrap text-ink">{{ t.text }}</p>
                <p v-if="i === 0 && copiedText === null" class="text-[12px] text-muted">On your clipboard</p>
              </div>
              <button class="btn-secondary btn-sm shrink-0" @click="copyPhoneText(t.id, t.text)">{{ copiedText === t.id ? "Copied" : "Copy" }}</button>
            </div>
            <div v-for="f in s.incoming" :key="f.id" class="flex min-h-11 items-center gap-3 px-4 py-2">
              <p class="min-w-0 flex-1 truncate text-[13px] text-ink">{{ f.name }}</p>
              <template v-if="!f.done">
                <span class="h-1 w-20 shrink-0 overflow-hidden rounded-full bg-surface-strong" aria-hidden="true">
                  <span class="block h-full origin-left bg-on transition-transform duration-300" :style="{ transform: `scaleX(${percent(f.received, f.size) / 100})` }" />
                </span>
                <span class="shrink-0 text-[12px] text-muted tabular-nums">{{ formatSize(f.received) }} of {{ formatSize(f.size) }}</span>
              </template>
              <template v-else>
                <span class="shrink-0 text-[12px] text-muted tabular-nums">{{ formatSize(f.size) }}</span>
                <button class="btn-secondary btn-sm shrink-0" @click="tugboat.openFolder(f.path)">Show</button>
              </template>
            </div>
            <SettingsRow label="Received files"><button class="btn-secondary btn-sm" @click="tugboat.openFolder()">Open folder</button></SettingsRow>
          </SettingsGroup>
        </div>

        <!-- The phone: its code to scan, or that it's here. -->
        <div>
        <SettingsGroup title="Your phone" :note="s.phase === 'off' ? undefined : 'Encrypted. Turns off after 10 quiet minutes, or when you close Pickup.'">
          <div class="flex flex-col items-center gap-4 p-4 text-center text-[13px]">
            <template v-if="s.phase === 'off'">
              <LoaderCircle v-if="tugboat.starting" :size="20" class="my-16 animate-spin text-muted" aria-label="Turning Drop on" />
              <!-- Windows has to let the phone in first. Pickup asks, and then Drop turns on by itself. -->
              <NetworkAccess v-else-if="tugboat.access" :access="tugboat.access" what="drop" class="w-full text-left" @allowed="tugboat.start()" />
              <template v-else>
                <PhoneArt :height="92" class="mt-4 text-ink" />
                <p>{{ tugboat.error ?? (s.ended === "idle" ? "Drop turned off after 10 quiet minutes." : "Drop is off.") }}</p>
                <button class="btn-primary btn-sm" @click="tugboat.start()">Turn on</button>
              </template>
            </template>
            <!-- Another network now, which Windows doesn't let the phone in on yet. A yes brings the code back. -->
            <NetworkAccess v-else-if="s.phase === 'noNetwork' && tugboat.access" :access="tugboat.access" what="drop" class="w-full text-left" @allowed="tugboat.start()" />
            <template v-else-if="s.phase === 'noNetwork'">
              <WifiOff :size="24" class="mt-8 text-muted" />
              <p class="mb-8">Connect this PC to the same Wi-Fi as your phone. The code shows up here by itself.</p>
            </template>
            <template v-else-if="s.phase === 'connected' && !showCode">
              <PhoneArt :height="120" :on="s.phoneActive" class="mt-4 text-brand" />
              <div>
                <p class="text-[14px] font-medium text-ink">{{ capitalised(phoneName) }} connected</p>
                <p v-if="!s.phoneActive" class="mt-0.5 text-muted">Open the Drop page on it to {{ clipWaiting ? "get your clipboard" : "send or save" }}.</p>
              </div>
              <button class="text-primary-ink underline-offset-2 hover:underline" @click="showCode = true">Show the code</button>
            </template>
            <template v-else-if="s.qr">
              <svg
                :viewBox="`-2 -2 ${s.qr.size + 4} ${s.qr.size + 4}`"
                class="block w-full rounded-lg bg-white"
                shape-rendering="crispEdges"
                role="img"
                aria-label="QR code to open Drop on your phone"
              >
                <path :d="s.qr.path" class="fill-bark" />
              </svg>
              <p class="text-[14px] text-ink">{{ codeCaption(s.clip, s.held) }}</p>
              <details class="w-full text-left text-[12px]" :open="help">
                <summary class="cursor-pointer text-muted select-none hover:text-ink">Doesn't open?</summary>
                <ul class="mt-2 list-disc space-y-1 pl-4">
                  <li>Use the same Wi-Fi on both. Guest Wi-Fi often blocks it.</li>
                  <li>Turn off a VPN or iCloud Private Relay on the phone.</li>
                </ul>
                <p class="mt-3">Or type this link:</p>
                <p class="selectable mt-1 font-mono break-all text-ink">{{ s.url }}</p>
                <button class="btn-secondary btn-sm mt-2" @click="copyLink">{{ copiedLink ? "Copied" : "Copy link" }}</button>
              </details>
            </template>
          </div>
        </SettingsGroup>
        </div>
      </div>
    </div>
  </div>
</template>
