<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { CircleAlert, Eye, EyeOff } from "lucide-vue-next";
import { useTugStore } from "./stores/tug";
import { useTugboatStore } from "./stores/tugboat";
import { useDevToolsStore } from "./stores/devtools";
import { usePcAudioStore } from "./stores/pcAudio";
import { useVoiceStore } from "./stores/voice";
import { useUpdateStore } from "./stores/update";
import { useRemindersStore } from "./stores/reminders";
import { useScheduledTextsStore } from "./stores/scheduledTexts";
import { useWelcomeBackStore } from "./stores/welcomeBack";
import ConnectPanel from "./components/ConnectPanel.vue";
import PhonePanel from "./components/PhonePanel.vue";
import Notch from "./components/Notch.vue";
import TopBar from "./components/TopBar.vue";
import TugboatPanel from "./components/TugboatPanel.vue";
import CallsPanel from "./components/CallsPanel.vue";
import CodesPanel from "./components/CodesPanel.vue";
import PhonePage from "./components/PhonePage.vue";
import FeedPanel from "./components/FeedPanel.vue";
import IncomingCall from "./components/IncomingCall.vue";
import CallCard from "./calls/CallCard.vue";
import { useCallsStore } from "./calls/calls";
import MessageThreads from "./components/MessageThreads.vue";
import NewConversation from "./components/NewConversation.vue";
import QuickText from "./components/QuickText.vue";
import SearchPalette from "./components/SearchPalette.vue";
import SettingsPage from "./components/SettingsPage.vue";
import WhatsNew from "./components/WhatsNew.vue";
import PhoneArt from "./components/PhoneArt.vue";
import PairingDialog from "./components/PairingDialog.vue";
import ToolConfirmCard from "./components/ToolConfirmCard.vue";
import UpdateConfirm from "./components/UpdateConfirm.vue";
import VoiceReadyCard from "./components/VoiceReadyCard.vue";
import { phoneTextMessage, skippedMessage } from "./lib/tugboat";
import { START_FAILED } from "./lib/startup";
import { api, errorMessage, on } from "./lib/ipc";
import { reportProblem, REPORT_OPENED, UNCLEAN_EXIT } from "./lib/report";
import { quickActionRunner, runQuickAction } from "./lib/quickActions";

const tug = useTugStore();
const tugboat = useTugboatStore();
const devtools = useDevToolsStore();
const pcAudio = usePcAudioStore();
const voice = useVoiceStore();
const update = useUpdateStore();
const reminders = useRemindersStore();
const scheduledTexts = useScheduledTextsStore();
const welcomeBack = useWelcomeBackStore();
const calls = useCallsStore();
void calls.start();
// Behind another window the one on the desktop has it, unless the settings keep that away.
const ringing = computed(() => (tug.ringing && !tug.windowFocused && tug.popupEligible(tug.ringing) ? null : tug.ringing));

// First run, nothing paired: setting up the iPhone has the window to itself. No panel, search or
// bell until there's a phone for them to be about.
const bare = computed(() => tug.showConnect && !tug.status.device && tug.view !== "settings" && !tugboat.open);

// "Get voice typing ready now?" (once ever, see stores/voice): only on the feed, once tug's state has
// loaded, never over setting up a phone, "What's new" or another dialog, so it never interrupts.
watch(
  () =>
    tug.statusKnown &&
    tug.view !== "settings" &&
    !tug.showConnect &&
    !tug.whatsNewOpen &&
    !tug.searchOpen &&
    !tug.pickerOpen &&
    !tug.quickTextOpen &&
    !tug.ringing &&
    !update.confirm.open &&
    voice.status?.readyPrompt === true,
  (due) => {
    if (due) voice.offerReadyCard();
  },
  { immediate: true },
);

// The toast keeps showing (and acting on) its last message while it fades out, so a
// click on Undo during the fade still works instead of hitting an emptied message.
const shown = ref(tug.flash);
watch(
  () => tug.flash,
  (f) => {
    if (f) shown.value = f;
  },
);

// Ctrl+K: search from anywhere. Ctrl+N: new message (not while typing in a field).
// Ctrl+Shift+C: copy the latest one-time code. Ctrl+,: settings.
function onShortcut(e: KeyboardEvent) {
  if (!(e.ctrlKey || e.metaKey) || e.altKey) return;
  const key = e.key.toLowerCase();
  if (e.shiftKey) {
    if (key !== "c") return;
    e.preventDefault();
    void tug.copyLatestCode();
    return;
  }
  // A ringing call has the keyboard (Enter answers, Esc declines) until it's dealt with.
  if (tug.ringing) return;
  const typing = e.target instanceof HTMLElement && e.target.closest("input, textarea, [contenteditable]") !== null;
  if (key === "k") {
    e.preventDefault();
    tug.pickerOpen = false;
    tug.searchOpen = true;
  } else if (key === ",") {
    e.preventDefault();
    tug.searchOpen = false;
    tug.pickerOpen = false;
    tug.openSettings();
  } else if (key === "n" && !typing) {
    e.preventDefault();
    tug.searchOpen = false;
    tug.view = "messages";
    tug.pickerOpen = true;
  }
}

