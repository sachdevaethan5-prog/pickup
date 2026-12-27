<script setup lang="ts">
// The reply box under a conversation. Its own component so a keystroke re-renders just this, not
// the conversation above it. The drafts (one per conversation) stay with MessageThreads, which
// sends; this only shows and edits the one for `draftKey`.
import { computed } from "vue";
import { ArrowUp, Clock } from "lucide-vue-next";
import TimeMenu from "./TimeMenu.vue";
import { useEmojiTyping } from "../lib/emojiTyping";
import { useTugStore } from "../stores/tug";

const props = defineProps<{
  /** Every conversation's draft, by conversation key (reactive; read here, written by the parent). */
  drafts: ReadonlyMap<string, string>;
  draftKey: string;
  placeholder: string;
  /** A send is under way, or there's no number to send to yet. */
  blocked: boolean;
  /** To a group: everyone in it gets it. No Send later, as nobody may be there then to unlock the iPhone. */
  everyone?: string;
}>();
const emit = defineEmits<{ update: [text: string]; send: []; schedule: [at: number, label: string] }>();

const text = computed({
  get: () => props.drafts.get(props.draftKey) ?? "",
  set: (value: string) => emit("update", value),
});

const tug = useTugStore();
const emoji = useEmojiTyping(() => tug.settings.emojiShortcuts);

/** An emoticon right at the end has nothing typed after it: it's finished when the text goes. */
function finish() {
  const done = emoji.finishForSend(text.value);
  if (done !== text.value) text.value = done;
}

function send() {
  finish();
  emit("send");
}

function onKey(e: KeyboardEvent) {
  if (emoji.onKeydown(e)) return;
  if (e.key === "Enter" && !e.shiftKey) {
    e.preventDefault();
    send();
  }
}
</script>

<template>
  <form class="flex items-end gap-1.5" @submit.prevent="send">
    <textarea
      v-model="text"
      rows="1"
      class="input field-sizing-content h-auto max-h-32 min-h-9 resize-none rounded-[18px] px-3.5 py-[7px] leading-snug placeholder:truncate"
      :placeholder="placeholder"
      :aria-label="everyone ? `Text everyone in ${everyone}` : placeholder"
      @keydown="onKey"
      @input="emoji.onInput"
    />
    <TimeMenu
      v-if="!everyone"
      heading="Send later"
      title="Send later"
      up
      :disabled="!text.trim() || blocked"
      button-class="btn-icon size-9 rounded-full"
      @pick="(at, label) => (finish(), emit('schedule', at, label))"
    >
      <template #button><Clock :size="18" /></template>
    </TimeMenu>
    <button type="submit" class="btn-primary size-9 shrink-0 rounded-full px-0" :disabled="!text.trim() || blocked" :aria-label="everyone ? 'Send to everyone' : 'Send'" :title="everyone ? 'Send to everyone' : 'Send (Enter)'">
      <ArrowUp :size="18" stroke-width="2.5" />
    </button>
  </form>
</template>
