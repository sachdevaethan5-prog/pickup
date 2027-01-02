<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, reactive, ref, watch } from "vue";
import { ChevronLeft, ChevronRight, History, Image, Info, LoaderCircle, Lock, Phone, RotateCcw, ShieldQuestionMark, SquarePen, Users, X } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { useScheduledTextsStore } from "../stores/scheduledTexts";
import { useBackupStore } from "../stores/backup";
import { backupLabel, isImported, photoHint } from "../lib/backupImport";
import { api } from "../lib/ipc";
import MessageAttachments from "./MessageAttachments.vue";
import { replyUnavailable } from "../lib/availability";
import { cleanName, clockTime, formatAddress, groupConversations, threadKey, type Conversation, type ConversationItem } from "../lib/format";
import { shouldStickToBottom } from "../lib/scroll";
import { TWO, useNarrowerThan } from "../lib/layout";
import { reuseUnchanged, sameConversation, sameItems } from "../lib/stableList";
import { olderWindowStart, REVEAL_PX, startIncluding, windowStart } from "../lib/threadWindow";
import { spots } from "../lib/threadRuns";
import { distinguishesIMessage, itemContent, sentKind, type Shown } from "../lib/messageType";
import AppAvatar from "./AppAvatar.vue";
import EmptyState from "./EmptyState.vue";
import CodeChip from "./CodeChip.vue";
import ConversationRow from "./ConversationRow.vue";
import GroupHeader from "./GroupHeader.vue";
import GroupsWith from "./GroupsWith.vue";
import MediaChip from "./MediaChip.vue";
import MessageComposer from "./MessageComposer.vue";
import SmartReplyChips from "./SmartReplyChips.vue";
import ScheduledTexts from "./ScheduledTexts.vue";
import SmartText from "./SmartText.vue";
import { findCode } from "../lib/codes";
import { conversationReplies } from "../lib/smartReplies";
import type { SmsMessage } from "../types/protocol";

const tug = useTugStore();
const scheduled = useScheduledTextsStore();
// History brought in from an iPhone backup: conversations older than the recent page, and each
// conversation's whole history when it's opened (stores/backup).
const backup = useBackupStore();
onMounted(() => void backup.ensureLoaded());
// Regrouped on every text and notification, but kept stable: a conversation whose contents didn't
// change keeps its object, so only the rows that changed re-render (lib/stableList).
const grouped = computed<Conversation[]>((prev) =>
  reuseUnchanged(prev, groupConversations(tug.notifications, tug.messages, tug.contacts), sameConversation),
);
const convs = computed(() => {
  const list = grouped.value;
  // A conversation started with + shows (empty) until its first message exists.
  const draft = tug.composeTo;
  // Once a real conversation exists for the draft's number, the draft is done (M9).
  if (draft && !list.some((c) => c.addresses.includes(draft.address))) {
    const key = threadKey({ appId: "com.apple.MobileSMS", title: draft.name });
    if (!list.some((c) => c.key === key)) {
      const placeholder = { kind: "message", id: "draft", at: new Date(), body: "" } as unknown as ConversationItem;
      const empty: Conversation = {
        key,
        appId: "com.apple.MobileSMS",
        appLabel: "Messages",
        contact: draft.name,
        address: draft.address,
        addresses: [draft.address],
        items: [],
        latest: placeholder,
        notifications: [],
      };
      return [empty, ...list];
    }
  }
  return list;
});
// Filter unknown senders: people you don't know wait in a collapsed section at the bottom.
// The draft (always someone you chose to text) stays with your conversations.
const sections = computed<{ known: Conversation[]; unknown: Conversation[] }>((prev) => {
  const known: Conversation[] = [];
  const unknown: Conversation[] = [];
  for (const c of convs.value) (c.items.length === 0 || tug.isKnown(c) ? known : unknown).push(c);
  // Unchanged lists: hand back the same object, so nothing that reads them re-renders.
  return prev && sameItems(prev.known, known) && sameItems(prev.unknown, unknown) ? prev : { known, unknown };
});
// The open conversation lives in the store so the Feed can open one directly. With nothing
// chosen, the newest *known* one opens: opening reads it, and that shouldn't happen to spam.
// In a narrow window there is room for the list or a conversation, not both: nothing opens until
// one is chosen (so nothing is read behind the list), and Back puts the list there again.
const onePane = useNarrowerThan(TWO);
const selected = computed(
  () => convs.value.find((c) => c.key === tug.selectedThread) ?? (onePane.value ? null : sections.value.known[0]) ?? null,
);
function back() {
  tug.composeTo = null;
  tug.selectedThread = null;
}
watch(() => selected.value?.key ?? null, (key) => (tug.shownThread = key), { immediate: true });
const selectedUnknown = computed(() => !!selected.value && sections.value.unknown.some((c) => c.key === selected.value!.key));
// Opening a conversation brings its whole history in (the window keeps only recent texts).
watch(
  () => selected.value?.key,
  () => {
    if (selected.value) void backup.loadHistory(selected.value);
  },
  { immediate: true },
);
// Collapsed until asked for; opening one from the Feed or search expands it so it's visible.
const showUnknown = ref(false);
watch(selectedUnknown, (u) => u && (showUnknown.value = true), { immediate: true });
const unknownNew = computed(() => sections.value.unknown.reduce((n, c) => n + tug.newCount(c.key, c.notifications), 0));

