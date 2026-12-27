<script setup lang="ts">
// What popped up, as rows in one shape: who, what, and the one button it has. A text's reply box comes when
// the mouse does and only adds room below, so nothing moves under the mouse. All of the text was written by
// other people and is shown as text.
import { computed, ref } from "vue";
import { ArrowUp, BatteryLow, Bell, CircleAlert, Clock, Image, KeyRound, MessageSquare, Phone, Smartphone, UserRound, Users, X } from "lucide-vue-next";
import GroupAvatar from "../components/GroupAvatar.vue";
import GroupTitle from "../components/GroupTitle.vue";
import { avatarTone, clockTime, firstName, initials, isNameless } from "../lib/format";
import { mediaEmoji } from "../lib/attachments";
import type { PopupCard, PopupPress } from "../types/protocol";
import type { useDesktop } from "./useDesktop";

const props = defineProps<{ win: ReturnType<typeof useDesktop>; rows: PopupCard[]; more: number }>();
const { drafts, wrong, writing, hidden } = props.win;

/** Pushed up this far, a row goes back into the edge it came from. */
const LIFT_PX = 24;
const PHOTO = `${mediaEmoji("photo")} `;

const ICONS = { app: Bell, code: KeyRound, info: Smartphone, battery: BatteryLow, summary: Clock, waiting: Smartphone, failed: CircleAlert } as const;
const TIPS: Partial<Record<PopupCard["what"], string>> = {
  message: "Open the conversation in Pickup",
  app: "Open it in Pickup",
  missedCall: "Open Calls in Pickup",
  code: "Open Codes in Pickup",
  summary: "Show them in Pickup",
  failed: "Open it in Pickup",
};
/** A group's row: its two pictures, who wrote each line, and a reply that goes to everyone. */
const isGroup = (c: PopupCard) => c.faces.length > 0;
const tip = (c: PopupCard) => (hidden.value ? "Open Pickup" : isGroup(c) ? "Open the group in Pickup" : (TIPS[c.what] ?? "Open Pickup"));

const isPerson = (c: PopupCard) => c.what === "message" || c.what === "missedCall";
const photo = (c: PopupCard) => (isPerson(c) && !hidden.value && !isNameless(c.title) ? props.win.call.app.contactPhoto(c.title) : null);
const icon = (c: PopupCard) => (c.what === "app" && !hidden.value ? props.win.appIcon(c.appId) : null);
/** The picture for everything that isn't a person or an app. */
function sign(c: PopupCard) {
  if (c.what === "message") return hidden.value ? MessageSquare : null;
  if (c.what === "missedCall") return hidden.value ? Phone : null;
  if (c.what === "app") return hidden.value ? Bell : null;
  return ICONS[c.what as keyof typeof ICONS] ?? Bell;
}
function lines(c: PopupCard): string[] {
  if (hidden.value) return c.lines;
  if (c.what === "missedCall") return [`Missed call, ${clockTime(new Date(c.came))}`];
  if (c.what === "code") return c.name ? [`From ${c.name}`] : [];
  return c.lines;
}

interface Button {
  label: string;
  press: PopupPress;
  quiet?: boolean;
}
/** The ones beside the words, there from the start. */
function buttons(c: PopupCard): Button[] {
  if (hidden.value) return [];
  const clear = (quiet: boolean): Button => ({ label: "Clear", press: { press: "clear" }, quiet });
  switch (c.what) {
    case "message":
      if (c.open) return [{ label: "Open in Pickup", press: { press: "open" } }];
      // With a reply box it's down there.
      return c.markRead && !c.reply ? [{ label: "Mark read", press: { press: "read" }, quiet: true }] : [];
    case "missedCall":
      return [...(c.clear ? [clear(true)] : []), ...(c.callBack ? [{ label: "Call back", press: { press: "callBack" } } as const] : [])];
    case "code":
      return c.code ? [{ label: "Copy", press: { press: "copy" } }] : [];
    case "app":
      return c.clear ? [clear(false)] : [];
    case "summary":
      return [{ label: "Show", press: { press: "open" } }];
    case "failed":
      return c.again ? [{ label: c.callBack ? "Call back again" : "Try again", press: { press: "again" } }] : [];
    case "waiting":
      return c.dont ? [{ label: "Don't send", press: { press: "dontSend" }, quiet: true }] : [];
    default:
      return [];
  }
}

