<script setup lang="ts">
// The phone's side of the window, always in view: the iPhone itself (the logo's phone, hanging from
// the top of its tile, showing how it's doing), what is coming through from it, the six places
// (the iPhone itself, live, is one of them), the quick switches, and at the foot the music
// (NowPlayingCard), playing or at rest. What is happening right now is the notch's (Notch.vue).
// In a window under `wide` (snapped beside another one) it is a rail: the same things as icons.
import { computed, ref, watch, type Component } from "vue";
import { BellOff, BellRing, Bluetooth, FolderDown, KeyRound, LoaderCircle, MessageCircle, Moon, Phone, RefreshCw, Settings, Smartphone, TriangleAlert } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useTugboatStore } from "../stores/tugboat";
import { useLiveStore } from "../stores/live";
import { chargingAfter, LOW_BATTERY_LEVELS } from "../lib/battery";
import { connectionBusy, connectionLabel, connectionSentence, FORGOT_ACTION, FORGOT_BODY, radioDown } from "../lib/connectionStatus";
import { phoneModel } from "../lib/phoneModel";
import { useNarrowerThan, WIDE } from "../lib/layout";
import NowPlayingCard from "./NowPlayingCard.vue";
import PhoneArt from "./PhoneArt.vue";

const tug = useTugStore();
const tugboat = useTugboatStore();
const live = useLiveStore();
const rail = useNarrowerThan(WIDE);
const s = computed(() => tug.status);
const connected = computed(() => s.value.connection === "connected");
const down = computed(() => radioDown(s.value));
const name = computed(() => s.value.device?.name ?? "iPhone");
const model = computed(() => phoneModel(s.value.device?.model));

// The phone only reports its level, so charging is read from the level going up (lib/battery).
const charging = ref(false);
watch(
  () => (connected.value ? s.value.battery : null),
  (to, from) => (charging.value = chargingAfter(charging.value, from ?? null, to)),
);
/** Nearly empty, from the level Pickup first warns at (lib/battery). */
const low = computed(() => connected.value && !charging.value && s.value.battery != null && s.value.battery <= LOW_BATTERY_LEVELS[0]);

// The phone swings once on its stem when a text lands or it comes back, and keeps swinging while
// it rings. Nothing moves otherwise.
const swing = ref(false);
watch(
  () => tug.newText?.id,
  (id) => id != null && (swing.value = true),
);
watch(connected, (now, was) => now && !was && (swing.value = true));

// What is coming through, from the same answers as the switches in Settings › iPhone.
const FLOW = { notifications: "Notifications", messages: "Texts", contacts: "Calls" } as const;
const flow = computed(() => tug.switches.map((x) => ({ key: x.key, label: FLOW[x.key], state: connected.value ? x.state : "waiting", note: x.note || x.why })));

type Place = "messages" | "calls" | "phone" | "codes" | "drop" | "settings";
const NAV: Array<{ id: Place; label: string; icon: Component; title?: string }> = [
  { id: "messages", label: "Messages", icon: MessageCircle },
  { id: "calls", label: "Calls", icon: Phone },
  { id: "phone", label: "iPhone", icon: Smartphone, title: "See and use your iPhone here" },
  { id: "codes", label: "Codes", icon: KeyRound },
  { id: "drop", label: "Drop", icon: FolderDown, title: "Send files and text between your phone and this PC over Wi-Fi" },
  { id: "settings", label: "Settings", icon: Settings, title: "Settings (Ctrl+,)" },
];
const current = computed(() => (tugboat.open ? "drop" : tug.view));
const dropOn = computed(() => tugboat.status.phase !== "off");
function go(id: Place) {
  if (id === "drop") return void tugboat.show();
  tugboat.leave();
  if (id === "settings") tug.openSettings();
  else tug.view = id;
}
function phoneSettings() {
  tugboat.leave();
  tug.openSettings("iphone");
}

