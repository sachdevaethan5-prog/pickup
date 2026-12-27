<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch, type Component } from "vue";
import { getVersion } from "@tauri-apps/api/app";
import {
  Bell,
  Check,
  ChevronLeft,
  ChevronRight,
  CircleAlert,
  Info,
  KeyRound,
  Keyboard,
  MessageCircle,
  Mic,
  Minus,
  Moon,
  Phone,
  Plus,
  ShieldCheck,
  SquareTerminal,
  X,
} from "lucide-vue-next";
import { useBackupStore } from "../stores/backup";
import { importedLine } from "../lib/backupImport";
import BackupImport from "./BackupImport.vue";
import { api, errorMessage } from "../lib/ipc";
import type { AppName, NotchPart } from "../types/protocol";
import { reportProblem, REPORT_OPENED } from "../lib/report";
import { useTugStore, type SettingsSection } from "../stores/tug";
import { usePcAudioStore } from "../stores/pcAudio";
import { useUpdateStore } from "../stores/update";
import { usePickupsStore } from "../stores/pickups";
import { useVoiceStore } from "../stores/voice";
import { useDevToolsStore } from "../stores/devtools";
import { connectionLabel } from "../lib/connectionStatus";
import { connectionHealth, errorAge, type HealthLink, type LinkState } from "../lib/health";
import { stepZoom } from "../lib/zoom";
import { theme, THEMES } from "../lib/theme";
import { escClosesSettings } from "../lib/escape";
import { clockTime, formatAddress } from "../lib/format";
import { REPO } from "../lib/repo";
import { toggleQuietDay } from "../lib/popup";
import { contactRecipients, recipientOptions } from "../lib/recipients";
import { normalizeAddress } from "../lib/address";
import { CODE_HOTKEYS, hotkeyAlternatives, typeCodeShortcut } from "../lib/codeFill";
import { QUICK_TEXT_HOTKEYS, quickTextAlternatives, quickTextShortcut } from "../lib/quickText";
import { cleanReplies, DEFAULT_REPLIES, MAX_REPLIES, REPLY_MAX_CHARS } from "../lib/smartReplies";
import CallSettings from "../calls/CallSettings.vue";
import { callsValue } from "../calls/callSettings";
import { useCallSettingsStore } from "../calls/useCallSettings";
import AppAvatar from "./AppAvatar.vue";
import AuthenticatorSettings from "./AuthenticatorSettings.vue";
import ConnectPanel from "./ConnectPanel.vue";
import DeveloperSettings from "./DeveloperSettings.vue";
import HotkeyRow from "./HotkeyRow.vue";
import PhoneArt from "./PhoneArt.vue";
import PickupMark from "./PickupMark.vue";
import SettingsGroup from "./SettingsGroup.vue";
import SettingsLink from "./SettingsLink.vue";
import SettingsRow from "./SettingsRow.vue";
import SettingsSwitch from "./SettingsSwitch.vue";
import VoiceSettings from "./VoiceSettings.vue";
import UpdateSettings from "./UpdateSettings.vue";

const tug = useTugStore();
// Settings › iPhone › Audio: play the iPhone's sound through this PC (words from lib/pcAudio).
const pcAudio = usePcAudioStore();
const pcView = computed(() => pcAudio.view);
// Privacy › What goes online: update checks are listed only when this build makes them.
const update = useUpdateStore();
const pickups = usePickupsStore();
void pickups.load();
const voice = useVoiceStore();
const devtools = useDevToolsStore();
const calls = useCallSettingsStore();
void calls.load();
// A headset goes, a CRM opens, a call gets handed over: the page follows while you look at it.
let callsTimer: number | undefined;
onMounted(() => (callsTimer = window.setInterval(() => (at.value === "home" || at.value === "calls") && document.visibilityState === "visible" && void calls.load(), 5_000)));
onUnmounted(() => window.clearInterval(callsTimer));

// One list, like a phone's settings: a row here opens its page, and Back (or Esc) returns to it.
type Page = Exclude<SettingsSection, "home" | "iphone">;
const LINKS: Array<Array<{ id: Page; label: string; icon: Component }>> = [
  [
    { id: "notifications", label: "Notifications", icon: Bell },
    { id: "quiet", label: "Quiet time", icon: Moon },
    { id: "messages", label: "Messages", icon: MessageCircle },
    { id: "calls", label: "Calls", icon: Phone },
    { id: "codes", label: "Codes", icon: KeyRound },
  ],
  [
    { id: "voice", label: "Voice typing", icon: Mic },
    { id: "developer", label: "AI tools", icon: SquareTerminal },
    { id: "keys", label: "Keyboard shortcuts", icon: Keyboard },
  ],
  [
    { id: "privacy", label: "Privacy", icon: ShieldCheck },
    { id: "about", label: "About", icon: Info },
  ],
];
const at = computed(() => tug.settingsSection);
const page = computed(() => (at.value === "iphone" ? "iPhone" : LINKS.flat().find((l) => l.id === at.value)?.label));
const onOff = (on: boolean | undefined) => (on === undefined ? "" : on ? "On" : "Off");
const values = computed<Partial<Record<Page, string>>>(() => ({
  notifications: onOff(tug.settings.toasts),
  quiet: tug.settings.doNotDisturb ? "Do not disturb" : qh.value.enabled ? `${timeOfDay(qh.value.start)} to ${timeOfDay(qh.value.end)}` : "Off",
  calls: callsValue(calls.shown),
  voice: onOff(voice.enabled),
  developer: onOff(devtools.status?.enabled),
  about: version.value ?? "",
}));
function timeOfDay(hhmm: string): string {
  const [h, m] = hhmm.split(":").map(Number);
  return clockTime(new Date(2000, 0, 1, h, m));
}