// ---- Opening a row ----
/** On a touch screen the first tap opens it and the second one acts. */
const tapped = ref<number | null>(null);
const isOpen = (c: PopupCard) => tapped.value === c.key || writing.value === c.key || !!drafts.get(c.key);
let touch = false;
let from: { key: number; y: number } | null = null;
let lifted = false;
function down(e: PointerEvent, key: number) {
  touch = e.pointerType === "touch";
  lifted = false;
  from = e.button || (e.target as HTMLElement).closest(".more") ? null : { key, y: e.clientY };
}
/** A push up can leave the row, and the window. Not from the start: a captured press is no click on a button. */
function moved(e: PointerEvent) {
  if (from && from.y - e.clientY > 5) (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
}
function up(e: PointerEvent) {
  if (from && from.y - e.clientY > LIFT_PX) {
    lifted = true;
    void props.win.press(from.key, { press: "dismiss" });
  }
  from = null;
}
function body(c: PopupCard) {
  if (lifted) return;
  if (touch && c.reply && !isOpen(c)) tapped.value = c.key;
  else void props.win.press(c.key, { press: "open" });
}
function act(c: PopupCard, press: PopupPress) {
  if (!lifted) void props.win.press(c.key, press);
}

// ---- The reply box ----
async function intoBox(e: PointerEvent, key: number) {
  if ((e.target as HTMLElement).closest("button")) return;
  const input = (e.currentTarget as HTMLElement).querySelector("input");
  await props.win.keyboard(key);
  input?.focus();
}
function onKey(e: KeyboardEvent, key: number) {
  if (e.isComposing) return;
  if (e.key === "Enter" && (e.target as HTMLElement).tagName === "INPUT") {
    e.preventDefault();
    void props.win.send(key);
  } else if (e.key === "Escape") {
    // What was typed stays in the box.
    (document.activeElement as HTMLElement | null)?.blur();
    void props.win.keyboard(null);
  }
}
function left(e: FocusEvent, key: number) {
  if (writing.value === key && !(e.currentTarget as HTMLElement).contains(e.relatedTarget as Node | null)) void props.win.keyboard(null);
}
const many = computed(() => props.rows.length > 1);
</script>

<template>
  <section :class="['n-note bark hang', many && 'many']" aria-label="New on your iPhone">
    <div
      v-for="c in rows"
      :key="c.key"
      :data-part="`row ${c.key}`"
      :class="['nr', isOpen(c) && 'open', writing === c.key && 'typing', c.what]"
      @pointerdown="down($event, c.key)"
      @pointermove="moved"
      @pointerup="up"
      @pointercancel="from = null"
      @keydown="onKey($event, c.key)"
      @focusout="left($event, c.key)"
    >
      <GroupAvatar v-if="isGroup(c)" :faces="c.faces" :photo="win.call.app.contactPhoto" size="desk" class="gav" />
      <img v-else-if="photo(c)" :src="photo(c)!" alt="" class="av object-cover" />
      <img v-else-if="icon(c)" :src="icon(c)!" alt="" class="av app object-cover" />
      <span v-else-if="sign(c)" :class="['av own', c.what === 'waiting' && 'pulse']" aria-hidden="true"><component :is="sign(c)" :size="17" /></span>
      <span v-else-if="c.what === 'app'" :class="['av app', avatarTone(c.title.trim().toLowerCase())]" aria-hidden="true">{{ initials(c.title).slice(0, 1) }}</span>
      <span v-else-if="isNameless(c.title)" class="av own" aria-hidden="true"><UserRound :size="17" /></span>
      <span v-else :class="['av', avatarTone(c.title.trim().toLowerCase())]" aria-hidden="true">{{ initials(c.title) }}</span>

      <button class="body" :title="tip(c)" @click="body(c)">
        <span class="tt">
          <b v-if="c.what === 'code'" class="nums">{{ c.code }}</b>
          <GroupTitle v-else-if="isGroup(c)" :title="c.title" />
          <b v-else>{{ c.title }}</b>
          <span v-if="c.tag" class="tag">{{ c.tag }}</span>
          <span v-if="c.what === 'message' && c.count > 1" class="cnt" :title="`${c.count} new texts`">{{ c.count }}</span>
        </span>
        <span v-if="c.what === 'app' && (c.name || c.lines.length)" class="tx"><b v-if="c.name">{{ /[.!?…]$/.test(c.name) ? c.name : `${c.name}.` }}</b> {{ c.lines.join("\n") }}</span>
        <template v-else>
          <span v-for="(text, k) in lines(c)" :key="k" :class="['tx', k < lines(c).length - 1 && 'old']"><b v-if="c.by[k]">{{ c.by[k] }}: </b><Image v-if="text.startsWith(PHOTO)" :size="14" class="pic" />{{ text.startsWith(PHOTO) ? text.slice(PHOTO.length) : text }}</span>
        </template>
      </button>
      <span class="do">
        <button v-for="b in buttons(c)" :key="b.label" :class="['n-btn', b.quiet ? 'quiet' : 'framed']" @click="act(c, b.press)">{{ b.label }}</button>
      </span>
      <button class="x" title="Close" aria-label="Close" @click="act(c, { press: 'dismiss' })"><X :size="14" /></button>

      <div v-if="c.reply" class="more">
        <div>
          <div class="pad">
            <div v-if="c.replies.length" class="sugg">
              <button v-for="(text, index) in c.replies" :key="text" @click="act(c, { press: 'suggested', index })">{{ text }}</button>
            </div>
            <div class="reply">
              <label class="box" @pointerdown="intoBox($event, c.key)">
                <input
                  :value="drafts.get(c.key) ?? ''"
                  :placeholder="isGroup(c) ? 'Reply to everyone' : `Reply to ${firstName(c.title)}`"
                  :aria-label="isGroup(c) ? `Reply to everyone in ${c.title}` : `Reply to ${c.title}`"
                  autocomplete="off"
                  spellcheck="true"
                  @input="win.write(c.key, ($event.target as HTMLInputElement).value)"
                />
                <button class="send" :title="isGroup(c) ? 'Send to everyone' : 'Send'" :aria-label="isGroup(c) ? 'Send to everyone' : 'Send'" :disabled="!drafts.get(c.key)?.trim()" @click="win.send(c.key)"><ArrowUp :size="15" /></button>
              </label>
              <button v-if="c.markRead" class="n-btn quiet" @click="act(c, { press: 'read' })">Mark read</button>
            </div>
            <p v-if="isGroup(c)" class="hint all">
              <Users :size="12" /><span>To everyone in this group<span class="others">, also people not listed yet</span>.<span class="keys"> Enter sends, Esc goes back.</span></span>
            </p>
            <p v-else class="hint">Enter sends. Esc goes back to what you were doing.</p>
          </div>
        </div>
      </div>
      <p v-if="wrong?.key === c.key" class="wrong" role="status">{{ wrong.text }}</p>
    </div>

    <div v-if="many || more" class="nfoot">
      <button v-if="more" title="Show them in Pickup" @click="win.press(0, { press: 'open' })">{{ more }} more</button>
      <span v-else />
      <button @click="win.press(0, { press: 'dismiss' })">Close all</button>
    </div>
  </section>
</template>

<style scoped>
.n-note { --ease: cubic-bezier(0.2, 0.8, 0.2, 1); width: 400px; overflow: hidden; text-align: left; }
.nr { position: relative; display: grid; grid-template-columns: 36px minmax(0, 1fr) auto 24px; column-gap: 10px; align-items: center; padding: 10px 6px 10px 12px; }
.nr + .nr, .nfoot { border-top: 1px solid var(--line); }
.body { display: block; min-width: 0; border-radius: 4px; color: inherit; text-align: left; }
.tt { display: flex; align-items: center; gap: 6px; font-size: 14px; line-height: 20px; font-weight: 600; color: var(--color-ink); }
.tt b { min-width: 0; overflow: hidden; font-weight: 600; text-overflow: ellipsis; white-space: nowrap; }
/* Pickup's own words about the phone, said in full. */
.waiting .tt b, .failed .tt b { white-space: normal; }
.nums { font-size: 18px; letter-spacing: 0.06em; font-variant-numeric: tabular-nums; }
.tx { display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; overflow: hidden; overflow-wrap: anywhere; white-space: pre-line; font-size: 14px; line-height: 20px; color: var(--color-body); }
.tx b { font-weight: 600; color: var(--color-ink); }
.tx.old { -webkit-line-clamp: 1; color: var(--color-muted); }
.tx.old b { color: var(--color-muted); }
.gav { align-self: start; --ring: var(--color-bark); }
/* A reply that couldn't be sent may be written nowhere else. */
.failed .tx { -webkit-line-clamp: 8; }
.pic { display: inline; margin: -2px 5px 0 0; vertical-align: middle; color: var(--color-muted); }
/* In a pile every row is one line, until the mouse is on it. */
.many .nr:not(.open, .failed, :hover, :focus-within) .tx { -webkit-line-clamp: 1; }
.many .nr:not(.open, :hover, :focus-within) .tx.old { display: none; }
/* What waits for you: the accent picked in Windows, as in the bar. */
.cnt { flex: none; min-width: 16px; height: 16px; padding: 0 4px; border-radius: 8px; background: var(--accent); color: var(--on-accent); font-size: 12px; line-height: 16px; font-weight: 600; text-align: center; }
.tag { flex: none; height: 20px; padding: 0 6px; border-radius: 4px; background: var(--color-surface-card); color: var(--color-muted); font-size: 12px; line-height: 20px; }
.do { display: flex; gap: 4px; }
.n-btn { display: inline-flex; align-items: center; justify-content: center; flex: none; height: 32px; padding: 0 12px; border-radius: 4px; font-size: 14px; white-space: nowrap; transition: background-color 0.08s linear; }
.framed { background: var(--color-raised); box-shadow: inset 0 0 0 1px var(--color-hairline); color: var(--color-ink); }
.framed:hover { background: var(--hover); }
.quiet { padding: 0 8px; color: var(--color-ink); }
.quiet:hover { background: var(--color-surface-card); }
.x { display: grid; place-items: center; align-self: start; width: 24px; height: 24px; border-radius: 4px; color: var(--color-muted); opacity: 0; }
.x:hover { background: var(--color-surface-card); color: var(--color-ink); }
.nr:hover .x, .nr.open .x, .nr:focus-within .x { opacity: 1; }
.av { display: grid; place-items: center; align-self: start; width: 36px; height: 36px; border-radius: 50%; font-size: 12px; font-weight: 600; }
.av.app { border-radius: 4px; }
.av.own { position: relative; background: var(--color-surface-card); color: var(--color-ink); }
.pulse::after { content: ""; position: absolute; inset: 0; border-radius: 50%; border: 2px solid var(--color-warning); animation: call-ring 1.4s var(--ease) infinite; }
/* The reply box, by hovering alone: the window has no keyboard yet. */
.more { grid-column: 1 / -1; display: grid; grid-template-rows: 0fr; transition: grid-template-rows 0.2s var(--ease) 0.12s; }
.more > div { min-height: 0; overflow: hidden; visibility: hidden; transition: visibility 0s 0.32s; }
.nr:hover .more, .nr.open .more, .nr:focus-within .more { grid-template-rows: 1fr; }
.nr:hover .more > div, .nr.open .more > div, .nr:focus-within .more > div { visibility: visible; transition-delay: 0.12s; }
.pad { padding: 10px 6px 2px 0; }
.sugg { display: flex; flex-wrap: wrap; gap: 4px; margin-bottom: 8px; }
.sugg button { max-width: 100%; height: 28px; padding: 0 10px; overflow: hidden; border-radius: 4px; background: var(--color-raised); box-shadow: inset 0 0 0 1px var(--color-hairline); color: var(--color-ink); font-size: 12px; text-overflow: ellipsis; white-space: nowrap; }
.sugg button:hover { background: var(--hover); }
.reply { display: flex; align-items: center; gap: 4px; }
.reply .quiet { padding: 0 10px; }
/* The Windows text box: a frame with a stronger line underneath, which is the accent while you're in it. */
.box { display: flex; align-items: center; flex: 1; min-width: 0; height: 32px; padding: 0 4px 0 10px; border-radius: 4px; background: var(--color-raised); box-shadow: inset 0 0 0 1px var(--color-hairline), inset 0 -1px 0 var(--under); cursor: text; }
.box:focus-within, .typing .box { background: var(--box-on); box-shadow: inset 0 0 0 1px var(--color-hairline), inset 0 -2px 0 var(--accent); }
.box input { flex: 1; min-width: 0; height: 100%; outline: 0; background: none; color: var(--color-ink); font-size: 14px; user-select: text; }
.box input::placeholder { color: var(--color-muted); }
.send { display: grid; place-items: center; width: 24px; height: 24px; flex: none; border-radius: 4px; background: var(--accent); color: var(--on-accent); }
.send:disabled { background: none; color: var(--off); cursor: default; }
.hint { display: none; margin: 6px 0 0; font-size: 12px; line-height: 16px; color: var(--color-muted); }
.nr:focus-within .hint, .nr.typing .hint { display: block; }
/* Who gets it is said from the start. */
.hint.all, .nr:focus-within .hint.all, .nr.typing .hint.all { display: flex; gap: 6px; }
.hint.all svg { flex: none; margin-top: 2px; }
.keys { display: none; }
.nr:focus-within .keys, .nr.typing .keys { display: inline; }
.nr:focus-within .others, .nr.typing .others { display: none; }
.wrong { grid-column: 2 / -1; margin: 4px 0 0; font-size: 12px; line-height: 16px; color: var(--color-error); }
.nfoot { display: flex; align-items: center; justify-content: space-between; height: 32px; padding: 0 6px 0 4px; }
.nfoot button { height: 24px; padding: 0 8px; border-radius: 4px; color: var(--color-muted); font-size: 12px; }
.nfoot button:hover { background: var(--color-surface-card); color: var(--color-ink); }
@media (prefers-reduced-motion: reduce) { .pulse::after { animation: none; } .more, .more > div { transition: none; } }
</style>