const toasts = computed({ get: () => tug.settings.toasts, set: (v) => void tug.setSetting("toasts", v) });
const dnd = computed({ get: () => tug.settings.doNotDisturb, set: (v) => void tug.setSetting("doNotDisturb", v) });
const advertise = computed({ get: () => tug.advertiseEnabled, set: (v) => void tug.setAdvertising(v) });
/** Quiet is on: pop-ups are still switched on, but held back. */
const held = computed(() => dnd.value && toasts.value);
// Quiet looks like night when it's on (ink, not the green of the other two), and Pop-ups shows
// that it is being held back.
const SWITCHES = computed(() => [
  { label: "Quiet", full: "Do not disturb", hint: "Keep collecting, stop popping up", icon: Moon, model: dnd, disabled: !toasts.value, on: "bg-ink text-canvas" },
  held.value
    ? { label: "Held back", full: "Show on your desktop", hint: "Held back while Quiet is on", icon: BellOff, model: toasts, disabled: false, on: "bg-on/20 text-ink ring-1 ring-on ring-inset" }
    : { label: "Pop-ups", full: "Show on your desktop", hint: "Pop up new notifications on this PC", icon: BellRing, model: toasts, disabled: false, on: "bg-on text-white" },
  { label: "Visible", full: "Visible to iPhone", hint: "Lets your phone find and reconnect to this PC", icon: Bluetooth, model: advertise, disabled: false, on: "bg-on text-white" },
]);
</script>