function select(key: string) {
  tug.composeTo = null;
  tug.selectedThread = key;
  tug.markSeen(key);
}

// The conversation on screen counts as seen (in tug only), including the newest one Messages
// opens without a choice — but only while someone can see it: the window shown and focused, and
// nothing covering it (e.g. the New message picker, Ctrl+N). Hidden in the tray, a new text stays
// unread (tray, taskbar dot); coming back to the window marks the one on screen then.
watch(
  () => [selected.value?.key, selected.value?.notifications.length, tug.canSee] as const,
  ([key]) => {
    if (key && tug.view === "messages" && tug.canSee && tug.newCount(key, selected.value!.notifications)) {
      tug.markSeen(key);
    }
  },
  { immediate: true },
);

// The conversation on screen: clear it on the phone (and so the Feed) on open, when new texts land
// in it, and when you come back to it. Its texts aren't marked read there (viewConversation). That
// includes the newest one Messages shows by default (a deliberate choice). Clearing the phone can't
// be undone, so only while you can actually see it: the window is shown and focused and nothing
// (search, the picker, settings, pairing) covers it (the store's canSee).
const lookingAt = (c: Conversation | null): c is Conversation =>
  !!c && c.items.length > 0 && tug.canSee && tug.view === "messages";
watch(
  () =>
    [
      selected.value?.key,
      selected.value?.items.length,
      selected.value?.notifications.length,
      tug.canSee,
      tug.selectedThread,
    ] as const,
  () => {
    const c = selected.value;
    if (!lookingAt(c)) return;
    tug.viewConversation(c.notifications);
  },
  { immediate: true },
);

// Keep the newest message in view, like any chat — but only when it's wanted. Opening a
// conversation (the key changes) jumps to the bottom so you see the latest. A new message in the
// one you're reading sticks to the bottom only if you were already there; if you've scrolled up
// into history, it stays put. The reader's position is measured here, before the DOM updates (this
// watcher runs pre-flush), so "were they at the bottom?" is asked of the content as it was.
const scroller = ref<HTMLElement | null>(null);
watch(
  () => [selected.value?.key, selected.value?.items.length] as const,
  async ([key], old) => {
    const switched = key !== old?.[0];
    const el = scroller.value;
    const stick = switched || !el || shouldStickToBottom(el.scrollTop, el.scrollHeight, el.clientHeight);
    await nextTick();
    if (stick) scroller.value?.scrollTo({ top: scroller.value.scrollHeight });
  },
  { immediate: true },
);

// The view itself can get shorter (suggested replies appear, a long draft grows): stay at the newest.
let atBottom = true;
const resized = new ResizeObserver(() => {
  if (atBottom) scroller.value?.scrollTo({ top: scroller.value.scrollHeight });
});
watch(scroller, (el) => {
  resized.disconnect();
  if (el) resized.observe(el);
});
onUnmounted(() => resized.disconnect());

// When the draft's first message lands under a different name (e.g. a typed number that
// turns out to be a contact), follow it to the real conversation instead of stranding the user.
watch(convs, (list) => {
  const draft = tug.composeTo;
  if (!draft) return;
  const real = list.find((c) => c.items.length > 0 && c.addresses.includes(draft.address));
  if (real) tug.openThread(real.key);
});

