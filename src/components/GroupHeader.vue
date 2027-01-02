<script setup lang="ts">
// The top of a group: what it's called, which is typed right there, and who is in it.
import { computed, nextTick, onUnmounted, ref, watch } from "vue";
import { Info, MessageSquare, Pencil, Phone, UserRound, Users } from "lucide-vue-next";
import { firstName, formatAddress, groupTitle, isNameless } from "../lib/format";
import { groupFaces, memberAddress, memberName, peopleCount, peopleLine } from "../lib/groups";
import { useTugStore } from "../stores/tug";
import type { TextGroup } from "../types/protocol";
import AppAvatar from "./AppAvatar.vue";
import GroupAvatar from "./GroupAvatar.vue";
import GroupTitle from "./GroupTitle.vue";
import HeaderSheet from "./HeaderSheet.vue";

const props = defineProps<{ group: TextGroup }>();
/** Its name is being typed. */
const naming = defineModel<boolean>("naming", { default: false });
const emit = defineEmits<{ person: [address: string, name: string] }>();

const tug = useTugStore();
const title = computed(() => groupTitle(props.group.title));
const people = ref(false);

// ---- The name it has in Messages: without it Pickup can't find it on the iPhone ----
const input = ref<HTMLInputElement | null>(null);
const typed = ref("");
/** That name is another group's already. */
const taken = ref("");
const busy = ref(false);
watch(
  naming,
  async (on) => {
    if (!on) return;
    people.value = false;
    typed.value = props.group.name ?? "";
    taken.value = "";
    await nextTick();
    input.value?.focus();
    input.value?.select();
  },
  { immediate: true },
);
async function keep(together = false) {
  const name = typed.value.trim();
  if (busy.value || !naming.value) return;
  // Nothing typed, nothing changed, or left with a name that can't be had.
  if (!name || name === props.group.name || (!together && name === taken.value)) return void (naming.value = false);
  busy.value = true;
  const how = await tug.nameTextGroup(props.group.id, name, together);
  busy.value = false;
  if (how === "ok") naming.value = false;
  else if (how === "taken") {
    taken.value = name;
    input.value?.focus();
  }
}
/** A press elsewhere keeps it, but not one on what belongs to the name. */
function left(e: FocusEvent) {
  if (!(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null)) void keep();
}

// ---- Looking on the iPhone who else is in it. Somebody new just shows in the list. ----
const looking = ref(false);
const found = ref<string | null>(null);
let foundTimer: number | undefined;
onUnmounted(() => window.clearTimeout(foundTimer));
async function look() {
  window.clearTimeout(foundTimer);
  found.value = null;
  looking.value = true;
  found.value = await tug.readTextGroup(props.group.id);
  looking.value = false;
  if (found.value === "Nobody new.") foundTimer = window.setTimeout(() => (found.value = null), 4000);
}

const members = computed(() =>
  props.group.members.map((m) => {
    const [name, address] = [memberName(m), memberAddress(m)];
    const nameless = isNameless(name) || name === (address && formatAddress(address));
    return { who: m.who, name, address, call: nameless ? "this number" : firstName(name), small: nameless ? "Not in your contacts" : address ? formatAddress(address) : "" };
  }),
);
</script>

