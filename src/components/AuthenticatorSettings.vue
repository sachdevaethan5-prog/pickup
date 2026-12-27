<script setup lang="ts">
// Settings, Codes: the accounts this PC makes authenticator codes for. A key goes in here once and
// can never be read back.
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import { Check, Copy, Pencil } from "lucide-vue-next";
import { api, errorMessage } from "../lib/ipc";
import { useLiveCodes } from "../lib/liveCodes";
import type { AuthenticatorStatus } from "../types/protocol";
import CodeRing from "./CodeRing.vue";
import SettingsGroup from "./SettingsGroup.vue";
import SettingsRow from "./SettingsRow.vue";
import SettingsSwitch from "./SettingsSwitch.vue";

const status = ref<AuthenticatorStatus | null>(null);
const problem = ref("");
const load = async () => (status.value = await api.authenticatorStatus());
/** Do it, then show how things are now. True if it worked. */
async function attempt(what: () => Promise<unknown>) {
  problem.value = "";
  const worked = await what().then(
    () => true,
    (e) => ((problem.value = errorMessage(e)), false),
  );
  await load().catch((e) => (problem.value ||= errorMessage(e)));
  return worked;
}
onMounted(() => attempt(async () => {}));

// Pressed twice: removing an account, or setting an unreadable file aside.
const sure = ref<number | "over" | null>(null);
let sureTimer: number | undefined;
function twice(what: number | "over", then: () => Promise<unknown>) {
  window.clearTimeout(sureTimer);
  if (sure.value === what) {
    sure.value = null;
    void attempt(then);
    return;
  }
  sure.value = what;
  sureTimer = window.setTimeout(() => (sure.value = null), 4000);
}
onUnmounted(() => window.clearTimeout(sureTimer));

const remove = (id: number) =>
  twice(id, async () => {
    await api.authenticatorRemove(id);
    if (added.value === id) added.value = null;
  });
const startOver = () => twice("over", api.authenticatorStartOver);
const setFill = (id: number, on: boolean) => attempt(() => api.authenticatorSetFill(id, on));

const list = (sites: string) => sites.split(/[\s,]+/).filter(Boolean);

// Changing an account's sites.
const editing = ref<number | null>(null);
const editSites = ref("");
async function edit(id: number, sites: string[]) {
  editing.value = id;
  editSites.value = sites.join(", ");
  await nextTick();
  document.getElementById("authenticator-sites")?.focus();
}
async function saveSites() {
  const id = editing.value;
  if (id !== null && (await attempt(() => api.authenticatorSetSites(id, list(editSites.value))))) editing.value = null;
}

// Adding one: the key first, then what it's for, then its code to finish on the site.
const adding = ref(false);
const setup = ref("");
const name = ref("");
const sites = ref("");
const unusable = ref("");
const busy = ref(false);
const setupBox = ref<HTMLInputElement | null>(null);
/** The account just added, until Done. */
const added = ref<number | null>(null);
async function start() {
  adding.value = true;
  added.value = null;
  await nextTick();
  setupBox.value?.focus();
}
function stop() {
  adding.value = false;
  setup.value = name.value = sites.value = unusable.value = problem.value = "";
}
let asked = 0;
watch(setup, async (typed) => {
  const mine = ++asked;
  unusable.value = "";
  if (!typed.trim()) return;
  try {
    const found = await api.authenticatorRead(typed);
    if (mine !== asked) return;
    name.value ||= found.name;
    sites.value ||= found.sites.join(", ");
  } catch (e) {
    if (mine === asked) unusable.value = errorMessage(e);
  }
});
async function suggestSites() {
  if (!sites.value.trim() && name.value.trim()) sites.value = (await api.authenticatorSites(name.value)).join(", ");
}
async function add() {
  if (busy.value) return;
  busy.value = true;
  let id = 0;
  const worked = await attempt(async () => (id = await api.authenticatorAdd(setup.value, name.value, list(sites.value))));
  busy.value = false;
  if (!worked) return;
  stop();
  added.value = id;
}

const live = useLiveCodes(() => added.value !== null);
const addedCode = computed(() => live.value?.codes.find((c) => c.id === added.value) ?? null);
const copied = ref(false);
async function copyAdded() {
  if (added.value === null) return;
  const id = added.value;
  if (!(await attempt(() => api.authenticatorCopy(id)))) return;
  copied.value = true;
  window.setTimeout(() => (copied.value = false), 1500);
}
</script>