// A long conversation renders its newest items only; scrolling up near the top reveals older ones
// (lib/threadWindow). `anchor` is the oldest item on screen, set when the conversation opens.
const anchor = ref<string | null>(null);
watch(
  () => selected.value?.key,
  () => {
    const items = selected.value?.items ?? [];
    anchor.value = items[windowStart(items, null)]?.id ?? null;
  },
  { immediate: true },
);
const firstShown = computed(() => windowStart(selected.value?.items ?? [], anchor.value));
const shownItems = computed(() => (selected.value?.items ?? []).slice(firstShown.value));
let revealing = false;
async function showOlder() {
  const el = scroller.value;
  const items = selected.value?.items ?? [];
  if (!el || revealing || firstShown.value === 0) return;
  revealing = true;
  // Keep what's on screen still while rows go in above it (the browser's own anchoring is held
  // off for this one change, so the two don't both adjust).
  el.style.overflowAnchor = "none";
  const top = el.scrollTop;
  const height = el.scrollHeight;
  anchor.value = items[olderWindowStart(firstShown.value)].id;
  await nextTick();
  el.scrollTop = top + (el.scrollHeight - height);
  el.style.overflowAnchor = "";
  revealing = false;
}
function onThreadScroll() {
  const el = scroller.value;
  if (!el) return;
  atBottom = shouldStickToBottom(el.scrollTop, el.scrollHeight, el.clientHeight);
  if (el.scrollTop < REVEAL_PX) void showOlder();
}

// Arriving from search: scroll to the item and briefly highlight it.
const flashed = ref<string | null>(null);
watch(
  () => [tug.focusItem, selected.value?.key] as const,
  async ([item]) => {
    if (!item) return;
    // An older item than the window shows: reveal down to it first.
    const items = selected.value?.items ?? [];
    const start = startIncluding(firstShown.value, items.findIndex((i) => i.id === item));
    if (start !== firstShown.value) anchor.value = items[start].id;
    await nextTick();
    const el = scroller.value?.querySelector<HTMLElement>(`[data-item="${item}"]`);
    if (!el) return;
    el.scrollIntoView({ block: "center" });
    flashed.value = item;
    tug.focusItem = null;
    window.setTimeout(() => (flashed.value = null), 1800);
  },
  // Immediate: search usually sets the target just before this view mounts.
  { flush: "post", immediate: true },
);

const outgoing = (i: ConversationItem) => i.kind === "message" && i.m.direction === "out";
/** Who wrote it, in a group: above the first bubble of each run of theirs. */
const writer = (i: ConversationItem) =>
  selected.value?.groupId != null && i.kind === "message" && i.m.direction === "in"
    ? cleanName(i.m.contactName ?? formatAddress(i.m.address))
    : undefined;
