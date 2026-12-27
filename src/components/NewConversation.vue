<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { Info, Phone, Search, X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useFocusTrap } from "../lib/focusTrap";
import { formatAddress, groupConversations } from "../lib/format";
import { contactRecipients, recentRecipients, recipientOptions, type Recipient } from "../lib/recipients";
import AppAvatar from "./AppAvatar.vue";

const tug = useTugStore();
const query = ref("");
const input = ref<HTMLInputElement | null>(null);
const list = ref<HTMLElement | null>(null);
const active = ref(0);
const root = ref<HTMLElement | null>(null);
// Esc closes from anywhere in the dialog, not only from the search box.
useFocusTrap(root, () => close());

onMounted(async () => {
  await nextTick();
  input.value?.focus();
});

type Option = Recipient;

// The people you text first, then your contacts, or a typed number (lib/recipients; the quick text
// composer lists the same).
const recent = computed(() =>
  recentRecipients(groupConversations(tug.notifications, tug.messages, tug.contacts), (c) => tug.isKnown(c)),
);
const contacts = computed(() => contactRecipients(tug.contacts));
const options = computed<Option[]>(() => recipientOptions(query.value, recent.value, contacts.value));

watch(query, () => (active.value = 0));

function close() {
  tug.pickerOpen = false;
}

function callFromPicker(o: Option) {
  close();
  void tug.call(o.address, o.name);
}

function pick(o: Option | undefined) {
  if (!o) return;
  tug.startConversation(o.address, o.name);
  close();
}

async function move(delta: number) {
  const n = options.value.length;
  if (!n) return;
  active.value = (active.value + delta + n) % n;
  await nextTick();
  list.value?.querySelector<HTMLElement>(`[data-index="${active.value}"]`)?.scrollIntoView({ block: "nearest" });
}

function onKey(e: KeyboardEvent) {
  if (e.key === "ArrowDown") void move(1);
  else if (e.key === "ArrowUp") void move(-1);
  else if (e.key === "Enter") pick(options.value[active.value]);
  else if (e.key === "Escape") close();
  else return;
  e.preventDefault();
}

const showHeader = (i: number) => i === 0 || options.value[i].section !== options.value[i - 1].section;
const sectionLabel = (s: Option["section"]) => ({ Recent: "Recent", Contacts: "All contacts", Number: "Text a number" })[s];
</script>

<template>
  <div class="fixed inset-0 z-50 flex items-start justify-center bg-scrim px-6" @click.self="close">
    <div
      ref="root"
      role="dialog"
      aria-modal="true"
      aria-label="New message"
      class="flex max-h-[70vh] sheet animate-hang-in w-full max-w-[480px] flex-col overflow-hidden"
    >
      <header class="flex items-center justify-between px-5 pt-3 pb-2">
        <h2 class="headline text-[14px]">New message</h2>
        <button class="btn-icon" aria-label="Close" @click="close">
          <X :size="16" />
        </button>
      </header>

      <div class="px-5 pb-3">
        <div class="relative">
          <Search :size="16" class="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-muted" />
          <input
            ref="input"
            v-model="query"
            class="input h-10 pl-9"
            placeholder="Name or phone number"
            spellcheck="false"
            autocomplete="off"
            @keydown="onKey"
          />
        </div>
      </div>

      <p v-if="tug.contacts.length === 0" class="mx-5 mb-2 flex gap-2 rounded-lg bg-surface-soft px-3 py-2 text-[12px] text-muted">
        <Info :size="13" class="mt-0.5 shrink-0" />
        {{
          tug.status.contactsError ??
          "Turn on Sync Contacts for this PC on your iPhone to see names here. A number works too."
        }}
      </p>

      <ul ref="list" class="min-h-0 flex-1 overflow-y-auto border-t border-hairline-soft px-2 py-2">
        <template v-for="(o, i) in options" :key="o.key">
          <li v-if="showHeader(i)" class="caption px-3 pt-3 pb-1 text-muted">{{ sectionLabel(o.section) }}</li>
          <li :class="['flex items-center rounded-lg', i === active ? 'bg-surface-card' : '']" @mousemove="active = i">
            <button :data-index="i" class="flex min-w-0 flex-1 items-center gap-3 px-3 py-2 text-left" @click="pick(o)">
              <AppAvatar app-id="com.apple.MobileSMS" :label="o.name" person size="sm" />
              <span class="min-w-0 flex-1">
                <span class="block truncate text-[14px] font-medium text-ink">{{ o.name }}</span>
                <span class="block truncate text-[12px] text-muted tabular-nums">{{ formatAddress(o.address) }}</span>
              </span>
            </button>
            <!-- Only when this PC can call (Settings › Calls). -->
            <button
              v-if="tug.canDial && !o.address.includes('@')"
              class="btn-icon mr-2 hover:bg-surface-strong"
              :aria-label="`Call ${o.name}`"
              :title="`Call ${o.name} on your iPhone (experimental)`"
              :disabled="tug.calling !== null"
              @click="callFromPicker(o)"
            >
              <Phone :size="15" />
            </button>
          </li>
        </template>
        <li v-if="query && options.length === 0" class="px-3 py-6 text-center text-[13px] text-muted">
          Nobody called “{{ query }}”. You can type a full number.
        </li>
      </ul>

    </div>
  </div>
</template>
