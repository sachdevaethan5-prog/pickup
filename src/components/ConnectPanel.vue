<script setup lang="ts">
import { computed, onUnmounted, ref, shallowRef, watch } from "vue";
import { LoaderCircle } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import {
  FORGET_ON_PHONE_BODY,
  FORGET_ON_PHONE_TITLE,
  bondHint,
  holdPhones,
  leftoverPhone,
  pairFailureText,
  pairingProblem,
  phonesInGrace,
  setupDeviceLists,
  startedOutsideTug,
  type HeldPhone,
} from "../lib/pairings";
import { canSkipSwitches, connectStep, rescanDue } from "../lib/connectFlow";
import { connectionBusy, connectionSentence, FORGOT_ACTION, FORGOT_BODY, FORGOT_TITLE } from "../lib/connectionStatus";
import { phoneModel } from "../lib/phoneModel";
import PhoneArt from "./PhoneArt.vue";
import PhoneSwitches from "./PhoneSwitches.vue";
import SettingsGroup from "./SettingsGroup.vue";
import SettingsRow from "./SettingsRow.vue";
import type { DiscoveredDevice } from "../types/protocol";

// One "Connect your iPhone" panel, live from top to bottom, shown in two places: where the Feed
// goes on first run (and after Start over), and in Settings › iPhone for re-pairing. It reuses the
// proven pieces — the discovery split (lib/pairings), the three-switch checklist (lib/phoneSwitches
// + PhoneSwitches.vue), and the global pairing dialog for the code — and a thin state machine
// (lib/connectFlow) decides which section shows. The code and "Tap Pair on your iPhone" prompt come
// from the shared PairingDialog overlay, so this panel never renders a PIN itself.
withDefaults(defineProps<{ context?: "feed" | "settings" }>(), { context: "feed" });

const tug = useTugStore();
const s = computed(() => tug.status);
const step = computed(() => connectStep(s.value, tug.pairingRequest, tug.connectSkipped));
const canSkip = computed(() => tug.showConnect && canSkipSwitches(s.value));
// The same switches every other surface reads (store), so this card can't disagree with health.
const switches = computed(() => tug.switches);

// Discovery runs only while this panel is on screen (started below, stopped on unmount), so tug
// never scans in the background. One row per iPhone comes straight from setupDeviceLists.
const lists = computed(() => setupDeviceLists(tug.discovered));
// A phone that blinks out of discovery stays listed for a short grace (lib/pairings holdPhones), so
// a transient drop doesn't pull the row out from under the cursor. Held phones are updated when the
// list changes (here, not inside a computed); `graceNow` moves only while something is ticking.
const held = shallowRef(new Map<string, HeldPhone<DiscoveredDevice>>());
watch(
  () => lists.value.phones,
  (live) => (held.value = holdPhones(held.value, live, Date.now())),
  { immediate: true },
);
const graceNow = ref(Date.now());
const inGrace = computed(() => phonesInGrace(held.value, graceNow.value));
const candidates = computed(() => [...lists.value.phones, ...inGrace.value].slice(0, 4));
const otherDevices = computed(() => lists.value.others.slice(0, 5));
const hidden = computed(() => lists.value.hiddenAccessories);

// A just-discovered iPhone often arrives nameless (the name follows a moment later), so show it
// straight away as a pairable row labelled "iPhone" and let the real name fill in when it lands.
const NAMELESS = new Set(["", "unnamed device"]);
const isNameless = (d: DiscoveredDevice) => NAMELESS.has(d.name.trim().toLowerCase());
const phoneLabel = (d: DiscoveredDevice) => (isNameless(d) ? "iPhone" : d.name);

// Unpaired iPhones (and the remembered one) are the primary choices; a phone paired to this PC
// before that isn't the one we remember — an old bond for another phone — goes in a quiet "Paired
// before" section with Use, so it never crowds the main list.
const primaryPhones = computed(() => candidates.value.filter((d) => !d.paired || d.id === s.value.device?.id));
// A fresh install can still have an iPhone paired from a previous install: offered prominently as
// `leftover` (Use / Remove) rather than only in the quiet "Paired before" list.
const leftover = computed(() => (s.value.device ? null : leftoverPhone(tug.discovered, null)));
const pairedBefore = computed(() =>
  candidates.value.filter((d) => d.paired && d.id !== s.value.device?.id && d.id !== leftover.value?.id),
);