/** Text only this one, in their own conversation. */
function openPerson(address: string, name: string) {
  const theirs = convs.value.find((c) => c.addresses.includes(address));
  if (theirs) tug.openThread(theirs.key);
  else tug.startConversation(address, name);
}
const group = computed(() => tug.textGroups.find((g) => g.id === selected.value?.groupId) ?? null);
// What a text to a group waits for is said here under it, and by the pop-up when this isn't in front.
watch(
  () => (group.value && selected.value && tug.threadInFront(selected.value.key) ? group.value.id : null),
  (id) => void api.readsGroup(id).catch(() => undefined),
  { immediate: true },
);
onUnmounted(() => void api.readsGroup(null).catch(() => undefined));
const naming = ref(false);
watch(() => selected.value?.key, () => (naming.value = false));
// Which bubbles close up into a run, and where a time heads the thread (lib/threadRuns).
const placed = computed(() => spots((selected.value?.items ?? []).map((i) => ({ at: i.at, out: outgoing(i), who: writer(i) })), firstShown.value));
// As on the iPhone, colour is only for what you sent: blue, or green to someone whose messages come
// as plain texts. The phone never says which way a sent one went, so with nothing to go on it's blue.
const distinguishes = computed(() => distinguishesIMessage(tug.messages));
const sentBubble = computed(() => {
  const theirs = (selected.value?.items ?? []).flatMap((i) => (i.kind === "message" && i.m.direction === "in" ? [i.m] : []));
  return sentKind(theirs, distinguishes.value) === "sms" ? "bg-sms text-white" : "bg-imessage text-white";
});
function bubbleClass(i: ConversationItem, last: boolean): string {
  if (outgoing(i)) return `${sentBubble.value} ${last ? "rounded-br-md" : ""}`;
  return `bg-bubble text-ink ${last ? "rounded-bl-md" : ""}`;
}
const codeIn = (i: ConversationItem) => findCode(i.body);
// What each bubble shows: words, a photo chip ("Attachment: 1 Photo"), or both (lib/messageType).
// The words go through SmartText, so links, numbers, addresses and parcel numbers in them are one
// click (lib/smartActions); a code keeps its own chip underneath.
const contents = computed(() => new Map(shownItems.value.map((i) => [i.id, itemContent(i)])));
const contentOf = (i: ConversationItem): Shown => contents.value.get(i.id) ?? itemContent(i);
// A backup's real photos and videos, shown in place of a chip.
const attachmentsOf = (i: ConversationItem) => (i.kind === "message" ? (i.m.attachments ?? []) : []);
const unsent = (i: ConversationItem) => i.kind === "message" && !!i.m.unsent;
const edited = (i: ConversationItem) => i.kind === "message" && !!i.m.edited;
// "From your iPhone backup, Oct 12": once, above the oldest history the backup brought in.
const firstImported = computed(() => selected.value?.items.find((i) => i.kind === "message" && isImported(i.m))?.id ?? null);
const importedLabel = computed(() => backupLabel(backup.imported));
// Once: why a HEIC photo shows as "Open photo" instead of the picture, and which free extension
// would show it (HEIF Image Extensions, or HEVC Video Extensions when HEIF is already there).
const shownPhotoHint = computed(() =>
  photoHint({
    heif: backup.needsHeif && !backup.heifHintDismissed,
    hevc: backup.needsHevc && !backup.hevcHintDismissed,
  }),
);
const getExtension = (url: string) => void api.openUrl(url).catch(() => undefined);
const lastSent = computed(() => selected.value?.items.filter(outgoing).at(-1)?.id);
/** A text to a group that waits for the iPhone, or that didn't go because it stayed locked. */
const onIphone = (i: ConversationItem) => (i.kind === "message" && i.m.groupId != null ? tug.groupSending[i.m.id] : undefined);
/** Only in the window in front: behind another one, the pop-up on the desktop says it. */
const waits = (i: ConversationItem) => tug.windowFocused && i.kind === "message" && i.m.status === "pending" && onIphone(i)?.now === "waiting";
/** "Unlock your iPhone to send". An app that's locked says its own. */
const waitsFor = (i: ConversationItem) => (onIphone(i)?.says ?? "").replace(/^Unlock your iPhone$/, "$& to send");
const statusLabel = (i: ConversationItem) => {
  if (i.kind !== "message" || i.m.direction !== "out") return "";
  // "Sent" goes under the newest one only; anything that needs a look always shows.
  if ((i.m.status === "accepted" || i.m.status === "sent") && i.id !== lastSent.value) return "";
  // "accepted" (the iPhone took it) and "sent" (a MAP SendingSuccess event confirmed it, when
  // live texts are working) both read as "Sent" — a send the user can trust either way.
  // "unconfirmed": the whole text went out but the phone never answered. No Retry: it may have
  // sent, and a second try could text them twice.
  const toGroup = i.m.groupId != null;
  return {
    pending: toGroup ? "Sending on your iPhone…" : "Sending…",
    accepted: toGroup ? "Sent to the group" : "Sent",
    sent: toGroup ? "Sent to the group" : "Sent",
    failed: onIphone(i)?.now === "locked" ? "Not sent. Your iPhone stayed locked." : "Not sent",
    unconfirmed: "May have sent. Check your iPhone.",
    received: "",
  }[i.m.status];
};

// Composer: replies go through the iPhone over message access (MAP).
// One draft per conversation: a shared box carried text typed to one person into another's
// conversation, where Enter would send it to the wrong person.
// Only MessageComposer reads a draft while rendering, so typing re-renders the composer alone,
// not this whole view with the conversation in it.
// They're the store's, so a reply begun in a pop-up on the desktop can wait here.
const drafts = tug.drafts;
const draftFor = (key: string) => drafts.get(key) ?? "";
const setDraftFor = tug.setDraft;
const draft = computed(() => (selected.value ? draftFor(selected.value.key) : ""));
// Typing a text gets message access open by the time it's sent (throttled in the store).
watch(draft, (text) => {
  if (text.trim()) tug.warmTexts();
});
/** By conversation: a group's takes a while, and somebody else can be written to meanwhile. */
const sending = reactive(new Set<string>());
/** Number chosen in the To: picker, per conversation (several numbers under one name). */
const chosen = ref<Record<string, string>>({});
const replyTo = computed(() => {
  const c = selected.value;
  if (!c) return null;
  const pick = chosen.value[c.key];
  return pick && c.addresses.includes(pick) ? pick : c.address;
});
const canPickNumber = computed(() => (selected.value?.addresses.length ?? 0) > 1);
const canReply = computed(
  () => (group.value ? !groupHint.value : (!!replyTo.value || canPickNumber.value) && tug.status.services.messages && !!selected.value?.addresses.length),
);
/** Why this group can only be read, and the button for it. */
const groupHint = computed<{ text: string; button?: string; press?: () => void } | null>(() => {
  if (!group.value) return null;
  if (!tug.groupsAnswerable) {
    const text = "You can read this group here. To answer in it, Pickup has to use Messages on your iPhone, and that is switched off.";
    return { text, button: "Switch it on", press: () => tug.openSettings("developer") };
  }
  if (group.value.name == null) {
    const text =
      "You can read this group here. To answer, give it the name it has in Messages. If it has none there, give it one in Messages first.";
    return { text, button: "Name this group", press: () => (naming.value = true) };
  }
  if (tug.status.connection !== "connected") return { text: "You can reply once your iPhone reconnects." };
  return null;
});
const replyHint = computed(() => {
  // Every conversation here is a Messages one (other chat apps stay in the Feed: lib/format).
  if (!selected.value) return "";
  if (groupHint.value) return groupHint.value.text;
  const unavailable = replyUnavailable(tug.status, tug.switchContext);
  if (unavailable) return unavailable;
  if (!selected.value.addresses.length) return "Pickup will learn this number when their next text arrives.";
  return "";
});