// Going in starts at the top: on the Back button for someone using the keyboard (where its ring
// belongs), on the page's title for someone who clicked, so no ring shows up around Back. Coming
// back lands on the row that was opened.
const scroller = ref<HTMLElement | null>(null);
const back = ref<HTMLButtonElement | null>(null);
const heading = ref<HTMLElement | null>(null);
let byKeyboard = false;
const sawKey = () => (byKeyboard = true);
const sawPointer = () => (byKeyboard = false);
onMounted(() => {
  window.addEventListener("keydown", sawKey, true);
  window.addEventListener("pointerdown", sawPointer, true);
});
onUnmounted(() => {
  window.removeEventListener("keydown", sawKey, true);
  window.removeEventListener("pointerdown", sawPointer, true);
});
let homeScroll = 0;
watch(at, (_, was) => {
  if (was === "home") homeScroll = scroller.value?.scrollTop ?? 0;
});
watch(at, async (now, was) => {
  await nextTick();
  scroller.value?.scrollTo(0, now === "home" ? homeScroll : 0);
  if (now === "home") scroller.value?.querySelector<HTMLElement>(`[data-section="${was}"]`)?.focus({ preventScroll: true });
  else (byKeyboard ? back.value : heading.value)?.focus({ preventScroll: true });
});

// Esc goes back a page, then to where you were (unless a dialog or setup is up, or already used the Esc to close itself).
function onKey(e: KeyboardEvent) {
  if (escClosesSettings(e, tug.overlayOpen)) {
    e.preventDefault();
    if (at.value === "home") tug.closeSettings();
    else tug.settingsSection = "home";
  }
}
const version = ref<string | null>(null);
// A slow clock so the last-error "3m ago" stays roughly current while Settings is open.
const now = ref(Date.now());
let clock: number | undefined;
onMounted(async () => {
  window.addEventListener("keydown", onKey);
  clock = window.setInterval(() => (now.value = Date.now()), 30_000);
  version.value = await getVersion().catch(() => null);
});
onUnmounted(() => {
  window.removeEventListener("keydown", onKey);
  window.clearInterval(clock);
});

// ---- iPhone: Connection health ----
const health = computed<HealthLink[]>(() =>
  connectionHealth(tug.status, { contacts: tug.contacts.length, calls: tug.calls.length }, tug.switchContext),
);
const lastErrorAge = computed(() => errorAge(tug.status.lastErrorAt, now.value));
const STATE_LABEL: Record<LinkState, string> = {
  ok: "Connected",
  off: "Needs a look",
  error: "Problem",
  waiting: "Waiting",
  unavailable: "Not available",
};
// Texts go over a second pairing, which can be missing, or stop working on Windows' side.
const textsProblem = computed(() => {
  const p = tug.status.textsPairing;
  return tug.status.device && (p === "missing" || p === "broken") ? p : null;
});
const shareNow = computed(() => (!tug.shareBanner ? "" : tug.previewsHidden ? " Hiding them now." : " Showing them for this share, as you chose."));

const diagnostics = ref<"idle" | "copying" | "done">("idle");
async function copyDiagnostics() {
  diagnostics.value = "copying";
  try {
    await api.copyDiagnostics();
    diagnostics.value = "done";
    tug.notify("info", "Diagnostics copied. Paste them into your support message.");
    window.setTimeout(() => (diagnostics.value = "idle"), 2500);
  } catch (e) {
    diagnostics.value = "idle";
    tug.notify("error", errorMessage(e));
  }
}
async function report() {
  try {
    await reportProblem(false);
    tug.notify("info", REPORT_OPENED);
  } catch (e) {
    tug.notify("error", errorMessage(e));
  }
}
async function openLogs() {
  try {
    await api.openLogsFolder();
  } catch (e) {
    tug.notify("error", errorMessage(e));
  }
}

// ---- About ----
const TUG = "https://github.com/Davenee12/tug";
async function openLink(url: string) {
  try {
    await api.openUrl(url);
  } catch (e) {
    tug.notify("error", errorMessage(e));
  }
}

