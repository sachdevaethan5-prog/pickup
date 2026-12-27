<script setup lang="ts">
// Settings › Voice typing: on/off, the hold-to-talk shortcut, the language, the speech
// engine (Basic, Accurate or Most accurate, the last two with a one-time download that starts by
// itself), the person's own words (contacts' names and a personal dictionary), the space the
// models take, and what to do if Windows is in the way. Words from lib/voice; state from
// stores/voice.
import { computed, onMounted, ref } from "vue";
import { CircleAlert, Pencil, X } from "lucide-vue-next";
import { useVoiceStore } from "../stores/voice";
import { hotkeyLabel } from "../lib/codeFill";
import {
  SPOKEN_LANGUAGES,
  VOICE_COMMANDS,
  VOICE_HOTKEYS,
  dictionaryEntry,
  engineOptions,
  languageName,
  modelLines,
  modelsDiskUsed,
  phoneMicNote,
  sizeLabel,
  spokenLanguageNote,
  voiceHotkeyAlternatives,
  type ModelLine,
} from "../lib/voice";
import type { VoiceEngine } from "../types/protocol";
import SettingsGroup from "./SettingsGroup.vue";
import SettingsRow from "./SettingsRow.vue";
import SettingsSwitch from "./SettingsSwitch.vue";

const voice = useVoiceStore();

const enabled = computed({ get: () => voice.enabled, set: (v) => void voice.set({ enabled: v }) });
const keys = computed({ get: () => voice.keys, set: (v) => void voice.set({ keys: v }) });
const language = computed({
  get: () => voice.status?.language ?? "",
  set: (v) => void voice.set({ language: v || null }),
});
const languages = computed(() => voice.status?.languages ?? []);
const currentLanguage = computed(() => languageName(voice.status));

const engine = computed<VoiceEngine>({
  get: () => voice.status?.engine ?? "accurate",
  set: (v) => void voice.setEngine(v),
});
const spoken = computed({
  get: () => voice.status?.spokenLanguage ?? "auto",
  set: (v) => void voice.setSpokenLanguage(v),
});
const contactHints = computed({
  get: () => voice.status?.contactHints ?? true,
  set: (v) => void voice.setContactHints(v),
});
const options = computed(() => (voice.status ? engineOptions(voice.status) : []));
const lines = computed(() => (voice.status ? modelLines(voice.status) : []));
const diskUsed = computed(() => (voice.status ? modelsDiskUsed(voice.status) : 0));
const micNote = computed(() => phoneMicNote(voice.status));
// Without the two extra engines in the build there is nothing to pick, and Windows' own doesn't use
// the person's words.
const hasEngines = computed(() => voice.status?.accurateInBuild ?? false);
const note = computed(() => {
  const about = "Hold the shortcut, talk, let go. It types wherever you're typing, and your voice never leaves this PC.";
  return micNote.value && !hasEngines.value ? `${about} ${micNote.value}` : about;
});

function runLineAction(l: ModelLine) {
  if (l.action === "cancel") void voice.cancelDownload(l.model);
  else if (l.action === "download" || l.action === "resume") void voice.downloadModel(l.model);
}

// Deleting the models asks once more, in place.
const confirmDelete = ref(false);
async function deleteModels() {
  confirmDelete.value = false;
  await voice.deleteModels();
}