// Suggested replies to their newest text, while it's theirs (Settings › Notifications; lib/smartReplies).
// Only where the composer is: a conversation tug can't reply to gets no suggestions either.
const suggestions = computed(() =>
  canReply.value
    ? conversationReplies(selected.value, tug.replyOptions)
    : [],
);

// A suggestion sends exactly like typing it and pressing Enter (same Sending…, Not sent with Retry).
async function send(text = draft.value) {
  const conv = selected.value;
  const to = replyTo.value;
  if (!conv || (!to && conv.groupId == null) || !text.trim() || sending.has(conv.key)) return;
  // Keyed by the conversation it was typed in, even if another is opened while it sends.
  const key = conv.key;
  sending.add(key);
  // A suggestion answers what's there now, a draft what was there when it was begun.
  const newest = conv.items.filter((i) => i.kind === "message" && i.m.direction === "in").at(-1);
  const about = text === draftFor(key) ? tug.answering.get(key) : newest?.kind === "message" ? newest.m.id : undefined;
  if (text === draftFor(key)) setDraftFor(key, "");
  const result = conv.groupId != null ? await tug.sendToGroup(conv.groupId, text) : await tug.sendMessage(to!, text, about ?? null);
  // Only when nothing was recorded: a failed send already shows as "Not sent" with Retry, and
  // putting the text back too invited sending it twice.
  // Still the same answer: refused as a group's, it stays refused until a new text is begun.
  if (result === "error" && !draftFor(key)) {
    drafts.set(key, text);
    if (about !== undefined) tug.answering.set(key, about);
  }
  // You've answered, so their notifications on the phone are done with; but only once the phone
  // took the text (as for a pop-up reply): a failed or unconfirmed one leaves them to come back to.
  if (result === "sent") void tug.clearItems(conv.notifications);
  sending.delete(key);
}

// A stranger's texts keep their web links as plain words (lib/smartActions): one-click links are how
// scam texts work. Everything else in them still acts.
const linksOk = computed(() => !selected.value || tug.trustsLinksFrom(selected.value));

// Send later: the draft goes into the conversation's scheduled texts (stores/scheduledTexts) and
// the box empties, as if it had been sent.
async function sendLater(at: number, label: string) {
  const conv = selected.value;
  const to = replyTo.value;
  const text = draft.value;
  if (!conv || !to || conv.groupId != null || !text.trim()) return;
  const outcome = await scheduled.schedule({ address: to, name: conv.contact, threadKey: conv.key }, text, at);
  if (outcome !== "ok") {
    tug.notify(
      "error",
      outcome === "full" ? "50 texts are already waiting to be sent. Send or cancel one first." : "Couldn't save the scheduled text. Try again in a moment.",
    );
    return;
  }
  if (draftFor(conv.key) === text) setDraftFor(conv.key, "");
  tug.notify("info", `Your text will send ${label.charAt(0).toLowerCase()}${label.slice(1)}.`);
}

// Retry resends that same message to the number it was meant for (not a new copy to whichever
// number the conversation shows now); on success the "Not sent" state goes away.
const retrying = ref<number | null>(null);
async function retry(m: SmsMessage) {
  if (retrying.value !== null) return;
  retrying.value = m.id;
  const conv = selected.value;
  if ((await tug.retryMessage(m.id)) && conv) void tug.clearItems(conv.notifications);
  retrying.value = null;
}
</script>