// ---- General ----
const toasts = computed({ get: () => tug.settings.toasts, set: (v) => void tug.setSetting("toasts", v) });
const notificationsOnly = computed({
  get: () => tug.settings.notificationsOnly,
  set: (v) => void tug.setSetting("notificationsOnly", v),
});
const lowBattery = computed({ get: () => tug.settings.lowBattery, set: (v) => void tug.setSetting("lowBattery", v) });
const popupSound = computed({ get: () => tug.settings.popupSound, set: (v) => void tug.setSetting("popupSound", v) });
const PLACES = [{ id: "middle", label: "Middle" }, { id: "right", label: "Right" }] as const;
const alwaysOnNotch = computed({ get: () => tug.settings.alwaysOnNotch, set: (v) => void tug.setSetting("alwaysOnNotch", v) });
/** The phone's lines, as Pickup names them by itself. */
const phoneLines = ref<(string | null)[]>([]);
watch(
  at,
  async (now) => {
    if (now === "notifications") phoneLines.value = await api.phoneLines().catch(() => []);
  },
  { immediate: true },
);
// Also while the phone is away, when there's a name in it.
const showLineNames = computed(() => (alwaysOnNotch.value && phoneLines.value.length > 1) || tug.settings.lineNames.some(Boolean));
function setLineName(i: number, e: Event) {
  const names = [...tug.settings.lineNames];
  names[i] = (e.target as HTMLInputElement).value.trim();
  void tug.setSetting("lineNames", names);
}
/** What the notch can show, in the order it's drawn, so the chips read like the bar. They fit one line. `notchHides` holds what's off. */
const NOTCH_PARTS: Array<{ id: NotchPart; label: string; says: string }> = [
  { id: "name", label: "Name", says: "Your iPhone's name" },
  { id: "focus", label: "Focus", says: "A moon while a Focus is on" },
  { id: "signal", label: "Signal", says: "The bars of your lines" },
  { id: "wifi", label: "Wi-Fi", says: "Wi-Fi, while your iPhone is on this PC's network" },
  { id: "battery", label: "Battery", says: "Your iPhone's battery" },
  { id: "texts", label: "Texts", says: "How many texts wait to be read" },
  { id: "calls", label: "Missed calls", says: "How many calls you missed" },
  { id: "words", label: "Status words", says: "A short word for 2 seconds when something changes, like Connected or Charging" },
];
const notchShows = (part: NotchPart) => !tug.settings.notchHides.includes(part);
function toggleNotchPart(part: NotchPart) {
  const hides = tug.settings.notchHides.filter((p) => p !== part);
  void tug.setSetting("notchHides", notchShows(part) ? [...hides, part] : hides);
}
/** Said only when what's left on comes and goes, so a bare top edge is no surprise. */
const notchNote = computed(() => {
  if (!alwaysOnNotch.value) return undefined;
  const on = NOTCH_PARTS.filter((p) => notchShows(p.id)).map((p) => p.id);
  if (on.length === 0) return "Everything is off, so the notch shows only when your iPhone isn't connected.";
  if (on.some((p) => p === "name" || p === "signal" || p === "battery")) return undefined;
  return "What's left on isn't always there, so the notch comes and goes with it.";
});
const desktopPlace = computed({ get: () => tug.settings.desktopPlace, set: (v) => void tug.setSetting("desktopPlace", v) });
const dnd = computed({ get: () => tug.settings.doNotDisturb, set: (v) => void tug.setSetting("doNotDisturb", v) });
const closeToTray = computed({ get: () => tug.settings.closeToTray, set: (v) => void tug.setSetting("closeToTray", v) });
const startWithWindows = computed({ get: () => tug.autostartEnabled, set: (v) => void tug.setAutostart(v) });
const appIcons = computed({ get: () => tug.settings.appIcons, set: (v) => void tug.setSetting("appIcons", v) });
const albumArt = computed({ get: () => tug.settings.albumArt, set: (v) => void tug.setSetting("albumArt", v) });
const filterUnknown = computed({ get: () => tug.settings.filterUnknown, set: (v) => void tug.setSetting("filterUnknown", v) });
const hidePreviews = computed({
  get: () => tug.settings.hidePreviewsWhileSharing,
  set: (v) => void tug.setSetting("hidePreviewsWhileSharing", v),
});
const advertise = computed({ get: () => tug.advertiseEnabled, set: (v) => void tug.setAdvertising(v) });
const zoomPct = computed(() => `${Math.round(tug.zoom * 100)}%`);

// ---- Notifications ----
// Quiet hours: one schedule, held like Do not disturb (see lib/popup). Empty day list = every day.
const qh = computed(() => tug.settings.quietHours);
const setQuiet = (patch: Partial<typeof tug.settings.quietHours>) => void tug.setSetting("quietHours", { ...tug.settings.quietHours, ...patch });
const quietEnabled = computed({ get: () => qh.value.enabled, set: (v) => setQuiet({ enabled: v }) });
// Plain objects and script-side handlers keep the template free of destructuring and
// TypeScript casts, which CodeQL's Vue extractor can't parse (it skipped this whole file).
const DAYS: Array<{ letter: string; d: number; name: string }> = [
  { letter: "S", d: 0, name: "Sunday" },
  { letter: "M", d: 1, name: "Monday" },
  { letter: "T", d: 2, name: "Tuesday" },
  { letter: "W", d: 3, name: "Wednesday" },
  { letter: "T", d: 4, name: "Thursday" },
  { letter: "F", d: 5, name: "Friday" },
  { letter: "S", d: 6, name: "Saturday" },
];
function onQuietTime(which: "start" | "end", e: Event) {
  const box = e.target as HTMLInputElement;
  // A time that was emptied goes back: quiet hours with no time would never be quiet.
  if (box.value) setQuiet({ [which]: box.value });
  else box.value = qh.value[which];
}
const dayOn = (d: number) => qh.value.days.length === 0 || qh.value.days.includes(d);
const toggleDay = (d: number) => setQuiet(toggleQuietDay(qh.value.days, d));
const muteCalls = computed({ get: () => tug.settings.muteCalls, set: (v) => void tug.setSetting("muteCalls", v) });

// Focus mode: hold pop-ups while focused, then one summary (lib/focusMode). One stored value; the
// backend watches only while it's on.
const focus = computed(() => tug.settings.focus);
const setFocus = (patch: Partial<typeof tug.settings.focus>) => void tug.setSetting("focus", { ...tug.settings.focus, ...patch });
const focusEnabled = computed({ get: () => focus.value.enabled, set: (v) => setFocus({ enabled: v }) });
const focusFullScreen = computed({ get: () => focus.value.fullScreen, set: (v) => setFocus({ fullScreen: v }) });
const focusMeetings = computed({ get: () => focus.value.meetings, set: (v) => setFocus({ meetings: v }) });
const focusCoding = computed({ get: () => focus.value.coding, set: (v) => setFocus({ coding: v }) });
// Suggested replies: on/off, and the list for texts no rule matches (lib/smartReplies). Three
// boxes; an edit is cleaned (trimmed, no repeats) and saved when the box loses focus.
const emojiShortcuts = computed({
  get: () => tug.settings.emojiShortcuts,
  set: (v) => void tug.setSetting("emojiShortcuts", v),
});
const smartReplies = computed({ get: () => tug.settings.smartReplies, set: (v) => void tug.setSetting("smartReplies", v) });
const replySlots = computed(() => Array.from({ length: MAX_REPLIES }, (_, i) => tug.settings.smartReplyDefaults[i] ?? ""));
function onReplyDefault(i: number, e: Event) {
  const box = e.target as HTMLInputElement;
  const next = [...replySlots.value];
  next[i] = box.value;
  void tug.setSetting("smartReplyDefaults", cleanReplies(next));
  // Show what was kept: a repeat or a blank leaves the box as saved, not as typed.
  box.value = replySlots.value[i];
}
const repliesChanged = computed(() => tug.settings.smartReplyDefaults.join("\n") !== DEFAULT_REPLIES.join("\n"));
const resetReplyDefaults = () => void tug.setSetting("smartReplyDefaults", [...DEFAULT_REPLIES]);