<template>
  <header class="bar px-4">
    <!-- The way back to the list, in a narrow window. -->
    <slot />
    <GroupAvatar :faces="groupFaces(group)" :photo="tug.contactPhoto" size="sm" />
    <form v-if="naming" class="min-w-0 flex-1" @submit.prevent="keep()" @focusout="left" @keydown.esc.stop="naming = false">
      <div class="flex items-center gap-1.5">
        <input
          ref="input"
          v-model="typed"
          class="input preview-private h-7 max-w-[360px] min-w-0 flex-1 px-[9px] font-medium placeholder:font-normal"
          aria-label="Group name"
          placeholder="Its name in Messages"
          maxlength="60"
          autocomplete="off"
          spellcheck="false"
        />
        <button type="submit" class="btn-secondary h-7 rounded-md px-2.5" :disabled="busy">Save</button>
      </div>
      <p v-if="taken && taken === typed.trim()" class="flex h-4 items-center gap-1 text-[12px] leading-4 text-muted" role="status">
        You already have a group with that name.
        <button type="button" class="rounded px-1 font-medium text-primary-ink hover:bg-surface-card" :disabled="busy" @click="keep(true)">Put them together</button>
      </p>
      <p v-else class="truncate text-[12px] leading-4 text-muted">Use the name it has in Messages, so Pickup can find it on your iPhone.</p>
    </form>
    <div v-else class="min-w-0 flex-1">
      <div class="flex min-w-0 items-center gap-1">
        <h2 class="headline preview-private min-w-0 text-[14px] leading-5"><GroupTitle :title="title" /></h2>
        <button v-if="group.name" class="btn-icon size-6" title="Rename" aria-label="Rename this group" @click="naming = true"><Pencil :size="13" /></button>
        <button
          v-else
          class="ml-0.5 inline-flex h-6 shrink-0 items-center gap-[5px] rounded-md px-2 text-[12px] font-medium whitespace-nowrap text-primary-ink hover:bg-surface-card"
          @click="naming = true"
        >
          <Pencil :size="12" /> Name this group
        </button>
      </div>
      <p class="preview-private truncate text-[12px] leading-4 text-muted tabular-nums" :title="peopleLine(group)">{{ peopleLine(group) }}</p>
    </div>
    <button
      data-sheet
      class="btn-icon size-8 text-ink aria-expanded:bg-surface-card"
      :aria-expanded="people"
      title="People in this group"
      aria-label="People in this group"
      @click="((people = !people), (naming = false))"
    >
      <Users :size="17" />
    </button>
  </header>

  <HeaderSheet v-if="people" :title="peopleCount(group)" label="People in this group" @close="people = false">
    <ul>
      <li v-for="m in members" :key="m.who" class="flex min-h-12 items-center gap-2.5 pr-0.5 pl-2">
        <AppAvatar app-id="com.apple.MobileSMS" :label="m.name" :photo-key="m.address ?? undefined" person size="sm" />
        <span class="preview-private min-w-0 flex-1">
          <span class="block truncate text-[14px] leading-5 font-medium text-ink">{{ m.name }}</span>
          <span v-if="m.small" class="block text-[12px] leading-4 text-muted tabular-nums">{{ m.small }}</span>
        </span>
        <template v-if="m.address">
          <button class="btn-icon size-8" :title="`Text only ${m.call}`" :aria-label="`Text only ${m.call}`" @click="emit('person', m.address, m.name)">
            <MessageSquare :size="16" />
          </button>
          <button
            v-if="tug.canDial"
            class="btn-icon size-8"
            :title="`Call ${m.call}`"
            :aria-label="`Call ${m.call}`"
            :disabled="tug.calling !== null"
            @click="tug.call(m.address, m.name)"
          >
            <Phone :size="16" />
          </button>
        </template>
      </li>
      <li class="flex min-h-12 items-center gap-2.5 pl-2">
        <span class="grid size-8 place-items-center rounded-full bg-surface-strong text-ink" aria-hidden="true"><UserRound :size="16" /></span>
        <span class="text-[14px] font-medium text-ink">You</span>
      </li>
    </ul>
    <div class="mx-0.5 mt-1.5 flex gap-2 rounded-xl bg-surface-soft p-2.5 text-[12px] leading-[18px] text-muted">
      <Info :size="14" class="mt-0.5 shrink-0" />
      <div>
        <p class="text-pretty">Pickup learns who is in a group as they write. Someone who hasn't written yet isn't listed here, but still gets what you send.</p>
        <button v-if="group.name && tug.groupsAnswerable" class="btn-secondary btn-sm mt-2" :disabled="looking" @click="look">
          {{ looking ? "Looking…" : "Look on iPhone" }}
        </button>
        <p v-if="found" class="mt-1.5 text-pretty" role="status">{{ found }}</p>
      </div>
    </div>
  </HeaderSheet>
</template>