<template>
  <aside class="phone-panel flex h-full flex-col gap-2.5 overflow-x-hidden overflow-y-auto bg-rail p-2.5 max-wide:[scrollbar-width:none]" aria-label="Your iPhone">
    <!-- The iPhone. Tomato while it's here, dark while it's away. -->
    <button
      :class="['phone-tile relative w-full shrink-0 overflow-hidden text-left', rail ? 'h-[76px] rounded-xl' : 'h-[124px] rounded-2xl', connected ? 'bg-brand text-bark' : 'bg-tile-away text-cream']"
      :title="rail && s.device ? `${name}: ${charging ? 'charging' : low ? 'low battery' : connectionLabel(s)}. iPhone settings` : s.device ? 'iPhone settings' : 'Set up your iPhone'"
      @click="phoneSettings"
    >
      <span
        :class="['phone-hang absolute', rail ? 'top-2.5 left-[7px]' : 'top-3.5 left-3.5', tug.ringing ? 'animate-phone-ring' : swing && 'animate-phone-swing']"
        @animationend="swing = false"
      >
        <PhoneArt :height="rail ? 44 : 96" :on="connected" :level="connected ? s.battery : null" :charging="charging" hang />
      </span>
      <!-- The rail's tile: the phone, and its battery as a number under it. -->
      <span v-if="rail" class="absolute inset-x-0 bottom-1.5 flex h-4 items-center justify-center text-[12px] leading-none font-semibold tabular-nums">
        <LoaderCircle v-if="connectionBusy(s)" :size="13" class="animate-spin" />
        <span v-else-if="connected && s.battery != null" :class="low && 'rounded bg-bark px-1 py-0.5 text-cream'">{{ s.battery }}%</span>
      </span>
      <span v-else class="flex h-full flex-col py-3 pr-3 pl-[86px]">
        <span class="truncate text-[15px] leading-tight font-semibold">{{ s.device ? name : "No iPhone yet" }}</span>
        <span v-if="model" class="truncate text-[12px] leading-snug">{{ model }}</span>
        <span class="mt-auto flex items-end gap-2">
          <span class="flex min-w-0 flex-1 items-center gap-1.5 text-[12px] leading-tight font-medium">
            <LoaderCircle v-if="connectionBusy(s)" :size="13" class="shrink-0 animate-spin" />
            <TriangleAlert v-else-if="low" :size="13" class="shrink-0" />
            {{ charging ? "Charging" : low ? "Low battery" : connectionLabel(s) }}
          </span>
          <span
            v-if="connected && s.battery != null"
            :class="['text-[26px] leading-[0.9] font-semibold tabular-nums', low && '-mr-1 -mb-1 rounded-lg bg-bark px-1.5 py-1 text-cream']"
            :title="`Battery ${s.battery}%`"
          >
            {{ s.battery }}<span class="text-[13px]">%</span>
          </span>
        </span>
      </span>
    </button>

    <!-- Not connected: what to do about it. -->
    <!-- The phone forgot this PC: the tile says so, and this is the one way on. -->
    <button
      v-if="!connected && !down && s.pairingStale"
      :class="['btn-primary btn-sm w-full shrink-0', rail && 'px-0']"
      :title="rail ? `${FORGOT_ACTION}. ${FORGOT_BODY}` : FORGOT_BODY"
      :aria-label="FORGOT_ACTION"
      :disabled="tug.pairingAgain"
      @click="tug.pairAgain()"
    >
      <LoaderCircle v-if="tug.pairingAgain" :size="13" class="animate-spin" />
      <RefreshCw v-else-if="rail" :size="15" />
      <template v-if="!rail">{{ FORGOT_ACTION }}</template>
    </button>
    <!-- In the rail the dark tile says it, and its own press leads to what to do. -->
    <div v-else-if="!connected && (s.device || down)" v-show="!rail" class="flex shrink-0 flex-col items-start gap-2 px-1.5 text-[12px] leading-snug text-body" role="status">
      <p>{{ connectionSentence(s) }}</p>
      <button v-if="down" class="btn-secondary btn-sm" @click="tug.openWindowsSettings('bluetooth')">Open Bluetooth settings</button>
    </div>

    <!-- What is coming through. -->
    <ul v-else-if="s.device" :class="['flex shrink-0 items-center text-[12px] text-body', rail ? 'justify-center gap-2' : 'justify-between px-1.5']" aria-label="Coming through from your iPhone">
      <li v-for="f in flow" :key="f.key" class="flex items-center gap-1.5" :title="rail ? `${f.label}: ${f.note || f.state}` : f.note">
        <span
          :class="['size-2 rounded-[3px]', f.state === 'on' ? 'bg-leaf' : f.state === 'off' ? 'border border-muted' : 'bg-surface-strong']"
          aria-hidden="true"
        />
        <span :class="rail && 'sr-only'">{{ f.label }}</span><span class="sr-only">: {{ f.state }}</span>
      </li>
    </ul>

    <nav class="flex shrink-0 flex-col gap-0.5" aria-label="Pickup">
      <button
        v-for="n in NAV"
        :key="n.id"
        :class="[
          'relative flex h-9 items-center gap-3 rounded-[10px] text-left text-[13px] font-medium transition-colors',
          rail ? 'justify-center' : 'px-2.5',
          current === n.id ? 'bg-rail-raised text-ink shadow-lift' : 'text-body hover:bg-ink/6 active:bg-ink/10',
        ]"
        :aria-current="current === n.id ? 'page' : undefined"
        :title="rail ? n.label : n.title"
        @click="go(n.id)"
      >
        <component :is="n.icon" :size="17" :class="['shrink-0', current === n.id && 'text-primary-ink']" />
        <span :class="rail ? 'sr-only' : 'flex-1'">{{ n.label }}</span>
        <span
          v-if="n.id === 'messages' && tug.unreadTexts"
          :class="[
            'flex h-[18px] min-w-[18px] items-center justify-center rounded-md bg-primary px-1 text-[12px] leading-none font-semibold text-on-primary tabular-nums',
            rail && 'absolute -top-1 -right-1',
          ]"
        >
          {{ tug.unreadTexts }}<span class="sr-only"> unread</span>
        </span>
        <!-- In the rail "On" and "Live" are the green square alone. -->
        <span v-else-if="n.id === 'drop' && dropOn" :class="rail ? 'absolute top-1.5 right-1.5 size-2 rounded-[3px] bg-leaf' : 'text-[12px] font-normal'"><span :class="rail && 'sr-only'">On</span></span>
        <span v-else-if="n.id === 'phone' && live.live" :class="rail ? 'absolute top-1.5 right-1.5' : 'flex items-center gap-1.5 text-[12px] font-normal'"><span class="block size-2 rounded-[3px] bg-leaf" aria-hidden="true" /><span :class="rail && 'sr-only'">Live</span></span>
      </button>
    </nav>

    <!-- The quick switches: the logo's rounded square, leaf green when on. -->
    <div :class="['grid shrink-0 gap-1.5 pt-1', rail ? 'grid-cols-1' : 'grid-cols-3']">
      <button
        v-for="x in SWITCHES"
        :key="x.label"
        type="button"
        role="switch"
        :aria-checked="x.model.value"
        :aria-label="x.full"
        :title="`${x.full}. ${x.hint}`"
        :disabled="x.disabled"
        :class="['group flex flex-col items-center gap-1 rounded-[10px] text-[12px] leading-tight text-body disabled:opacity-45', !rail && 'pt-1 pb-0.5']"
        @click="x.model.value = !x.model.value"
      >
        <span
          :class="[
            'flex h-8 w-full items-center justify-center rounded-[10px] transition-colors',
            x.model.value ? x.on : 'bg-ink/8 text-ink group-hover:bg-ink/12',
          ]"
        >
          <component :is="x.icon" :size="16" :fill="x.icon === Moon && x.model.value ? 'currentColor' : 'none'" />
        </span>
        <template v-if="!rail">{{ x.label }}</template>
      </button>
    </div>

    <NowPlayingCard v-if="s.device" />
  </aside>
</template>