<template>
  <SettingsGroup
    title="Authenticator codes"
    note="Pickup makes these codes on this PC, only while your iPhone is near. Keep them in your phone's authenticator app too, in case this PC breaks."
  >
    <SettingsRow v-if="status?.unreadable" label="Pickup can't read your saved accounts" description="Nothing was deleted. Restarting Pickup may fix it.">
      <button :class="['btn-secondary btn-sm', sure === 'over' && 'text-error']" @click="startOver">
        {{ sure === "over" ? "Press again to start over" : "Start a new list" }}
      </button>
    </SettingsRow>

    <SettingsRow v-for="a in status?.accounts" :key="a.id" :label="a.name">
      <template #below>
        <form v-if="editing === a.id" class="mt-1.5 flex gap-2" @submit.prevent="saveSites">
          <input
            id="authenticator-sites"
            v-model="editSites"
            class="input h-8"
            :aria-label="`Sites for ${a.name}`"
            autocomplete="off"
            spellcheck="false"
            @keydown.esc.stop="editing = null"
          />
          <button class="btn-secondary btn-sm">Save</button>
        </form>
        <p v-else class="flex items-center gap-1 text-[12px] text-muted">
          <span class="min-w-0 truncate" :title="a.sites.join(', ')">{{ a.sites.join(", ") }}</span>
          <button type="button" class="btn-icon size-6" :aria-label="`Change the sites for ${a.name}`" title="Change the sites" @click="edit(a.id, a.sites)">
            <Pencil :size="12" />
          </button>
        </p>
      </template>
      <div class="flex items-center gap-3">
        <span class="text-[12px] text-muted" aria-hidden="true">Fill it in by itself</span>
        <SettingsSwitch
          :model-value="a.fill"
          :label="`Fill in the code for ${a.name} by itself`"
          @update:model-value="(on) => setFill(a.id, on)"
        />
        <button
          :class="['btn-secondary btn-sm min-w-20', sure === a.id && 'text-error']"
          :aria-label="sure === a.id ? `Press again to remove ${a.name}` : `Remove ${a.name}`"
          @click="remove(a.id)"
        >
          {{ sure === a.id ? "Press again" : "Remove" }}
        </button>
      </div>
    </SettingsRow>

    <div v-if="added !== null" class="px-4 py-3">
      <p class="text-[13px] text-ink">Added. Type this code on the site to finish.</p>
      <div v-if="addedCode?.shown" class="mt-2 flex items-center gap-3">
        <p class="preview-private selectable digits">{{ addedCode.shown }}</p>
        <CodeRing :ends-at="addedCode.endsAt" :period="addedCode.period" />
        <button class="btn-secondary btn-sm ml-auto" @click="copyAdded">
          <component :is="copied ? Check : Copy" :size="14" /> {{ copied ? "Copied" : "Copy" }}
        </button>
        <button class="btn-primary btn-sm" @click="added = null">Done</button>
      </div>
      <p v-else-if="live" class="mt-1 text-[13px] text-muted">Bring your iPhone closer to see it.</p>
    </div>

    <form v-if="adding" class="flex flex-col gap-3 px-4 py-3" @submit.prevent="add">
      <label class="block">
        <span class="mb-1 block text-[12px] text-muted">Setup key or link</span>
        <input ref="setupBox" v-model="setup" class="preview-private input" autocomplete="off" spellcheck="false" placeholder="Paste it from the site" />
        <span v-if="unusable" class="mt-1 block text-[12px] text-error">{{ unusable }}</span>
        <span v-else class="mt-1 block text-[12px] text-muted">On the site, set up an authenticator app and choose to type the key by hand.</span>
      </label>
      <label class="block">
        <span class="mb-1 block text-[12px] text-muted">Name</span>
        <input v-model="name" class="input" autocomplete="off" maxlength="60" placeholder="Cloudflare" @change="suggestSites" />
      </label>
      <label class="block">
        <span class="mb-1 block text-[12px] text-muted">Site it signs in to</span>
        <input v-model="sites" class="input" autocomplete="off" spellcheck="false" placeholder="cloudflare.com" />
        <span class="mt-1 block text-[12px] text-muted">The code is only ever filled in there. Put commas between more than one.</span>
      </label>
      <div class="flex justify-end gap-2">
        <button type="button" class="btn-secondary btn-sm" @click="stop">Cancel</button>
        <button class="btn-primary btn-sm" :disabled="busy || !setup.trim() || !!unusable || !name.trim() || !sites.trim()">Add account</button>
      </div>
    </form>
    <SettingsRow v-else-if="status && !status.unreadable" label="Add an account" description="For sites that ask for a code from an authenticator app">
      <button class="btn-secondary btn-sm" @click="start">Add</button>
    </SettingsRow>
    <p v-if="problem" role="alert" class="px-4 py-2.5 text-[13px] text-error">{{ problem }}</p>
  </SettingsGroup>
</template>