const busyId = ref<string | null>(null);
const connectError = ref<string | null>(null);
const scanning = ref(false);

async function startScan() {
  scanning.value = true;
  await tug.startDiscovery();
}
async function stopScan() {
  scanning.value = false;
  await tug.stopDiscovery();
}
// Scan while there's no iPhone chosen; stop as soon as one is.
watch(
  () => s.value.device,
  (device) => (device ? void stopScan() : void startScan()),
  { immediate: true },
);

// Windows' own pairing dialog (phone-initiated: tapping this PC in the iPhone's Bluetooth list) can
// create the bond before tug does, and then the code shows in Windows, not tug. Detect a device
// flipping unpaired→paired that tug didn't start, so we can point at Windows' prompt.
const windowsPairing = ref(false);
const initiatedPair = new Set<string>();
const priorPaired = new Map<string, boolean>();
watch(
  () => tug.discovered.map((d) => [d.id, d.paired] as const),
  (now) => {
    for (const [id, paired] of now) {
      if (startedOutsideTug(priorPaired.get(id), paired, initiatedPair.has(id))) windowsPairing.value = true;
      priorPaired.set(id, paired);
    }
  },
);

async function choose(d: DiscoveredDevice) {
  connectError.value = null;
  busyId.value = d.id;
  // Prefer tug's own pairing for an unpaired phone, so the code shows in tug's prompt, not Windows'.
  // Record that we started it, so the Windows-pairing hint doesn't fire for our own flip.
  if (!d.paired) initiatedPair.add(d.id);
  const ok = d.paired ? await tug.useDevice(d.id) : await tug.pair(d.id);
  busyId.value = null;
  // A pairing that didn't take (or a bond the phone dropped mid-pairing) leaves no device: stay on
  // the find step and say why, in the backend's words (cancelled, timed out and half-done each
  // need a different next step).
  if (!ok && !s.value.device) {
    connectError.value = pairFailureText(tug.pairError);
  }
}

// The phone looks to have forgotten this PC while Windows still holds the bond (stale-bond errors,
// or a bond the phone never connects to): decided purely in lib/pairings.
const bond = computed(() => bondHint(s.value));
// More than one iPhone paired, or a different one than tug remembers: one clean Start over.
const problem = computed(() => pairingProblem(tug.discovered, s.value.device?.id ?? null));

// A fresh install can still have an iPhone paired in Windows from a previous install (both bonds):
// `leftover` (defined above) offers it to adopt (Use) or clear (Remove), rather than leaving it
// buried under "Paired before" while the panel just searches.
const confirmRemove = ref(false);
let removeTimer: number | undefined;
const removing = ref(false);
async function removeLeftover(id: string) {
  // Unpairing is irreversible, so confirm first (same two-tap pattern as Start over).
  if (!confirmRemove.value) {
    confirmRemove.value = true;
    window.clearTimeout(removeTimer);
    removeTimer = window.setTimeout(() => (confirmRemove.value = false), 4000);
    return;
  }
  confirmRemove.value = false;
  removing.value = true;
  connectError.value = null;
  await tug.removePairing(id);
  removing.value = false;
}

// Start over / Forget unpairs the bonds tug made; confirmed first, because unpairing is irreversible.
const confirmReset = ref(false);
let resetTimer: number | undefined;
const resetting = ref(false);
async function startOver() {
  if (!confirmReset.value) {
    confirmReset.value = true;
    window.clearTimeout(resetTimer);
    resetTimer = window.setTimeout(() => (confirmReset.value = false), 4000);
    return;
  }
  confirmReset.value = false;
  resetting.value = true;
  await tug.forget();
  resetting.value = false;
}

// Fast switch checks ("watching") now key off the panel's visibility in the store, so this panel no
// longer has to flag itself — see stores/tug connectPanelVisible.