<template>
  <div class="flex min-h-0 flex-1">
    <nav v-show="!onePane || !selected" :class="['flex flex-col border-hairline', onePane ? 'min-w-0 flex-1' : 'w-[280px] shrink-0 border-r']" aria-label="Conversations">
      <div class="bar pr-2 pl-4">
        <h1 class="headline flex-1 text-[14px]">Messages</h1>
        <button class="btn-icon size-8 text-ink" aria-label="New message" title="New message (Ctrl+N)" @click="tug.pickerOpen = true">
          <SquarePen :size="17" />
        </button>
      </div>
      <div class="min-h-0 flex-1 overflow-y-auto p-2">
        <ConversationRow v-for="c in sections.known" :key="c.key" :c="c" :active="selected?.key === c.key" @select="select(c.key)" />
        <p v-if="onePane && !convs.length" class="px-2 py-3 text-[13px] text-muted">
          {{ replyUnavailable(tug.status, tug.switchContext) || "No texts yet. Press the pencil to write the first one." }}
        </p>
        <p v-if="convs.length > 0 && sections.known.length === 0" class="px-2 py-3 text-[13px] text-muted">
          Nothing from people you know yet.
        </p>

        <!-- Filter unknown senders: never interleaved, collapsed until asked for. -->
        <section v-if="sections.unknown.length" class="mt-2 border-t border-hairline pt-2">
          <button
            class="flex w-full items-center gap-2 rounded-lg px-2 py-2 text-left text-[13px] font-medium text-muted hover:bg-surface-soft active:bg-surface-card"
            :aria-expanded="showUnknown"
            @click="showUnknown = !showUnknown"
          >
            <ChevronRight :size="14" :class="['shrink-0 transition-transform', showUnknown ? 'rotate-90' : '']" />
            Unknown senders
            <span class="ml-auto text-[12px] font-normal tabular-nums">
              {{ sections.unknown.length }}<template v-if="unknownNew"> · {{ unknownNew }} new</template>
            </span>
          </button>
          <template v-if="showUnknown">
            <ConversationRow v-for="c in sections.unknown" :key="c.key" :c="c" :active="selected?.key === c.key" @select="select(c.key)" />
          </template>
        </section>
      </div>
    </nav>

    <section v-if="selected" class="relative flex min-w-0 flex-1 flex-col" :aria-label="`Conversation with ${selected.contact}`">
      <GroupHeader v-if="group" :key="group.id" v-model:naming="naming" :group="group" @person="openPerson">
        <button v-if="onePane" class="btn-icon -ml-2 size-8 text-ink" aria-label="Back to conversations" title="Back" @click="back">
          <ChevronLeft :size="20" />
        </button>
      </GroupHeader>
      <header v-else class="bar px-4">
        <button v-if="onePane" class="btn-icon -ml-2 size-8 text-ink" aria-label="Back to conversations" title="Back" @click="back">
          <ChevronLeft :size="20" />
        </button>
        <AppAvatar :app-id="selected.appId" :label="selected.contact" :photo-key="selected.address ?? undefined" person size="sm" />
        <div class="min-w-0 flex-1 leading-tight">
          <h2 class="headline preview-private truncate text-[14px]">{{ selected.contact }}</h2>
          <p v-if="selected.address && formatAddress(selected.address) !== selected.contact" class="preview-private text-[12px] text-muted tabular-nums">
            {{ formatAddress(selected.address) }}
          </p>
        </div>
        <GroupsWith :key="selected.key" :person="selected" :all="convs" @select="select" />
        <!-- Only when this PC can call (Settings › Calls). -->
        <button
          v-if="tug.canDial && replyTo && selected.appId === 'com.apple.MobileSMS'"
          class="btn-icon size-8 text-ink"
          :disabled="tug.calling !== null"
          :aria-label="`Call ${selected.contact}`"
          :title="tug.calling === replyTo ? 'Calling…' : `Call ${selected.contact} on your iPhone`"
          @click="tug.call(replyTo, selected.contact)"
        >
          <Phone :size="17" />
        </button>
      </header>
      <div v-if="selectedUnknown" class="flex items-center gap-3 border-b border-hairline bg-surface-soft px-4 py-2.5">
        <ShieldQuestionMark :size="16" class="shrink-0 text-muted" />
        <p class="min-w-0 flex-1 text-[13px] text-muted">
          Not in your contacts. Unknown senders don't count as unread or pop up, except for codes. Replying moves them to your
          conversations.
        </p>
        <button v-if="!group" class="btn-secondary btn-sm shrink-0" @click="tug.moveToConversations(selected)">Move to conversations</button>
      </div>
      <!-- Once, until dismissed: why an iPhone photo shows as "Open photo". -->
      <div v-if="shownPhotoHint" class="flex items-center gap-3 border-b border-hairline bg-surface-soft px-4 py-2.5">
        <Image :size="16" class="shrink-0 text-muted" />
        <p class="min-w-0 flex-1 text-[13px] text-muted">{{ shownPhotoHint.text }}</p>
        <button class="btn-secondary btn-sm shrink-0" @click="getExtension(shownPhotoHint.url)">Get it</button>
        <button class="btn-icon" aria-label="Dismiss" @click="backup.dismissPhotoHint(shownPhotoHint.kind)">
          <X :size="14" />
        </button>
      </div>

      <div ref="scroller" class="min-h-0 flex-1 overflow-y-auto px-4 pb-4" @scroll.passive="onThreadScroll">
        <!-- Pushed to the bottom, so a short conversation sits by the reply box like any chat. -->
        <div class="mx-auto flex min-h-full max-w-[760px] flex-col justify-end">
          <template v-for="(item, i) in shownItems" :key="item.id">
            <p v-if="placed[i].stamp" class="pt-5 pb-2 text-center text-[12px] text-muted">{{ placed[i].stamp }}</p>
            <p v-if="item.id === firstImported" class="mx-auto my-2 flex max-w-md items-center justify-center gap-1.5 text-center text-[12px] text-muted">
              <History :size="12" class="shrink-0" /> {{ importedLabel }}
            </p>
            <p
              v-if="item.kind === 'message' && item.m.gapBefore"
              class="mx-auto my-2 flex max-w-md items-center justify-center gap-1.5 text-center text-[12px] text-muted"
            >
              <Info :size="12" class="shrink-0" /> Earlier texts from while Pickup was away may only be on your iPhone.
            </p>
            <p
              v-if="writer(item) && placed[i].first"
              :class="['preview-private mb-0.5 ml-[50px] truncate text-[12px] leading-4 font-medium text-muted tabular-nums', !placed[i].stamp && 'mt-3']"
            >
              {{ writer(item) }}
            </p>
            <div
              :data-item="item.id"
              :class="[
                'group flex flex-col rounded-[18px] transition-shadow duration-500',
                writer(item) ? 'ml-9 max-w-[calc((100%-36px)*0.78)]' : 'max-w-[78%]',
                writer(item) && placed[i].first ? '' : placed[i].first && !placed[i].stamp ? 'mt-3' : 'mt-0.5',
                outgoing(item) ? 'items-end self-end' : 'items-start self-start',
                flashed === item.id ? 'ring-2 ring-primary-ink ring-offset-4 ring-offset-canvas' : '',
              ]"
            >
              <div :class="['relative flex items-center gap-2', outgoing(item) ? 'flex-row-reverse' : '']">
                <!-- Beside the last bubble of a run. -->
                <AppAvatar
                  v-if="writer(item) && placed[i].last && item.kind === 'message'"
                  app-id="com.apple.MobileSMS"
                  :label="writer(item)!"
                  :photo-key="item.m.address"
                  person
                  size="xs"
                  class="absolute bottom-0 -left-9"
                />
                <div
                  :class="[
                    'preview-private selectable min-w-0 rounded-[18px] px-3.5 py-2 text-[14px] leading-snug whitespace-pre-line wrap-anywhere',
                    bubbleClass(item, placed[i].last),
                    item.kind === 'message' && item.m.status === 'pending' ? 'opacity-70' : '',
                  ]"
                >
                  <span v-if="item.kind === 'notification' && item.n.subtitle" class="mb-0.5 block text-[12px] font-medium">
                    {{ item.n.subtitle }}
                  </span>
                  <span v-if="unsent(item)" class="italic">{{ contentOf(item).text }}</span>
                  <SmartText v-else-if="contentOf(item).text" :text="contentOf(item).text" :links="linksOk" />
                  <MessageAttachments
                    v-if="attachmentsOf(item).length"
                    :attachments="attachmentsOf(item)"
                    :class="contentOf(item).text ? 'mt-2' : ''"
                  />
                  <MediaChip
                    v-else-if="contentOf(item).media || contentOf(item).unreadable"
                    :media="contentOf(item).media"
                    :unreadable="contentOf(item).unreadable"
                    :class="contentOf(item).text ? 'mt-2' : ''"
                  />
                </div>
                <!-- Each bubble's own time waits until it's pointed at. -->
                <time class="shrink-0 text-[12px] whitespace-nowrap text-muted opacity-0 transition-opacity group-hover:opacity-100">
                  {{ clockTime(item.at) }}
                </time>
              </div>
              <!-- A text to a group waits here for the iPhone to be unlocked. -->
              <span v-if="waits(item) && item.kind === 'message'" class="mx-1.5 mt-0.5 flex min-h-6 items-center gap-2 text-[12px]" role="status">
                <span class="flex items-center gap-[5px] font-medium text-ink"><Lock :size="12" class="shrink-0 text-warning" />{{ waitsFor(item) }}</span>
                <button class="flex h-6 items-center rounded-md px-1.5 font-medium text-ink hover:bg-surface-card" @click="tug.dontSendToGroup(item.m.id)">Don't send</button>
              </span>
              <span
                v-else-if="edited(item) || statusLabel(item)"
                class="mx-1.5 mt-1 flex items-center gap-2 text-[12px] text-muted"
              >
                <span v-if="edited(item)">Edited</span>
                <LoaderCircle v-if="item.kind === 'message' && item.m.groupId != null && item.m.status === 'pending'" :size="11" class="-mr-0.5 animate-spin" />
                <span v-if="statusLabel(item)" :class="item.kind === 'message' && item.m.status === 'failed' ? 'font-medium text-error' : ''">{{ statusLabel(item) }}</span>
                <button
                  v-if="item.kind === 'message' && item.m.status === 'failed'"
                  class="flex h-6 items-center gap-1 rounded-md px-1.5 font-medium text-ink hover:bg-surface-card"
                  :disabled="retrying !== null"
                  @click="retry(item.m)"
                >
                  <RotateCcw :size="12" /> Retry
                </button>
              </span>
              <CodeChip
                v-if="!outgoing(item) && codeIn(item)"
                class="mt-1.5 mb-1"
                :code="codeIn(item)!.code"
                :from="item.kind === 'notification' ? [item.n] : []"
              />
            </div>
          </template>
        </div>
      </div>

      <footer class="px-4 pb-3">
        <div class="mx-auto max-w-[760px]">
          <label v-if="canReply && canPickNumber" class="mb-2 flex items-center gap-2 text-[12px] text-muted">
            To
            <select
              class="preview-private h-7 rounded-md border border-hairline bg-raised px-2 text-[12px] text-ink tabular-nums"
              :value="replyTo ?? ''"
              @change="chosen[selected.key] = ($event.target as HTMLSelectElement).value"
            >
              <option v-if="!replyTo" value="" disabled>Choose a number</option>
              <option v-for="a in selected.addresses" :key="a" :value="a">{{ formatAddress(a) }}</option>
            </select>
          </label>
          <ScheduledTexts :conversation="selected" />
          <SmartReplyChips
            v-if="canReply"
            :replies="suggestions"
            :contact="selected.contact"
            :disabled="sending.has(selected.key) || !replyTo"
            @pick="(text) => send(text)"
          />
          <p v-if="canReply && group" class="mb-1.5 ml-3.5 flex items-center gap-1.5 text-[12px] leading-4 text-muted">
            <Users :size="13" class="shrink-0" />
            <span class="truncate">Goes to <b class="font-medium text-body">everyone in this group</b>, also people not listed yet</span>
          </p>
          <MessageComposer
            v-if="canReply"
            :drafts="drafts"
            :draft-key="selected.key"
            :placeholder="tug.previewsHidden ? 'Text message' : `Text ${selected.contact}`"
            class="preview-private"
            :blocked="sending.has(selected.key) || (!replyTo && !group)"
            :everyone="group ? (tug.previewsHidden ? 'this group' : selected.contact) : undefined"
            @update="(text) => setDraftFor(selected!.key, text)"
            @send="send()"
            @schedule="sendLater"
          />
          <div v-else class="flex items-center gap-2.5 rounded-xl bg-surface-soft px-3 py-2.5 text-[13px] leading-[19px] text-muted">
            <Info :size="16" class="mt-0.5 shrink-0 self-start" />
            <p class="min-w-0 flex-1 text-pretty">{{ replyHint }}</p>
            <button v-if="groupHint?.button" class="btn-secondary btn-sm shrink-0" @click="groupHint.press?.()">{{ groupHint.button }}</button>
          </div>
          <!-- Once, until dismissed: why a reply typed on the phone isn't in the thread. -->
          <p v-if="canReply && !group && !tug.sentHintDismissed" class="mt-1.5 flex items-center gap-1 text-[12px] text-muted">
            <span class="min-w-0 flex-1">Only texts sent from Pickup show here. Ones you send on your iPhone stay there.</span>
            <button class="btn-icon size-6" aria-label="Dismiss this tip" title="Got it" @click="tug.dismissSentHint()">
              <X :size="12" />
            </button>
          </p>
        </div>
      </footer>
    </section>

    <EmptyState v-else-if="!onePane">
      <template v-if="convs.length">Pick a conversation.</template>
      <template v-else>{{ replyUnavailable(tug.status, tug.switchContext) || "No texts yet. Press the pencil to write the first one." }}</template>
    </EmptyState>
  </div>
</template>
