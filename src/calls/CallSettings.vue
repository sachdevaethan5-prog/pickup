<script setup lang="ts">
// Settings › Calls: calls on this PC and what's
// in their way, and your CRM. Each part shows only when it has something to say.
import { computed, nextTick, ref } from "vue";
import { ArrowUpRight, Check, ChevronRight, CircleAlert, Clock, LoaderCircle, Phone, Shield } from "lucide-vue-next";
import SettingsGroup from "../components/SettingsGroup.vue";
import SettingsRow from "../components/SettingsRow.vue";
import SettingsSwitch from "../components/SettingsSwitch.vue";
import { CALLS_OFF } from "../lib/availability";
import { REPO } from "../lib/repo";
import { useTugStore } from "../stores/tug";
import { helperCard, troubleWords, waitingWords } from "./callSettings";
import { useCallSettingsStore } from "./useCallSettings";

const tug = useTugStore();
const calls = useCallSettingsStore();
const s = computed(() => calls.shown);
const crm = computed(() => s.value?.crm ?? null);
const card = computed(() => calls.step && helperCard(calls.step, s.value?.helper.admin ?? true, calls.said));
const elsewhere = computed(() => tug.settings.notificationsOnly);

// The control that was pressed can be gone after the change. Then focus goes to what took its place, not to nowhere.
const pc = ref<HTMLElement | null>(null);
const yours = ref<HTMLElement | null>(null);
async function pressed(where: HTMLElement | null, doing: () => unknown) {
  const done = doing();
  await refocus(where);
  await done;
  await refocus(where);
}
async function refocus(where: HTMLElement | null) {
  await nextTick();
  const at = document.activeElement;
  if (at && at !== document.body && !at.matches(":disabled")) return;
  where?.querySelector<HTMLElement>("[data-card], :is(button, input):not(:disabled)")?.focus({ preventScroll: true });
}
</script>