// Taskbar quick actions (the jump list's Tasks): the same paths as Ctrl+K and the shortcuts. Rust
// has already brought the window forward; anything covering the window that would hide what was
// asked for is closed first (a ringing call stays on top until it's answered).
function newMessage() {
  tug.searchOpen = false;
  tug.view = "messages";
  tug.pickerOpen = true;
}
function settings() {
  tug.searchOpen = false;
  tug.pickerOpen = false;
  tug.openSettings();
}
const quickActions = quickActionRunner(api.takeQuickActions, (action) => {
  runQuickAction(action, {
    newMessage,
    tugboat: () => {
      tug.searchOpen = false;
      void tugboat.show();
    },
    copyCode: () => void tug.copyLatestCode(),
    settings,
    // The quick text shortcut (not a jump-list task, but queued the same way): Rust noted where to
    // give the keyboard back and brought tug forward.
    quickText: () => {
      tug.openQuickText();
    },
  });
});
let quickActionsOff: (() => void) | undefined;
let unmounted = false;

onMounted(async () => {
  window.addEventListener("keydown", onShortcut);
  // Tugboat: files dragged onto the window open Tugboat with them offered to the phone.
  void tugboat.init({
    onSkipped: (skipped) => {
      const msg = skippedMessage(skipped);
      if (msg) tug.notify("info", msg);
    },
    // Text from the phone replaces the clipboard without asking, so say so (only once it's true).
    onText: (ok) => {
      const m = phoneTextMessage(ok, tugboat.status.phone);
      tug.notify(m.kind, m.text);
    },
    // The shared clipboard's notes: sending, on the phone, not sent in time, or why it can't go.
    say: (kind, text) => tug.notify(kind, text),
  });
  // Developer tools: only listens for the confirmation card (a text an AI tool wants to send).
  void devtools.init();
  // Play iPhone audio on this PC: the Now Playing button and Settings › iPhone read this.
  void pcAudio.init();
  // Voice typing: Settings › General and Ctrl+K read this.
  void voice.init();
  try {
    await tug.init();
  } catch (e) {
    // init() recovers from failed reads by itself; this is only for something unexpected. The
    // details go to the console, the person gets words they can act on.
    console.error("Pickup init failed", e);
    tug.notify("error", START_FAILED);
  }
  // This version's last run didn't close normally (a crash, or the power went): offer a report,
  // once per version. Nothing is sent unless the person files it.
  void api
    .uncleanExit()
    .then((version) => {
      if (version) {
        tug.notify("info", UNCLEAN_EXIT, {
          label: "Report it",
          run: () =>
            void reportProblem(true).then(
              () => tug.notify("info", REPORT_OPENED),
              (e) => tug.notify("error", errorMessage(e)),
            ),
        });
      }
    })
    .catch(() => {
      /* nothing to offer */
    });
  // Remind me: reminders that came due while tug was closed come back now that history has loaded.
  void reminders.init();
  // Send later: texts that came due while tug was closed are sent (on time) or held (late) now.
  void scheduledTexts.init();
  // "Welcome back": the Feed's summary on coming back after a while away from the window (once
  // history has loaded, so there's something to sum up).
  welcomeBack.init();
  // Automatic updates: the Update button and Settings › About; after an update restart, this also
  // reopens the screen the person left (so it runs once tug's own state has loaded).
  void update.init();
  // Only now, with history and settings loaded (so Copy latest code can find the code): a task
  // clicked before tug was ready has been waiting in the backend and runs here, once.
  try {
    const off = await on("quick-action", () => void quickActions.drain());
    if (unmounted) off();
    else quickActionsOff = off;
  } catch {
    /* not running in tug */
  }
  void quickActions.drain();
});
onUnmounted(() => {
  unmounted = true;
  quickActionsOff?.();
  quickActionsOff = undefined;
  window.removeEventListener("keydown", onShortcut);
  tug.dispose();
  tugboat.dispose();
  devtools.dispose();
  pcAudio.dispose();
  voice.dispose();
  update.dispose();
  reminders.dispose();
  scheduledTexts.dispose();
  welcomeBack.dispose();
});
</script>