/** A few of your own texts, one a line: suggestions sound like them (lib/smartReplies). */
const replyExamples = (e: Event) => void tug.setSetting("replyExamples", (e.target as HTMLTextAreaElement).value);

// Code fill: copy new codes automatically, and a shortcut that types the latest one (lib/codeFill).
const autoCopyCodes = computed({ get: () => tug.settings.autoCopyCodes, set: (v) => void tug.setSetting("autoCopyCodes", v) });
const typeCodeHotkey = computed({
  get: () => tug.settings.typeCodeHotkey,
  set: (v) => void tug.setCodeHotkey(v, tug.settings.typeCodeKeys),
});
const typeCodeKeys = computed({
  get: () => tug.settings.typeCodeKeys,
  set: (v) => void tug.setCodeHotkey(true, v),
});
/** The chosen shortcut is on but another app registered it first. */
const hotkeyInUse = computed(() => tug.settings.typeCodeHotkey && tug.codeHotkey.state === "inUse");

// Quick text: a shortcut that opens a small composer from any app (lib/quickText). Off by default,
// since while it's on those keys do this in every app.
const quickTextHotkey = computed({
  get: () => tug.settings.quickTextHotkey,
  set: (v) => void tug.setQuickTextHotkey(v, tug.settings.quickTextKeys),
});
const quickTextKeys = computed({
  get: () => tug.settings.quickTextKeys,
  set: (v) => void tug.setQuickTextHotkey(true, v),
});
const quickTextInUse = computed(() => tug.settings.quickTextHotkey && tug.quickTextHotkey.state === "inUse");

// Apps that come through besides messages, calls and sign-ins: every app the phone has named, the
// ones switched on first (as they were when the list loaded, so a switch doesn't move its row).
const optionalApps = ref<AppName[]>([]);
const appQuery = ref("");
const isAllowed = (appId: string) => tug.settings.allowedApps.includes(appId);
async function loadOptionalApps() {
  const apps = await api.optionalApps().catch(() => []);
  optionalApps.value = [...apps.filter((a) => isAllowed(a.appId)), ...apps.filter((a) => !isAllowed(a.appId))];
}
void loadOptionalApps();
const matchingApps = computed(() => {
  const q = appQuery.value.trim().toLowerCase();
  return optionalApps.value.filter((a) => a.appName.toLowerCase().includes(q));
});

// Always let through (VIPs): a contact by name or number, or a number nobody has.
const vipQuery = ref("");
const vipMatches = computed(() => {
  if (!vipQuery.value.trim()) return [];
  const have = new Set(tug.settings.vips);
  return recipientOptions(vipQuery.value, [], contactRecipients(tug.contacts))
    .filter((c) => !have.has(normalizeAddress(c.address)))
    .slice(0, 6);
});
const vipList = computed(() =>
  tug.settings.vips.map((address) => {
    const c = tug.contacts.find((c) => normalizeAddress(c.address) === address);
    return { address, name: c?.name ?? formatAddress(address) };
  }),
);
function addVip(c?: { address: string }) {
  if (!c) return;
  tug.addVip(c.address);
  vipQuery.value = "";
}

const APP_SHORTCUTS: Array<{ what: string; keys: string[] }> = [
  { what: "Search, or type an action", keys: ["Ctrl", "K"] },
  { what: "New message", keys: ["Ctrl", "N"] },
  { what: "Copy the latest code", keys: ["Ctrl", "Shift", "C"] },
  { what: "Settings", keys: ["Ctrl", ","] },
  { what: "Zoom in, out, reset", keys: ["Ctrl", "+", "-", "0"] },
];
// Plus the type-the-code and quick text shortcuts, as registered right now (they're configurable,
// and can be off).
const SHORTCUTS = computed(() => {
  const global = [typeCodeShortcut(tug.codeHotkey), quickTextShortcut(tug.quickTextHotkey)];
  return [...APP_SHORTCUTS, ...global.filter((s) => s !== null)];
});


// ---- Messages: Bring in your full history (an iPhone backup) ----
const backup = useBackupStore();
const importedNow = computed(() => importedLine(backup.imported));
const confirmRemove = ref(false);
let removeTimer: number | undefined;
async function removeImported() {
  if (!confirmRemove.value) {
    confirmRemove.value = true;
    window.clearTimeout(removeTimer);
    removeTimer = window.setTimeout(() => (confirmRemove.value = false), 4000);
    return;
  }
  confirmRemove.value = false;
  await backup.removeImported();
}
onMounted(() => void backup.refreshImported());

// ---- Data ----
const confirmClear = ref(false);
let clearTimer: number | undefined;
async function clearHistory() {
  if (!confirmClear.value) {
    confirmClear.value = true;
    window.clearTimeout(clearTimer);
    clearTimer = window.setTimeout(() => (confirmClear.value = false), 4000);
    return;
  }
  confirmClear.value = false;
  // Empties the lists and says "History cleared" only if it worked; a failure says why.
  // History brought in from an iPhone backup goes with it.
  if (await tug.clearHistory()) backup.historyCleared();
}

</script>