// Re-inquire for the iPhone every ~15 s while the find step is up: an unpaired-Classic AEP watcher
// inquires once, so a phone made discoverable after scanning began needs a fresh inquiry to appear.
// The once-a-second check runs only while it has something to do: looking for the iPhone on the
// find step, or a phone still in its grace. Otherwise the panel sits still (Settings › iPhone can
// stay open all day).
let lastRescanAt = Date.now();
let graceTimer: number | undefined;
const findingPhone = computed(() => step.value === "find" && scanning.value);
watch(findingPhone, (on) => {
  if (on) lastRescanAt = Date.now();
});
const ticking = computed(() => findingPhone.value || inGrace.value.length > 0);
watch(
  ticking,
  (on) => {
    window.clearInterval(graceTimer);
    graceTimer = undefined;
    if (!on) return;
    graceNow.value = Date.now();
    graceTimer = window.setInterval(() => {
      const t = Date.now();
      graceNow.value = t;
      if (rescanDue(findingPhone.value, t - lastRescanAt)) {
        lastRescanAt = t;
        tug.rescan();
      }
    }, 1000);
  },
  { immediate: true },
);
onUnmounted(() => {
  window.clearInterval(graceTimer);
  window.clearTimeout(resetTimer);
  window.clearTimeout(removeTimer);
  if (scanning.value) void tug.stopDiscovery();
});

// The link in the sidebar's words: a spinner only while tug is actually connecting.
const busy = computed(() => connectionBusy(s.value));
const sentence = computed(() => connectionSentence(s.value));
const model = computed(() => phoneModel(s.value.device?.model));

const STEPS = ["On your iPhone, open Settings, then Bluetooth.", "Press Pair here when it shows up.", "Check the code matches, then tap Allow on the iPhone."];
const nearbyLine = (d: DiscoveredDevice) => (d.connected ? "Connected now" : isNameless(d) ? "Finding its name…" : d.paired ? "Paired" : undefined);
/** What on this PC stops it finding a phone at all, and the fix. */
const trouble = computed(() => {
  if (s.value.radio === "off")
    return { label: "Bluetooth is off on this PC", fix: undefined, action: "Turn it on", run: () => tug.openWindowsSettings("bluetooth") };
  const adapter = { fix: "A small Bluetooth 5 USB adapter fixes that.", action: undefined, run: undefined };
  if (s.value.radio === "unavailable") return { label: "This PC has no Bluetooth", ...adapter };
  if (s.value.peripheralSupported === false) return { label: "This PC's Bluetooth can't reach an iPhone", ...adapter };
  if (!tug.advertiseEnabled)
    return { label: "Your iPhone can't see this PC", fix: undefined, action: "Make it visible", run: () => void tug.setAdvertising(true) };
  return null;
});
</script>