<template>
  <div v-if="s" class="text-balance">
    <div ref="pc">
      <SettingsGroup :note="calls.there ? 'You talk through this PC\'s speakers and microphone. You can move a call to your iPhone and back while you talk.' : undefined">
        <div v-if="card" :key="calls.step ?? ''" data-card tabindex="-1" class="come px-4 pt-3.5 pb-4 outline-none" aria-live="polite">
          <p class="text-[14px] leading-tight font-medium text-ink">{{ card.title }}</p>
          <p class="mt-1.5 text-[13px] leading-snug text-body">{{ card.body }}</p>
          <div v-if="card.inset" class="mt-3 flex items-center gap-2.5 rounded-[10px] bg-surface-strong/45 px-3 py-2 text-ink">
            <Phone :size="16" class="shrink-0" />
            <div>
              <p class="text-[13px] leading-[18px] font-medium">Pickup Calls</p>
              <p class="text-[12px] leading-4 text-muted">From Pickup. It carries the sound of your calls and does nothing else.</p>
            </div>
          </div>
          <p v-for="(line, i) in card.lines" :key="line" :class="['text-[12px] leading-snug text-wrap text-muted', i ? 'mt-1.5' : 'mt-3']">{{ line }}</p>
          <div class="mt-3.5 flex flex-wrap items-center gap-2">
            <button class="btn-primary btn-sm" :disabled="card.busy" @click="pressed(pc, calls.install)">
              <LoaderCircle v-if="card.busy" :size="13" class="animate-spin motion-reduce:animate-none" />
              <Shield v-else :size="13" />
              {{ card.button }}
            </button>
            <button v-if="!card.busy" class="btn-secondary btn-sm" @click="pressed(pc, () => (calls.step = null))">Not now</button>
          </div>
        </div>
        <SettingsRow
          v-else
          label="Calls on this PC"
          :description="
            elsewhere
              ? CALLS_OFF
              : calls.there
                ? 'A call stays on your iPhone. It comes here only when you press Answer, Record or This PC in Pickup.'
                : !s.helper.shipped
                  ? 'This copy of Pickup came without the helper that calls need.'
                  : 'Talk through this PC\'s speakers and microphone. Your iPhone can stay in your pocket.'
          "
        >
          <SettingsSwitch v-if="calls.there" :model-value="calls.on" label="Calls on this PC" :disabled="elsewhere" @update:model-value="calls.change({ on: $event })" />
          <button v-else-if="s.helper.shipped" class="btn-secondary btn-sm" :disabled="elsewhere" @click="pressed(pc, () => (calls.step = 'card'))">Set up</button>
        </SettingsRow>

        <!-- Under the switch it's about. Amber, because the calls are still fine on the iPhone. -->
        <template v-if="calls.on && !elsewhere">
          <div v-for="t in s.troubles.map(troubleWords)" :key="t.title" class="flex items-start gap-2.5 px-4 pt-3 pb-3.5 text-[13px]" role="status">
            <CircleAlert :size="16" class="mt-0.5 shrink-0 text-warning" />
            <div class="min-w-0 flex-1">
              <p class="leading-5 font-medium text-ink">{{ t.title }}</p>
              <p v-for="(b, i) in t.body" :key="b" :class="['leading-[1.45] text-pretty text-muted', i ? 'mt-2' : 'mt-0.5']">{{ b }}</p>
              <p v-if="t.path" class="mt-1 flex flex-wrap items-center gap-x-1 gap-y-0.5 leading-5 font-medium text-ink">
                <template v-for="(p, i) in t.path" :key="p"><ChevronRight v-if="i" :size="13" class="text-muted" />{{ p }}</template>
              </p>
              <div class="mt-2.5 flex flex-wrap items-center gap-x-3 gap-y-1.5 text-[12px] text-muted">
                <button class="btn-secondary btn-sm" @click="tug.openWindowsSettings(t.opens)">{{ t.button }}</button>
                {{ t.after }}
              </div>
            </div>
          </div>
        </template>

        <SettingsRow v-if="!card && s.helper.old" label="A newer Pickup Calls is ready" description="It takes a moment, and Windows asks once more.">
          <button class="btn-secondary btn-sm" :disabled="calls.updating" @click="pressed(pc, calls.update)">
            <LoaderCircle v-if="calls.updating" :size="13" class="animate-spin motion-reduce:animate-none" />
            {{ calls.updating ? "Updating…" : "Update" }}
          </button>
        </SettingsRow>

        <SettingsRow label="Pause this PC's music when it rings">
          <SettingsSwitch :model-value="tug.settings.pauseMediaOnCall" label="Pause this PC's music when it rings" @update:model-value="tug.setSetting('pauseMediaOnCall', $event)" />
        </SettingsRow>
      </SettingsGroup>
    </div>

    <div ref="yours" class="mt-6">
      <SettingsGroup title="Your CRM" :note="crm ? `Pickup shows who's calling from ${crm.name} and saves your calls and notes there. When you press Record on a call, the recording goes there too. ${crm.name} can also start a call for you.` : undefined">
        <div v-if="crm" class="flex min-h-11 items-center gap-4 px-4 py-2">
          <Check v-if="crm.running" :size="16" class="-mr-1 shrink-0 text-success" />
          <Clock v-else :size="16" class="-mr-1 shrink-0 text-warning" />
          <div class="min-w-0 flex-1">
            <p class="text-[13px] text-ink">{{ crm.running ? `Connected to ${crm.name}` : `${crm.name} isn't running right now` }}</p>
            <p class="text-[12px] leading-snug wrap-anywhere text-muted">{{ crm.running ? crm.address : waitingWords(crm.waiting) }}</p>
          </div>
          <button class="btn-secondary btn-sm shrink-0" @click="pressed(yours, calls.disconnect)">Disconnect</button>
        </div>
        <div v-else class="px-4 pt-2.5 pb-3.5">
          <p class="text-[13px] text-ink">Connect your CRM</p>
          <p class="text-[12px] leading-snug text-muted">If the program you keep your customers in runs on this PC, Pickup can show who's calling from it, save your calls and notes there, and record a call when you press Record.</p>
          <label class="mt-3 mb-1.5 block text-[12px] leading-4 font-medium text-muted" for="crm-address">Its address on this PC</label>
          <form class="flex gap-2" @submit.prevent="pressed(yours, calls.connect)">
            <input
              id="crm-address"
              v-model="calls.address"
              :class="['input min-w-0 read-only:text-muted', calls.wrong && 'border-error!']"
              placeholder="http://127.0.0.1:8765"
              spellcheck="false"
              autocomplete="off"
              :readonly="calls.checking"
              :aria-invalid="calls.wrong ? true : undefined"
              :aria-describedby="calls.wrong ? 'crm-address-wrong' : undefined"
              @input="calls.wrong = null"
            />
            <button class="btn-secondary shrink-0" :disabled="calls.checking || !calls.address.trim()">
              <LoaderCircle v-if="calls.checking" :size="13" class="animate-spin motion-reduce:animate-none" />
              {{ calls.checking ? "Checking…" : "Connect" }}
            </button>
          </form>
          <p v-if="calls.wrong" id="crm-address-wrong" class="mt-2 flex gap-2 text-[13px] leading-snug text-pretty text-body" role="alert">
            <CircleAlert :size="16" class="mt-px shrink-0 text-error" /><span>{{ calls.wrong }}</span>
          </p>
          <button v-if="REPO" class="mt-3 inline-flex items-center gap-1 text-[13px] font-medium text-primary-ink hover:underline" @click="tug.openUrl(`${REPO}/blob/main/docs/CRM.md`)">
            How to connect your own <ArrowUpRight :size="14" />
          </button>
        </div>
      </SettingsGroup>
    </div>
  </div>
</template>

<style scoped>
.come {
  animation: come 0.24s cubic-bezier(0.22, 1, 0.36, 1);
}
@keyframes come {
  from {
    opacity: 0;
    transform: translateY(4px);
  }
}
@media (prefers-reduced-motion: reduce) {
  .come {
    animation: none;
  }
}
</style>