<template>
  <div class="flex h-full min-h-0 flex-col bg-page">
    <header class="page-head max-w-[600px]! items-center! gap-1!">
      <button v-if="page" ref="back" class="btn-icon -ml-2 size-8" aria-label="Back to Settings" title="Back (Esc)" @click="tug.settingsSection = 'home'">
        <ChevronLeft :size="20" />
      </button>
      <h1 ref="heading" tabindex="-1" class="page-title flex-1 outline-none">{{ page ?? "Settings" }}</h1>
    </header>

    <div ref="scroller" class="min-h-0 flex-1 overflow-y-auto">
      <div class="page-col max-w-[600px]! pt-1 pb-10">
        <!-- The list -->
        <template v-if="at === 'home'">
          <SettingsGroup>
            <button data-section="iphone" class="flex w-full items-center gap-4 rounded-xl px-4 py-3 text-left transition-colors hover:bg-surface-card" @click="tug.settingsSection = 'iphone'">
              <PhoneArt class="text-ink" :height="48" :on="tug.status.connection === 'connected'" />
              <span class="min-w-0 flex-1">
                <span class="block truncate text-[14px] font-medium text-ink">{{ tug.status.device?.name ?? "Set up your iPhone" }}</span>
                <span class="block truncate text-[12px] text-muted">{{ connectionLabel(tug.status) }}</span>
              </span>
              <ChevronRight :size="15" class="-mr-1 shrink-0 text-muted" />
            </button>
          </SettingsGroup>

          <SettingsGroup>
            <SettingsRow label="Appearance">
              <div class="flex rounded-lg bg-surface-card p-0.5" role="group" aria-label="Appearance">
                <button
                  v-for="t in THEMES"
                  :key="t.id"
                  :class="['h-7 rounded-md px-3 text-[13px] transition-colors', theme === t.id ? 'bg-canvas text-ink shadow-sm' : 'text-muted hover:text-ink']"
                  :aria-pressed="theme === t.id"
                  @click="theme = t.id"
                >
                  {{ t.label }}
                </button>
              </div>
            </SettingsRow>
            <SettingsRow label="Zoom">
              <div class="flex items-center">
                <button class="btn-icon" aria-label="Zoom out" title="Zoom out (Ctrl -)" @click="tug.setZoom(stepZoom(tug.zoom, -1))"><Minus :size="15" /></button>
                <button class="h-7 w-14 rounded-md text-center text-[13px] text-ink tabular-nums hover:bg-surface-card" title="Reset (Ctrl 0)" @click="tug.setZoom(1)">
                  {{ zoomPct }}
                </button>
                <button class="btn-icon" aria-label="Zoom in" title="Zoom in (Ctrl +)" @click="tug.setZoom(stepZoom(tug.zoom, 1))"><Plus :size="15" /></button>
              </div>
            </SettingsRow>
            <SettingsRow label="Start with Windows"><SettingsSwitch v-model="startWithWindows" label="Start with Windows" /></SettingsRow>
            <SettingsRow label="Keep running when closed"><SettingsSwitch v-model="closeToTray" label="Keep running when closed" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup v-for="(group, g) in LINKS" :key="g">
            <SettingsLink v-for="l in group" :key="l.id" :data-section="l.id" :label="l.label" :icon="l.icon" :value="values[l.id]" @click="tug.settingsSection = l.id" />
          </SettingsGroup>
        </template>

        <!-- iPhone -->
        <template v-else-if="at === 'iphone'">
          <div v-if="textsProblem" class="mb-6 flex flex-col items-start gap-3 rounded-xl bg-raised px-4 py-3 text-[13px]">
            <p class="text-body">
              <strong class="font-medium text-ink">{{ textsProblem === "broken" ? "Texts stopped connecting." : "Texts need a second pairing." }}</strong>
              <template v-if="textsProblem === 'broken'">
                In Bluetooth settings, remove {{ tug.status.textsDevice ?? "your iPhone" }}, then add it again.
              </template>
              <template v-else>Open Bluetooth on your iPhone, then add it here with Add device › Bluetooth.</template>
            </p>
            <button class="btn-secondary btn-sm" @click="tug.openWindowsSettings('bluetooth')">Open Bluetooth settings</button>
          </div>

          <ConnectPanel context="settings" />

          <SettingsGroup title="What's connected">
            <div v-for="l in health" :key="l.key" class="flex min-h-11 items-center gap-3 px-4 py-2">
              <div class="min-w-0 flex-1">
                <p class="text-[13px] text-ink">{{ l.label }}</p>
                <p v-if="l.state !== 'ok'" class="text-[12px] leading-snug text-muted">{{ l.detail }}</p>
              </div>
              <span class="flex shrink-0 items-center gap-1.5 text-[12px] text-muted">
                <Check v-if="l.state === 'ok'" :size="15" class="text-success" />
                <CircleAlert v-else-if="l.state === 'error' || l.state === 'off'" :size="15" :class="l.state === 'error' ? 'text-error' : 'text-warning'" />
                <span :class="l.state === 'ok' && 'sr-only'">{{ STATE_LABEL[l.state] }}</span>
              </span>
            </div>
            <div v-if="tug.status.lastError" class="px-4 py-2.5 text-[12px] text-muted">
              <p class="selectable text-ink">{{ tug.status.lastError }}</p>
              <p v-if="lastErrorAge">Last error {{ lastErrorAge }}</p>
            </div>
          </SettingsGroup>

          <SettingsGroup note="When this is off, your iPhone can't find or reconnect to this PC.">
            <SettingsRow label="Visible to iPhone"><SettingsSwitch v-model="advertise" label="Visible to iPhone" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup note="For a second PC. Your texts, contacts and recent calls stay on the other one, and this PC never asks your iPhone for them.">
            <SettingsRow label="Notifications and codes only">
              <SettingsSwitch v-model="notificationsOnly" label="Notifications and codes only" />
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup v-if="pcAudio.status" title="Sound">
            <SettingsRow label="Play iPhone audio on this PC" :description="pcView.line">
              <button v-if="pcAudio.status.supported" class="btn-secondary btn-sm" :disabled="!pcView.action" :aria-label="pcView.title" @click="pcAudio.press()">
                {{ pcView.label }}
              </button>
            </SettingsRow>
            <SettingsRow v-if="pcAudio.status.supported" label="Start when my iPhone connects">
              <SettingsSwitch
                :model-value="pcAudio.status.auto"
                label="Play iPhone audio here when my iPhone connects"
                :disabled="!tug.status.device"
                @update:model-value="pcAudio.setAuto"
              />
            </SettingsRow>
          </SettingsGroup>
        </template>

        <!-- Notifications -->
        <template v-else-if="at === 'notifications'">
          <SettingsGroup>
            <SettingsRow label="Show on your desktop" description="Texts, calls and codes drop in at the top of your screen while you work in other apps, also when Pickup is in the tray.">
              <SettingsSwitch v-model="toasts" label="Show on your desktop" />
            </SettingsRow>
            <SettingsRow label="Sound"><SettingsSwitch v-model="popupSound" label="Pop-up sound" :disabled="!toasts" /></SettingsRow>
            <SettingsRow label="Low iPhone battery" description="At 20% and 10%"><SettingsSwitch v-model="lowBattery" label="Low iPhone battery" :disabled="!toasts" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup :note="notchNote">
            <SettingsRow
              label="Always-on notch"
              :description="
                alwaysOnNotch
                  ? 'A slim bar at the top of your screen. Clicks go through it.'
                  : 'A slim bar at the top of your screen with your iPhone\'s name, signal, Wi-Fi, battery and Focus, and what waits for you. Clicks go through it.'
              "
            >
              <SettingsSwitch v-model="alwaysOnNotch" label="Always-on notch" />
            </SettingsRow>
            <SettingsRow
              v-if="alwaysOnNotch"
              label="What it shows"
              description="What's off stays in the card that opens when your mouse rests on the notch. Pop-ups for texts and calls still come."
            >
              <template #below>
                <div class="mt-1.5 flex gap-1 pb-1" role="group" aria-label="What the notch shows">
                  <button
                    v-for="p in NOTCH_PARTS"
                    :key="p.id"
                    type="button"
                    :class="['h-7 shrink-0 rounded-md px-2 text-[12px] font-medium transition-colors', notchShows(p.id) ? 'bg-ink text-canvas' : 'bg-surface-card text-muted hover:bg-surface-strong']"
                    :aria-pressed="notchShows(p.id)"
                    :title="p.says"
                    @click="toggleNotchPart(p.id)"
                  >
                    {{ p.label }}
                  </button>
                </div>
              </template>
            </SettingsRow>
            <SettingsRow
              v-if="showLineNames"
              label="Names of your lines"
              description="Some SIMs don't carry their brand's name, so you can type it here. Leave one empty and Pickup uses what it found."
            >
              <template #below>
                <div class="mt-1.5 flex items-center gap-2 pb-1">
                  <input
                    v-for="i in 2"
                    :key="i"
                    type="text"
                    class="input min-w-0 max-w-56 flex-1"
                    maxlength="20"
                    :value="tug.settings.lineNames[i - 1]"
                    :placeholder="phoneLines[i - 1] ?? `Line ${i}`"
                    :aria-label="`Name of line ${i}`"
                    @change="setLineName(i - 1, $event)"
                  />
                </div>
              </template>
            </SettingsRow>
            <SettingsRow label="Place" description="Where the notch and the pop-ups hang from the top edge.">
              <div class="inline-flex rounded-lg bg-surface-card p-0.5" role="group" aria-label="Place">
                <button
                  v-for="p in PLACES"
                  :key="p.id"
                  :class="['h-7 rounded-md px-3 text-[13px] transition-colors', desktopPlace === p.id ? 'bg-canvas text-ink shadow-sm' : 'text-muted hover:text-ink']"
                  :aria-pressed="desktopPlace === p.id"
                  :disabled="!toasts && !alwaysOnNotch"
                  @click="desktopPlace = p.id"
                >
                  {{ p.label }}
                </button>
              </div>
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup :note="`Pop-ups say only which app, and names and texts blur.${shareNow}`">
            <SettingsRow label="Hide previews while I share my screen"><SettingsSwitch v-model="hidePreviews" label="Hide previews while I share my screen" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup title="Apps that come through" note="Messages, calls and sign-ins always do. Everything else stays on your iPhone.">
            <p v-if="optionalApps.length === 0" class="px-4 py-3 text-[13px] text-muted">Apps show up here once they notify you.</p>
            <template v-else>
              <div v-if="optionalApps.length > 8" class="p-2"><input v-model="appQuery" type="search" placeholder="Find an app" class="input" aria-label="Find an app" /></div>
              <p v-if="matchingApps.length === 0" class="px-4 py-3 text-[13px] text-muted">No app by that name has notified you yet.</p>
              <ul v-else class="divide-y divide-hairline">
                <li v-for="app in matchingApps" :key="app.appId" class="flex h-11 items-center gap-3 px-4">
                  <AppAvatar :app-id="app.appId" :label="app.appName" size="sm" />
                  <span class="min-w-0 flex-1 truncate text-[13px] text-ink">{{ app.appName }}</span>
                  <SettingsSwitch :model-value="isAllowed(app.appId)" :label="`Notifications from ${app.appName}`" @update:model-value="tug.toggleAllowed(app.appId)" />
                </li>
              </ul>
            </template>
          </SettingsGroup>
        </template>

        <!-- Quiet time -->
        <template v-else-if="at === 'quiet'">
          <SettingsGroup note="Everything still arrives in Pickup. Only the pop-ups wait.">
            <SettingsRow label="Do not disturb"><SettingsSwitch v-model="dnd" label="Do not disturb" :disabled="!toasts" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup>
            <SettingsRow label="Quiet hours"><SettingsSwitch v-model="quietEnabled" label="Quiet hours" :disabled="!toasts" /></SettingsRow>
            <template v-if="qh.enabled">
              <SettingsRow label="From and to">
                <div class="flex items-center gap-2">
                  <input type="time" :value="qh.start" class="select" aria-label="Quiet hours start" @change="onQuietTime('start', $event)" />
                  <input type="time" :value="qh.end" class="select" aria-label="Quiet hours end" @change="onQuietTime('end', $event)" />
                </div>
              </SettingsRow>
              <SettingsRow label="Days">
                <div class="flex gap-1">
                  <button
                    v-for="day in DAYS"
                    :key="day.d"
                    type="button"
                    :class="['size-7 rounded-md text-[12px] font-medium transition-colors', dayOn(day.d) ? 'bg-ink text-canvas' : 'bg-surface-card text-muted hover:bg-surface-strong']"
                    :aria-pressed="dayOn(day.d)"
                    :aria-label="day.name"
                    :title="day.name"
                    @click="toggleDay(day.d)"
                  >
                    {{ day.letter }}
                  </button>
                </div>
              </SettingsRow>
            </template>
          </SettingsGroup>

          <SettingsGroup :note="tug.focusStatus || 'Pop-ups wait while you\'re busy, then come as one. Calls and codes still get through.'">
            <SettingsRow label="Focus mode"><SettingsSwitch v-model="focusEnabled" label="Focus mode" :disabled="!toasts" /></SettingsRow>
            <template v-if="focus.enabled">
              <SettingsRow label="When something is full screen"><SettingsSwitch v-model="focusFullScreen" label="Focus when something is full screen" :disabled="!toasts" /></SettingsRow>
              <SettingsRow label="In meetings" description="An app is using your microphone or camera"><SettingsSwitch v-model="focusMeetings" label="Focus in meetings" :disabled="!toasts" /></SettingsRow>
              <SettingsRow label="While coding" description="An editor or terminal is in front"><SettingsSwitch v-model="focusCoding" label="Focus while coding" :disabled="!toasts" /></SettingsRow>
            </template>
          </SettingsGroup>

          <SettingsGroup note="When this is off, calls ring through all of the above.">
            <SettingsRow label="Mute calls"><SettingsSwitch v-model="muteCalls" label="Mute calls" :disabled="!toasts" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup title="Always let through" :note="tug.contacts.length ? 'Their texts and calls always pop up.' : 'Your contacts load once your iPhone is connected and sharing them.'">
            <div v-for="v in vipList" :key="v.address" class="flex h-11 items-center gap-3 pr-3 pl-4">
              <AppAvatar app-id="com.apple.MobileSMS" :label="v.name" :photo-key="v.address" person size="sm" />
              <span class="min-w-0 flex-1 truncate text-[13px] text-ink">{{ v.name }}</span>
              <button class="btn-icon" :aria-label="`Remove ${v.name}`" title="Remove" @click="tug.removeVip(v.address)"><X :size="15" /></button>
            </div>
            <div class="p-2">
              <input v-model="vipQuery" type="text" placeholder="Add someone by name or number" class="input" aria-label="Add someone to always let through" @keydown.enter="addVip(vipMatches[0])" />
              <ul v-if="vipMatches.length" class="mt-1">
                <li v-for="c in vipMatches" :key="c.address">
                  <button class="flex h-10 w-full items-center gap-3 rounded-lg px-2 text-left text-[13px] text-ink hover:bg-surface-card" @click="addVip(c)">
                    <AppAvatar app-id="com.apple.MobileSMS" :label="c.name" :photo-key="c.address" person size="sm" />
                    <span class="min-w-0 flex-1 truncate">{{ c.name }}</span>
                    <span class="shrink-0 text-[12px] text-muted tabular-nums">{{ formatAddress(c.address) }}</span>
                  </button>
                </li>
              </ul>
            </div>
          </SettingsGroup>
        </template>

        <!-- Messages -->
        <template v-else-if="at === 'messages'">
          <SettingsGroup note="Texts from strangers wait in their own list, without a pop-up. Ones with a code still pop up.">
            <SettingsRow label="Filter unknown senders"><SettingsSwitch v-model="filterUnknown" label="Filter unknown senders" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup note="Picked on this PC. Nothing is sent until you press one.">
            <SettingsRow label="Suggested replies"><SettingsSwitch v-model="smartReplies" label="Suggested replies" /></SettingsRow>
            <SettingsRow
              v-if="smartReplies"
              label="How you text"
              description="A few texts the way you'd send them, one per line. Suggested replies will sound like them."
            >
              <template #below>
                <textarea
                  rows="3"
                  class="input mt-1.5 mb-1 block h-auto w-full resize-none py-1.5 leading-5"
                  :value="tug.settings.replyExamples"
                  :placeholder="'otw\nill be there in 5 minutes\nrunning late'"
                  aria-label="Texts the way you'd send them"
                  @change="replyExamples"
                />
              </template>
            </SettingsRow>
            <SettingsRow v-if="smartReplies" label="When nothing else fits">
              <template #below>
                <div class="mt-1.5 flex items-center gap-2 pb-1">
                  <input
                    v-for="(r, i) in replySlots"
                    :key="i"
                    type="text"
                    class="input min-w-0 flex-1"
                    :value="r"
                    :maxlength="REPLY_MAX_CHARS"
                    :aria-label="`Suggested reply ${i + 1}`"
                    placeholder="Add a reply"
                    @change="onReplyDefault(i, $event)"
                  />
                  <button v-if="repliesChanged" class="btn-secondary btn-sm shrink-0" @click="resetReplyDefaults">Reset</button>
                </div>
              </template>
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup>
            <SettingsRow label="Emoji shortcuts" description=":) becomes 🙂 as you type"><SettingsSwitch v-model="emojiShortcuts" label="Emoji shortcuts" /></SettingsRow>
          </SettingsGroup>

          <SettingsGroup note="Text someone from any app, then carry on where you were.">
            <SettingsRow label="Quick text"><SettingsSwitch v-model="quickTextHotkey" label="Quick text" /></SettingsRow>
            <HotkeyRow
              v-if="quickTextHotkey"
              v-model="quickTextKeys"
              :options="QUICK_TEXT_HOTKEYS"
              :in-use="quickTextInUse"
              :alternatives="quickTextAlternatives(tug.settings.quickTextKeys)"
            />
          </SettingsGroup>

          <SettingsGroup title="History" note="Bluetooth only brings your newest texts. An iPhone backup on this PC has all of them, photos too.">
            <SettingsRow label="Bring in old texts" :description="importedNow ?? undefined">
              <button class="btn-secondary btn-sm" @click="backup.openWizard()">Choose a backup</button>
            </SettingsRow>
            <SettingsRow v-if="importedNow" label="Remove what came from the backup">
              <button :class="['btn-secondary btn-sm', confirmRemove && 'text-error']" @click="removeImported">{{ confirmRemove ? "Press again to remove" : "Remove" }}</button>
            </SettingsRow>
          </SettingsGroup>
        </template>

        <!-- Calls -->
        <CallSettings v-else-if="at === 'calls'" />

        <!-- Codes -->
        <template v-else-if="at === 'codes'">
          <SettingsGroup note="A copied code stays out of clipboard history and clears after 2 minutes.">
            <SettingsRow label="Copy new codes for me"><SettingsSwitch v-model="autoCopyCodes" label="Copy new codes for me" /></SettingsRow>
          </SettingsGroup>
          <SettingsGroup note="Click a sign-in box and press the shortcut. Pickup types the newest code.">
            <SettingsRow label="Type the latest code"><SettingsSwitch v-model="typeCodeHotkey" label="Type the latest code" /></SettingsRow>
            <HotkeyRow
              v-if="typeCodeHotkey"
              v-model="typeCodeKeys"
              :options="CODE_HOTKEYS"
              :in-use="hotkeyInUse"
              :alternatives="hotkeyAlternatives(tug.settings.typeCodeKeys)"
            />
          </SettingsGroup>
          <AuthenticatorSettings />
        </template>

        <VoiceSettings v-else-if="at === 'voice'" />

        <SettingsGroup v-else-if="at === 'keys'">
          <SettingsRow v-for="sc in SHORTCUTS" :key="sc.what" :label="sc.what">
            <span class="flex gap-1"><kbd v-for="k in sc.keys" :key="k" class="key">{{ k }}</kbd></span>
          </SettingsRow>
        </SettingsGroup>

        <DeveloperSettings v-else-if="at === 'developer'" />

        <!-- Privacy -->
        <template v-else-if="at === 'privacy'">
          <SettingsGroup title="Stays on this PC" note="Pickup has no account and no servers.">
            <SettingsRow label="Texts, calls, notifications, contacts" description="Kept in Pickup's folder in your Windows profile" />
            <SettingsRow label="Your voice" description="Turned into text here. The recording is never saved" />
            <SettingsRow label="iPhone backups" description="Read here. The password is used once and never saved" />
            <SettingsRow label="Drop" description="Goes over your own Wi-Fi, encrypted, while Drop is on" />
          </SettingsGroup>
          <SettingsGroup title="What goes online">
            <SettingsRow label="App icons" description="Each app's ID goes to Apple's App Store, once"><SettingsSwitch v-model="appIcons" label="App icons" /></SettingsRow>
            <SettingsRow label="Album art" description="Artist and album names go to Apple's music catalog"><SettingsSwitch v-model="albumArt" label="Album art" /></SettingsRow>
            <SettingsRow v-if="update.status && update.status.phase !== 'notConfigured'" label="Updates" description="Pickup asks GitHub for new versions" />
            <SettingsRow v-if="voice.status?.accurateInBuild" label="Voice typing model" description="Downloaded from Hugging Face, only if you ask for it" />
            <SettingsRow label="Phone screen" description="Once it's set up, Apple signs its tools for your iPhone" />
          </SettingsGroup>
          <SettingsGroup note="Deletes Pickup's copy of your texts, calls and notifications. Your iPhone keeps its own, and calls and notifications still on it come back at the next sync. Reminders and texts waiting to send stay.">
            <SettingsRow label="Clear history">
              <button :class="['btn-secondary btn-sm', confirmClear && 'text-error']" @click="clearHistory">{{ confirmClear ? "Press again to delete" : "Clear" }}</button>
            </SettingsRow>
          </SettingsGroup>
        </template>

        <!-- About -->
        <template v-else>
          <div class="mb-6 flex flex-col items-center gap-2 pt-2">
            <PickupMark :size="64" />
            <p class="headline text-[20px]">Pickup</p>
            <p class="text-[13px] text-muted tabular-nums">{{ version ? `Version ${version}` : "Version unavailable" }}</p>
            <p class="text-[13px] text-muted">Made by Ethan Sachdeva</p>
          </div>
          <SettingsGroup>
            <UpdateSettings />
            <SettingsRow label="What's new"><button class="btn-secondary btn-sm" @click="tug.openWhatsNew()">Show</button></SettingsRow>
          </SettingsGroup>
          <SettingsGroup v-if="pickups.aboutLine" note="Counted here and never sent anywhere.">
            <SettingsRow label="Pickups saved" :description="pickups.aboutLine" />
          </SettingsGroup>
          <SettingsGroup title="Something wrong?" note="The report opens on GitHub for you to read and send. Names, numbers and messages are taken out of the diagnostics.">
            <SettingsRow label="Report a problem"><button class="btn-secondary btn-sm" @click="report">Open a report</button></SettingsRow>
            <SettingsRow label="Diagnostics">
              <button class="btn-secondary btn-sm" :disabled="diagnostics === 'copying'" @click="copyDiagnostics">{{ diagnostics === "done" ? "Copied" : "Copy" }}</button>
            </SettingsRow>
            <SettingsRow label="Logs"><button class="btn-secondary btn-sm" @click="openLogs">Open folder</button></SettingsRow>
          </SettingsGroup>
          <SettingsGroup title="Credits" note="Icons by Lucide.">
            <SettingsRow v-if="REPO" label="Pickup's code" description="On GitHub, MIT license">
              <button class="btn-secondary btn-sm" aria-label="Open Pickup's code" @click="openLink(REPO)">Open</button>
            </SettingsRow>
            <SettingsRow label="Built on Tug" description="An open source app. MIT license, © 2026 tug contributors">
              <button class="btn-secondary btn-sm" aria-label="Open Tug's page" @click="openLink(TUG)">Open</button>
            </SettingsRow>
          </SettingsGroup>
        </template>
      </div>
    </div>
    <BackupImport v-if="backup.wizardOpen" />
  </div>
</template>