// The personal dictionary: add, edit (the word goes back into the box) and remove.
const draft = ref("");
const editing = ref<string | null>(null);
const wordBox = ref<HTMLInputElement | null>(null);
const wordProblem = ref<string | null>(null);
async function saveWord() {
  const words = voice.dictionary;
  const checked = dictionaryEntry(draft.value, words, editing.value);
  if ("problem" in checked) {
    wordProblem.value = checked.problem;
    return;
  }
  const next = editing.value ? words.map((w) => (w === editing.value ? checked.word : w)) : [...words, checked.word];
  const saved = await voice.saveDictionary(next);
  // The backend tidies entries (emoji and other symbols go); say so if it couldn't use this one.
  if (!saved.some((w) => w.toLowerCase() === checked.word.toLowerCase().replace(/[^\p{L}\p{N}\s'.+#&-]/gu, "").trim())) {
    wordProblem.value = "Pickup couldn't use that one. Try letters and numbers.";
    return;
  }
  draft.value = "";
  editing.value = null;
  wordProblem.value = null;
}
function editWord(word: string) {
  editing.value = word;
  draft.value = word;
  wordProblem.value = null;
  wordBox.value?.focus();
}
function cancelEdit() {
  editing.value = null;
  draft.value = "";
  wordProblem.value = null;
}
async function removeWord(word: string) {
  if (editing.value === word) cancelEdit();
  await voice.saveDictionary(voice.dictionary.filter((w) => w !== word));
}

// The installed languages, a fresh look at the microphone and the dictionary, each time Settings opens.
onMounted(() => {
  void voice.refresh();
  void voice.loadDictionary();
});
</script>

<template>
  <div>
    <SettingsGroup :note="note">
      <SettingsRow label="Voice typing"><SettingsSwitch v-model="enabled" label="Voice typing" /></SettingsRow>
      <template v-if="voice.enabled">
        <SettingsRow label="Hold to talk">
          <select v-model="keys" class="select" aria-label="Hold to talk">
            <option v-for="h in VOICE_HOTKEYS" :key="h" :value="h">{{ hotkeyLabel(h) }}</option>
          </select>
        </SettingsRow>
        <SettingsRow v-if="languages.length > 1 || currentLanguage" label="Language">
          <select v-if="languages.length > 1" v-model="language" class="select" aria-label="Language">
            <option v-for="l in languages" :key="l.id" :value="l.id">{{ l.name }}</option>
          </select>
          <span v-else class="text-[13px] text-muted">{{ currentLanguage }}</span>
        </SettingsRow>
      </template>
      <div v-if="voice.problem" class="flex items-start gap-2.5 px-4 py-3 text-[13px]" role="alert">
        <CircleAlert :size="16" class="mt-0.5 shrink-0 text-error" />
        <div class="min-w-0 flex-1">
          <p class="text-ink">{{ voice.problem.title }}</p>
          <p class="mt-0.5 text-muted">{{ voice.problem.body }}</p>
          <div v-if="voice.problem.kind === 'inUse'" class="mt-2 flex flex-wrap gap-1.5">
            <button v-for="h in voiceHotkeyAlternatives(voice.keys)" :key="h" class="btn-secondary btn-sm" :aria-label="`Use ${hotkeyLabel(h)}`" @click="keys = h">
              {{ hotkeyLabel(h) }}
            </button>
          </div>
        </div>
        <button v-if="voice.problem.button" class="btn-secondary btn-sm shrink-0" @click="voice.openFix()">{{ voice.problem.button }}</button>
      </div>
    </SettingsGroup>

    <template v-if="voice.enabled">
      <SettingsGroup v-if="hasEngines" title="Speech engine" :note="micNote ?? undefined">
        <div role="radiogroup" aria-label="Speech engine" class="divide-y divide-hairline">
          <label v-for="o in options" :key="o.id" class="flex min-h-11 items-center gap-4 px-4 py-2">
            <span class="min-w-0 flex-1">
              <span class="block text-[13px] text-ink">{{ o.label }}</span>
              <span class="block text-[12px] leading-snug text-muted">{{ o.detail }}</span>
            </span>
            <input v-model="engine" type="radio" name="voice-engine" :value="o.id" class="size-4 shrink-0 accent-on" />
          </label>
        </div>
        <SettingsRow v-if="engine === 'mostAccurate'" label="Listens in" :description="spokenLanguageNote(spoken)">
          <select v-model="spoken" class="select" aria-label="Most accurate listens in">
            <option v-for="l in SPOKEN_LANGUAGES" :key="l.code" :value="l.code">{{ l.name }}</option>
          </select>
        </SettingsRow>
        <div v-for="l in lines" :key="`${l.model}-${l.action}`" class="px-4 py-2.5" role="status" aria-live="polite">
          <div class="flex items-center gap-3">
            <p class="min-w-0 flex-1 text-[13px]" :class="l.error ? 'text-error' : 'text-body'">{{ l.text }}</p>
            <button v-if="l.action" class="btn-secondary btn-sm shrink-0" @click="runLineAction(l)">{{ l.actionLabel }}</button>
          </div>
          <div
            v-if="l.progress"
            class="mt-2 h-1 overflow-hidden rounded-full bg-surface-strong"
            role="progressbar"
            aria-label="Speech model download"
            :aria-valuenow="l.percent"
            aria-valuemin="0"
            aria-valuemax="100"
          >
            <div class="h-full bg-on" :style="{ width: `${l.percent}%` }" />
          </div>
        </div>
      </SettingsGroup>

      <!-- The person's own words: Accurate and Most accurate spell these their way. All on this PC. -->
      <SettingsGroup v-if="hasEngines" title="Your words" note="Accurate and Most accurate spell these your way. They stay on this PC.">
        <SettingsRow label="Names from your contacts"><SettingsSwitch v-model="contactHints" label="Names from your contacts" /></SettingsRow>
        <div v-for="w in voice.dictionary" :key="w" class="flex h-11 items-center gap-1 pr-3 pl-4">
          <span :class="['min-w-0 flex-1 truncate text-[13px]', editing === w ? 'text-muted' : 'text-ink']">{{ w }}</span>
          <button type="button" class="btn-icon" :aria-label="`Change ${w}`" title="Change" @click="editWord(w)"><Pencil :size="14" /></button>
          <button type="button" class="btn-icon" :aria-label="`Remove ${w}`" title="Remove" @click="removeWord(w)"><X :size="15" /></button>
        </div>
        <form class="flex items-center gap-2 p-2" @submit.prevent="saveWord">
          <input
            ref="wordBox"
            v-model="draft"
            class="input min-w-0 flex-1"
            :placeholder="editing ? 'Change the word' : 'Add a word or a name'"
            :aria-label="editing ? `Change ${editing}` : 'Add a word or a name'"
            maxlength="60"
            @keydown.esc.prevent="cancelEdit"
          />
          <button type="submit" class="btn-secondary">{{ editing ? "Save" : "Add" }}</button>
          <button v-if="editing" type="button" class="btn-secondary" @click="cancelEdit">Cancel</button>
        </form>
        <p v-if="wordProblem" class="px-4 py-2 text-[12px] text-error" role="alert">{{ wordProblem }}</p>
      </SettingsGroup>

      <SettingsGroup
        title="Things you can say"
        note="Pascal, kebab and constant case work too. “New line” only starts one in Notepad, WordPad, Word, Outlook, OneNote, Teams, Slack and Discord. Anywhere else it's a space, so nothing gets sent or run by itself. Commands are in English."
      >
        <SettingsRow v-for="c in VOICE_COMMANDS" :key="c.say" :label="`“${c.say}”`">
          <span class="font-mono text-[12px] text-muted">{{ c.types }}</span>
        </SettingsRow>
      </SettingsGroup>
    </template>

    <!-- The space the models take, whether voice typing is on or not, with a way to get it back. -->
    <SettingsGroup v-if="diskUsed > 0" :note="confirmDelete && hasEngines ? 'Pickup uses Basic until you download one again.' : undefined">
      <SettingsRow label="Downloaded speech models" :description="sizeLabel(diskUsed)">
        <span v-if="confirmDelete" class="flex gap-2">
          <button class="btn-secondary btn-sm" @click="confirmDelete = false">Keep</button>
          <button class="btn-secondary btn-sm text-error" @click="deleteModels">Delete</button>
        </span>
        <button v-else class="btn-secondary btn-sm" @click="confirmDelete = true">Delete</button>
      </SettingsRow>
    </SettingsGroup>
  </div>
</template>