<template>
  <div class="flex h-full bg-rail">
    <PhonePanel v-if="!bare" class="w-16 shrink-0 wide:w-[252px]" />

    <div class="flex min-w-0 flex-1 flex-col">
    <TopBar :bare="bare" />
    <main :class="['flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden border-t border-hairline bg-canvas', !bare && 'rounded-tl-2xl border-l']">
      <TugboatPanel v-if="tugboat.open" />
      <SettingsPage v-else-if="tug.view === 'settings'" />
      <!-- No iPhone set up (first run, or after Start over): setting one up stands in for the screens. -->
      <ConnectPanel v-else-if="tug.showConnect" />
      <!-- While the screen is shared or presented, anything marked preview-private blurs. -->
      <div v-else :class="['flex min-h-0 flex-1 flex-col', tug.previewsHidden && 'previews-hidden']">
        <div v-if="tug.shareBanner" class="flex items-center gap-3 border-b border-hairline bg-surface-card px-4 py-2" role="status">
          <component :is="tug.previewsHidden ? EyeOff : Eye" :size="16" class="shrink-0 text-muted" />
          <p class="min-w-0 flex-1 text-[13px] font-medium text-ink">{{ tug.shareBanner }}</p>
          <button v-if="tug.previewsHidden" class="btn-secondary btn-sm shrink-0" @click="tug.showPreviewsAnyway()">Show anyway</button>
          <button v-else class="btn-secondary btn-sm shrink-0" @click="tug.hidePreviewsAgain()">Hide again</button>
        </div>
        <MessageThreads v-if="tug.view === 'messages'" />
        <CallsPanel v-else-if="tug.view === 'calls'" />
        <PhonePage v-else-if="tug.view === 'phone'" />
        <CodesPanel v-else-if="tug.view === 'codes'" />
        <FeedPanel v-else />
      </div>
    </main>
    </div>

    <!-- A ringing call takes the notch's place. -->
    <Notch v-if="!ringing && !calls.now.card" />

    <PairingDialog v-if="tug.pairingRequest" />
    <NewConversation v-if="tug.pickerOpen" />
    <SearchPalette v-if="tug.searchOpen" />
    <WhatsNew v-if="tug.whatsNewOpen" />
    <VoiceReadyCard v-if="voice.readyCardOpen && tug.view !== 'settings'" />
    <!-- Over the panels it was summoned over, from any app by its shortcut; a call or a confirmation card still comes up over it. -->
    <QuickText v-if="tug.quickTextOpen" />
    <!-- A text an AI tool (or `tug text`) wants to send: nothing goes without Send here. -->
    <ToolConfirmCard v-if="devtools.confirm" :key="devtools.confirm.id" :request="devtools.confirm" />
    <!-- "Restart tug to update?" from the Update button: nothing restarts without Restart now. -->
    <UpdateConfirm v-if="update.confirm.open" />
    <!-- Files dragged over tug: they'll go to the phone through Tugboat. The panel's own drop zone
         lights up instead while it's open. -->
    <div
      v-if="tugboat.dragging && !tugboat.open"
      class="pointer-events-none fixed inset-0 z-50 flex items-center justify-center bg-scrim p-4 two:p-8"
    >
      <div class="flex flex-col items-center gap-5 rounded-[20px] bg-raised px-8 py-10 text-center shadow-float two:px-14">
        <PhoneArt :height="120" on class="text-brand" />
        <p class="headline text-[20px]">Let go to send to your phone</p>
      </div>
    </div>
    <!-- A number clicked in the CRM: nobody is called without Call here. -->
    <CallCard v-if="calls.now.card && !ringing" :key="calls.now.card.number" :card="calls.now.card" />
    <!-- Last, so a ringing call sits over any other dialog. -->
    <IncomingCall v-if="ringing" :key="ringing.id" :call="ringing" />

    <Transition enter-from-class="opacity-0 translate-y-2" leave-to-class="opacity-0 translate-y-2" enter-active-class="transition" leave-active-class="transition">
      <div
        v-if="tug.flash"
        role="status"
        class="fixed bottom-6 left-1/2 z-50 flex max-w-[560px] -translate-x-1/2 max-two:w-max max-two:max-w-[calc(100vw-24px)] items-center gap-2.5 rounded-xl bg-note px-4 py-3 text-[13px] text-on-note shadow-float"
      >
        <CircleAlert v-if="shown?.kind === 'error'" :size="16" class="shrink-0" />
        <span class="selectable">{{ shown?.text }}</span>
        <button
          v-if="shown?.action"
          class="-my-1 ml-2 rounded-md px-2 py-1 font-semibold underline underline-offset-2 hover:bg-on-note/10"
          @click="shown.action.run()"
        >
          {{ shown.action.label }}
        </button>
      </div>
    </Transition>
  </div>
</template>
