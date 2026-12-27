<script setup lang="ts">
// Settings › AI tools › Phone screen: the one-time setup that lets Pickup see the iPhone's
// screen and answer a sign-in request there. Each line shows what the phone itself says. The owner
// does the one-time part, on the iPhone. Pickup loads Apple's screen tools.
import { computed, nextTick, onMounted, ref } from "vue";
import { Check, Circle, LoaderCircle } from "lucide-vue-next";
import { api, errorMessage } from "../lib/ipc";
import PairWithoutCable from "./PairWithoutCable.vue";
import SettingsRow from "./SettingsRow.vue";
import type { PhoneLinkStatus } from "../types/protocol";

const link = ref<PhoneLinkStatus | null>(null);
const busy = ref<"" | "checking" | "finding" | "choosing">("");
const error = ref("");
const host = ref("");
const hostChanged = computed(() => host.value.trim() !== (link.value?.host ?? ""));

function take(s: PhoneLinkStatus | null) {
  if (!s) return;
  // A check that ends while an address is being typed leaves what's typed alone.
  const typing = hostChanged.value;
  link.value = s;
  if (!typing) host.value = s.host ?? "";
}

async function run(what: typeof busy.value, f: () => Promise<PhoneLinkStatus | null>): Promise<boolean> {
  busy.value = what;
  error.value = "";
  try {
    take(await f());
    return true;
  } catch (e) {
    error.value = errorMessage(e);
    return false;
  } finally {
    busy.value = "";
  }
}

const check = () => run("checking", api.phoneLinkCheck);
async function choose() {
  if ((await run("choosing", api.phoneLinkPick)) && link.value?.engine) await check();
}
async function chooseTools() {
  const before = link.value?.tools;
  if ((await run("choosing", api.phoneLinkPickTools)) && link.value?.tools !== before && link.value?.engine) await check();
}
const where = (key: string) => (key === "engine" ? link.value?.engine : key === "tools" ? link.value?.tools : null) ?? undefined;
async function find() {
  if (await run("finding", api.phoneLinkFind)) await check();
}
async function saveHost() {
  if (!hostChanged.value || !(await run("checking", () => api.phoneLinkSetHost(host.value)))) return;
  host.value = link.value?.host ?? "";
  await check();
}

const pairing = ref(false);
const pairButton = ref<HTMLButtonElement[]>([]);
/** The phone that was just paired without a cable. */
const paired = ref("");
function pair() {
  paired.value = "";
  pairing.value = true;
}
async function pairClosed() {
  pairing.value = false;
  await nextTick();
  pairButton.value[0]?.focus();
}
/** Pickup saved it and has the phone's address, so look whether the phone lets it in now. */
async function pairDone(phone: string) {
  pairing.value = false;
  paired.value = phone;
  await check();
}
function checkAgain() {
  paired.value = "";
  void check();
}
const pairedLine = computed(() => {
  if (!paired.value) return "";
  if (busy.value === "checking") return `Paired with ${paired.value}. Checking that it works…`;
  const works = !link.value?.problem && link.value?.steps.some((s) => s.key === "wifi" && s.state === "done");
  return works ? `Paired with ${paired.value}, and it works.` : `Paired with ${paired.value}.`;
});

onMounted(async () => {
  take(await api.phoneLinkStatus().catch(() => null));
  if (link.value?.engine) await check();
});
</script>

<template>
  <template v-if="link">
    <p class="caption mb-2 px-4 text-muted">Phone screen</p>
    <div class="panel-rows">
      <SettingsRow label="See and use your iPhone's screen" description="Approve and Deny sign-ins like Duo from this PC.">
        <button class="btn-secondary btn-sm" :disabled="!!busy || !link.engine" @click="checkAgain">
          {{ busy === "checking" ? "Checking…" : "Check again" }}
        </button>
      </SettingsRow>

      <ol class="divide-y divide-hairline" :aria-busy="busy === 'checking'">
        <li v-for="s in link.steps" :key="s.key" class="flex min-h-11 flex-wrap items-center gap-3 px-4 py-2">
          <LoaderCircle
            v-if="busy === 'checking' && s.key !== 'engine'"
            :size="16"
            aria-hidden="true"
            class="shrink-0 animate-spin text-muted motion-reduce:animate-none"
          />
          <Check v-else-if="s.state === 'done'" :size="16" aria-hidden="true" class="shrink-0 text-success" />
          <Circle v-else :size="16" aria-hidden="true" class="shrink-0 text-muted" />
          <div class="min-w-0 flex-1">
            <p class="text-[13px] text-ink">
              {{ s.label }}
              <span class="sr-only">{{ s.state === "done" ? "(done)" : s.state === "todo" ? "(to do)" : "(not known yet)" }}</span>
            </p>
            <p v-if="s.key === 'paired' && pairedLine" role="status" class="text-[12px] leading-snug text-muted">{{ pairedLine }}</p>
            <p v-else-if="s.state === 'todo' && !(s.key === 'paired' && pairing)" class="selectable text-[12px] leading-snug text-muted">{{ s.help }}</p>
            <p v-if="where(s.key)" class="truncate text-[12px] text-muted" :title="where(s.key)">{{ where(s.key) }}</p>
          </div>
          <span v-if="s.state === 'unknown' && busy !== 'checking' && !(s.key === 'paired' && link.engine)" class="shrink-0 text-[12px] text-muted">Not known yet</span>
          <button v-if="s.key === 'engine'" class="btn-secondary btn-sm shrink-0" :disabled="!!busy" @click="choose">
            {{ link.engine ? "Change" : "Choose…" }}
          </button>
          <button v-else-if="s.key === 'tools'" class="btn-secondary btn-sm shrink-0" :disabled="!!busy" @click="chooseTools">
            {{ link.tools ? "Change" : "Choose…" }}
          </button>
          <!-- Whatever a check says meanwhile, it stays until it's closed: only a click opens it. -->
          <PairWithoutCable v-else-if="s.key === 'paired' && pairing" class="basis-full py-1 pl-7" @paired="pairDone" @close="pairClosed" />
          <button v-else-if="s.key === 'paired' && link.engine && s.state !== 'done'" ref="pairButton" class="btn-secondary btn-sm shrink-0" :disabled="!!busy" @click="pair">
            Pair without a cable
          </button>
        </li>
      </ol>

      <form class="flex min-h-11 flex-wrap items-center gap-2 px-4 py-2" @submit.prevent="saveHost">
        <label for="phone-wifi" class="min-w-40 flex-1 text-[13px] text-ink">Your iPhone's Wi-Fi address</label>
        <input id="phone-wifi" v-model="host" type="text" class="input h-8 w-36 text-[13px] tabular-nums" placeholder="192.168.1.20" autocomplete="off" spellcheck="false" />
        <button v-if="hostChanged" type="submit" class="btn-primary btn-sm" :disabled="!!busy">Save</button>
        <button v-else type="button" class="btn-secondary btn-sm" :disabled="!!busy || !link.engine" @click="find">
          {{ busy === "finding" ? "Looking…" : "Find it" }}
        </button>
      </form>
      <p v-if="error || link.problem" role="status" class="px-4 py-3 text-[13px] text-error">{{ error || link.problem }}</p>
    </div>
    <p class="mt-1.5 mb-6 px-4 text-[12px] leading-snug text-muted">
      Uses agent-iphone, a separate free program, and needs iOS 27. Once it's set up, it works over Wi-Fi while the iPhone is unlocked.
    </p>
  </template>
</template>