<template>
  <div :class="context === 'feed' ? 'flex h-full min-h-0 flex-col overflow-y-auto bg-page' : ''">
    <div
      :class="
        context === 'feed'
          ? 'mx-auto grid w-full max-w-[920px] flex-1 grid-cols-1 content-center gap-8 px-5 py-6 two:grid-cols-[minmax(0,5fr)_minmax(0,6fr)] two:gap-12 two:px-8 two:py-8'
          : 'flex flex-col'
      "
    >
      <!-- First run: the phone, and the three things to do. -->
      <div v-if="context === 'feed'" class="self-center">
        <PhoneArt class="text-brand" :height="148" :on="s.connection === 'connected'" />
        <h1 class="headline mt-6 text-[28px] leading-tight">{{ s.device ? "Almost there" : "Pair your iPhone" }}</h1>
        <ol v-if="!s.device" class="mt-4 flex flex-col gap-3 text-[14px]">
          <li v-for="(t, i) in STEPS" :key="t" class="flex gap-3">
            <span class="grid size-6 shrink-0 place-items-center rounded-md bg-surface-strong text-[12px] font-medium text-ink tabular-nums">{{ i + 1 }}</span>
            <span class="pt-0.5">{{ t }}</span>
          </li>
        </ol>
        <p v-else class="mt-3 text-[14px]">{{ step === "allow" ? "Tap Allow on your iPhone so your notifications can come through." : "Turn these on for this PC on your iPhone." }}</p>
        <p v-if="!s.device" class="mt-5 text-[13px] text-muted">You do this once. After that it connects by itself.</p>
      </div>

      <div :class="context === 'feed' && 'self-center'">
        <!-- More than one iPhone paired, or the wrong one: offer one clean Start over. -->
        <SettingsGroup v-if="problem" class="mb-6" note="On the iPhone too: Settings › Bluetooth, then Forget This Device for this PC.">
          <SettingsRow :label="problem === 'duplicates' ? 'More than one iPhone is paired' : 'A different iPhone is paired now'">
            <button class="btn-secondary btn-sm" :disabled="resetting" @click="startOver">
              <LoaderCircle v-if="resetting" :size="13" class="animate-spin" />
              {{ confirmReset ? "Press again to start over" : "Start over" }}
            </button>
          </SettingsRow>
        </SettingsGroup>

        <!-- The iPhone forgot this PC while Windows still holds the bond: Pair again removes it and
             brings this panel back to finding the phone. -->
        <SettingsGroup v-if="bond === 'forgotten'" class="mb-6">
          <SettingsRow :label="FORGOT_TITLE" :description="FORGOT_BODY" role="status">
            <button class="btn-primary btn-sm" :disabled="tug.pairingAgain" @click="tug.pairAgain()">
              <LoaderCircle v-if="tug.pairingAgain" :size="13" class="animate-spin" /> {{ FORGOT_ACTION }}
            </button>
          </SettingsRow>
        </SettingsGroup>
        <!-- It might have (the phone keeps refusing, which some switches also cause): remove it here
             (unpairs both bonds and scans fresh) rather than leaving them unable to reconnect. -->
        <SettingsGroup v-else-if="bond" class="mb-6">
          <SettingsRow label="Your iPhone may have forgotten this PC" description="Remove it here, then pair again.">
            <span class="flex gap-2">
              <button class="btn-secondary btn-sm" @click="tug.openWindowsSettings('bluetooth')">Bluetooth settings</button>
              <button class="btn-primary btn-sm" :disabled="resetting" @click="startOver">
                <LoaderCircle v-if="resetting" :size="13" class="animate-spin" />
                {{ confirmReset ? "Press again" : "Remove" }}
              </button>
            </span>
          </SettingsRow>
        </SettingsGroup>

        <!-- Paired: the phone, its switches, and a way to start over. -->
        <template v-if="s.device">
          <div v-if="context === 'settings'" class="flex items-center gap-5 px-4 pb-6">
            <PhoneArt class="text-ink" :height="96" :on="s.connection === 'connected'" />
            <div class="min-w-0 flex-1">
              <p class="headline text-[20px]">{{ s.device.name }}</p>
              <p v-if="model" class="text-[13px] text-muted">{{ model }}</p>
              <p class="mt-1 flex items-center gap-2 text-[13px] text-body">
                <LoaderCircle v-if="busy" :size="14" class="shrink-0 animate-spin" />
                {{ step === "allow" ? "Tap Allow on your iPhone so your notifications can come through." : sentence }}
              </p>
            </div>
          </div>

          <SettingsGroup
            :title="context === 'settings' ? 'On your iPhone' : undefined"
            note="On your iPhone: Settings › Bluetooth, then ⓘ next to this PC."
          >
            <PhoneSwitches :switches="switches" @recheck="tug.checkSwitches()" />
          </SettingsGroup>

          <div class="mt-3 flex items-center gap-2">
            <button :class="['btn-secondary btn-sm', confirmReset && 'text-error']" :disabled="resetting" @click="startOver">
              <LoaderCircle v-if="resetting" :size="13" class="animate-spin" />
              {{ confirmReset ? "Press again to unpair" : "Unpair and start over" }}
            </button>
            <button v-if="canSkip" class="btn-primary btn-sm ml-auto" @click="tug.connectSkipped = true">Skip for now</button>
          </div>
        </template>

        <!-- Nothing paired yet: find the iPhone and pair it. -->
        <template v-else>
          <!-- Bluetooth has to be ready for any of this: say plainly when it isn't. -->
          <SettingsGroup v-if="trouble" class="mb-6">
            <SettingsRow :label="trouble.label" :description="trouble.fix">
              <button v-if="trouble.action" class="btn-primary btn-sm" @click="trouble.run">{{ trouble.action }}</button>
            </SettingsRow>
          </SettingsGroup>

          <!-- Pickup just removed this PC's side of a pairing: the iPhone still holds its side. -->
          <SettingsGroup v-if="tug.removedPairing" class="mb-6">
            <SettingsRow :label="FORGET_ON_PHONE_TITLE" :description="FORGET_ON_PHONE_BODY" role="status" />
          </SettingsGroup>
          <!-- Windows' own pairing dialog is handling it (the phone started the pairing). -->
          <SettingsGroup v-if="windowsPairing" class="mb-6">
            <SettingsRow label="Windows is showing the code" description="Check it matches your iPhone, then confirm on both." role="status" />
          </SettingsGroup>

          <!-- An iPhone still paired in Windows from a previous install: use it, or remove both bonds
               and pair fresh. -->
          <SettingsGroup v-if="leftover" class="mb-6" title="Paired before" note="Use it if your iPhone still trusts this PC. If not, remove it and pair again.">
            <SettingsRow :label="phoneLabel(leftover)">
              <span class="flex gap-2">
                <button class="btn-secondary btn-sm" :disabled="busyId !== null || removing" @click="removeLeftover(leftover.id)">
                  <LoaderCircle v-if="removing" :size="13" class="animate-spin" />
                  {{ confirmRemove ? "Press again" : "Remove" }}
                </button>
                <button :class="[primaryPhones.length ? 'btn-secondary' : 'btn-primary', 'btn-sm']" :disabled="busyId !== null || removing" @click="choose(leftover)">
                  <LoaderCircle v-if="busyId === leftover.id" :size="13" class="animate-spin" /> Use
                </button>
              </span>
            </SettingsRow>
          </SettingsGroup>

          <SettingsGroup title="Phones nearby" :note="hidden ? `${hidden} other Bluetooth ${hidden === 1 ? 'device' : 'devices'} left out.` : undefined">
            <SettingsRow v-for="(d, i) in primaryPhones" :key="d.id" :label="phoneLabel(d)" :description="nearbyLine(d)">
              <button :class="[i === 0 ? 'btn-primary' : 'btn-secondary', 'btn-sm']" :disabled="busyId !== null || (!d.paired && !d.canPair)" @click="choose(d)">
                <LoaderCircle v-if="busyId === d.id" :size="13" class="animate-spin" />
                {{ d.paired ? "Use" : "Pair" }}
              </button>
            </SettingsRow>
            <div class="flex min-h-11 items-center gap-3 px-4 py-2 text-[13px] text-muted">
              <LoaderCircle v-if="scanning" :size="15" class="shrink-0 animate-spin" />
              <span class="flex-1">{{ scanning ? "Looking for your iPhone…" : "Not looking" }}</span>
              <button class="btn-secondary btn-sm" @click="scanning ? stopScan() : startScan()">{{ scanning ? "Stop" : "Look again" }}</button>
            </div>
          </SettingsGroup>
          <p v-if="connectError" class="mt-2 px-4 text-[13px] text-error" role="alert">{{ connectError }}</p>

          <!-- Everything for when it isn't in the list, tucked away. -->
          <details class="mt-4 px-4 text-[13px]">
            <summary class="cursor-pointer text-muted select-none hover:text-ink">It isn't in the list</summary>
            <p class="mt-2">Keep Bluetooth open in your iPhone's Settings. It only shows up while that screen is open.</p>
            <ul v-if="pairedBefore.length || otherDevices.length" class="panel-rows mt-3">
              <li v-for="d in [...pairedBefore, ...otherDevices]" :key="d.id">
                <SettingsRow :label="phoneLabel(d)" :description="d.paired ? 'Paired before' : undefined">
                  <button class="btn-secondary btn-sm" :disabled="busyId !== null || (!d.paired && !d.canPair)" @click="choose(d)">
                    <LoaderCircle v-if="busyId === d.id" :size="13" class="animate-spin" />
                    {{ d.paired ? "Use" : "Pair" }}
                  </button>
                </SettingsRow>
              </li>
            </ul>
            <button class="btn-secondary btn-sm mt-3" @click="tug.openWindowsSettings('bluetooth')">Add it from Windows</button>
            <p class="mt-3 text-muted">
              Still nothing? Open the free LightBlue app on your iPhone next to this PC and tap the Unnamed entry with the strongest signal. This
              PC is the one that goes away when you
              <button class="text-primary-ink underline underline-offset-2" @click="tug.setAdvertising(!tug.advertiseEnabled)">
                {{ tug.advertiseEnabled ? "turn Visible to iPhone off" : "turn Visible to iPhone back on" }}</button>.
            </p>
          </details>
        </template>
      </div>
    </div>
  </div>
</template>
