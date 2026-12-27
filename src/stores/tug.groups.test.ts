// Groups in the window: a group's texts are its own conversation, never the sender's direct one.
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createPinia, setActivePinia } from "pinia";
import type { PhoneNotification, SmsMessage, TextGroup, ToastSpec } from "../types/protocol";
import { conversationReplies } from "../lib/smartReplies";
import { codeEntries } from "../lib/codeFeed";
import { groupConversations, groupKey, threadKey } from "../lib/format";
import { isKnownConversation, linksTrusted, senderIndex } from "../lib/senders";
import { spots } from "../lib/threadRuns";
import { TEXT_ID_BASE, TEXT_WAIT_MS, textAsNotification } from "../lib/textNotices";
import { replyTarget } from "../lib/toastSpec";

const noop = () => undefined;
vi.stubGlobal("document", {
  hidden: false,
  visibilityState: "visible",
  hasFocus: () => false,
  addEventListener: noop,
  removeEventListener: noop,
  documentElement: { style: { setProperty: noop }, classList: { toggle: noop, add: noop, remove: noop } },
});
vi.stubGlobal("window", {
  setTimeout: (fn: () => void, ms?: number) => setTimeout(fn, ms),
  clearTimeout: (id?: number) => clearTimeout(id),
  setInterval: (fn: () => void, ms?: number) => setInterval(fn, ms),
  clearInterval: (id?: number) => clearInterval(id),
  addEventListener: noop,
  removeEventListener: noop,
  matchMedia: () => ({ matches: false, addEventListener: noop, removeEventListener: noop }),
});

const DANA = { address: "+15550100199", name: "Dana Miller" };
const ROBIN = { address: "+15550100142", name: "Robin" };
const CREW: TextGroup = { id: 7, name: "Bakery crew", title: "Bakery crew", members: [{ who: ROBIN.address, name: ROBIN.name }] };
const handlers = new Map<string, (payload: unknown) => void>();
const called: Array<[string, unknown[]]> = [];
let answer: Record<string, () => unknown> = {};
vi.mock("../lib/ipc", () => ({
  api: new Proxy(
    {},
    {
      get: (_t, name: string) => async (...args: unknown[]) => {
        called.push([name, args]);
        if (answer[name]) return answer[name]();
        if (name === "getContacts") return [DANA, ROBIN];
        if (name === "textGroups") return [CREW];
        if (name === "getSettings") return {};
        if (name === "setGroupHidden" || name === "setConversationHidden") return 1;
        if (name.startsWith("list") || name === "getCalls") return [];
      },
    },
  ),
  on: async (event: string, fn: (payload: unknown) => void) => (handlers.set(event, fn), () => handlers.delete(event)),
  errorMessage: (e: unknown) => String(e),
}));
vi.mock("@tauri-apps/api/app", () => ({ getVersion: async () => "0.0.0" }));
vi.mock("@tauri-apps/plugin-notification", () => ({ isPermissionGranted: async () => true, requestPermission: async () => "granted" }));

const { useTugStore } = await import("./tug");

let next = 1;
const text = (from: typeof DANA, body: string, extra: Partial<SmsMessage> = {}): SmsMessage => ({
  id: next++, source: "iphone-map", direction: "in", address: from.address, contactName: from.name, body, sentAt: null,
  receivedAt: Date.now(), status: "received", msgType: "IM", gapBefore: false, unreadOnPhone: true, ...extra,
});
const inCrew = { groupId: 7, groupName: "Bakery crew" };
const direct = threadKey({ appId: "com.apple.MobileSMS", title: DANA.name });
const emit = (event: string, payload: unknown) => handlers.get(event)!(payload);
const wait = (ms: number) => vi.advanceTimersByTimeAsync(ms);
const calls = (name: string) => called.filter(([n]) => n === name).map(([, a]) => a);

describe("a group's texts", () => {
  const people = [DANA, ROBIN];
  it("are one conversation with no number, apart from the sender's own", () => {
    const all = [text(DANA, "to you"), text(DANA, "to all", inCrew), text(ROBIN, "hi", inCrew)];
    const convs = groupConversations([], all, people);
    const crew = convs.find((c) => c.key === groupKey(7))!;
    expect(convs).toHaveLength(2);
    expect(crew).toMatchObject({ contact: "Bakery crew", address: null, addresses: [], people: [DANA.address, ROBIN.address] });
    expect(crew.items.map((i) => i.body)).toEqual(["to all", "hi"]);
    expect(convs.find((c) => c.key === direct)!.items.map((i) => i.body)).toEqual(["to you"]);
  });

  it("a group named like a person isn't that person's conversation", () => {
    const convs = groupConversations([], [text(DANA, "a"), text(ROBIN, "b", { groupId: 7, groupName: DANA.name })], people);
    expect(convs).toHaveLength(2);
  });

  it("take the iPhone's own notification for them along, and it gets no reply box", () => {
    const m = text(DANA, "to all", inCrew);
    const n: PhoneNotification = { ...textAsNotification({ ...m, groupId: null }, people), id: 900, live: true };
    const convs = groupConversations([n], [m], people);
    expect(convs).toHaveLength(1);
    expect(convs[0].notifications).toEqual([n]);
    expect(replyTarget(n, [m], people)).toEqual({ to: null, ambiguous: true });
    expect(replyTarget(textAsNotification(m, people), [m], people)).toEqual({ to: null, ambiguous: true });
  });

  it("no one-press answers, codes open the group, and runs end where the writer changes", () => {
    const m = text(DANA, "are you coming?", inCrew);
    const crew = groupConversations([], [m], people)[0];
    expect(conversationReplies(crew, { enabled: true } as never)).toEqual([]);
    const code = codeEntries([text(DANA, "Your code is 480579", inCrew)], [], { contacts: people, now: Date.now() } as never);
    expect(code[0]?.conversationKey).toBe(groupKey(7));
    const at = new Date();
    expect(spots([{ at, out: false, who: "Dana" }, { at, out: false, who: "Robin" }]).map((s) => s.first)).toEqual([true, true]);
  });

  it("one known member makes it a known group, but links need all of them known", () => {
    const stranger = { address: "+15550100111", name: null as unknown as string };
    const crew = groupConversations([], [text(DANA, "a", inCrew), text(stranger, "b", inCrew)], people)[0];
    const index = senderIndex(people, new Set(), []);
    expect(isKnownConversation(crew, index)).toBe(true);
    expect(linksTrusted(crew, index)).toBe(false);
    expect(isKnownConversation(crew, senderIndex([], new Set(), []))).toBe(false);
  });
});

describe("groups in the store", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(new Date(2026, 9, 5, 15, 0, 0));
    setActivePinia(createPinia());
    handlers.clear();
    answer = {};
  });
  afterEach(() => {
    useTugStore().dispose();
    vi.useRealTimers();
  });
  async function start() {
    const tug = useTugStore();
    await tug.init();
    await wait(1000);
    called.length = 0;
    return tug;
  }

  it("a new one is told as from the group, counts as unread, and opening it reads only the group's", async () => {
    const tug = await start();
    emit("message", text(DANA, "to you"));
    const m = text(ROBIN, "to all", inCrew);
    emit("message", m);
    await wait(TEXT_WAIT_MS);
    expect(tug.newText).toMatchObject({ title: "Robin in Bakery crew", thread: groupKey(7) });
    const popup = calls("showToast").map((a) => a[0] as ToastSpec).find((s) => s.body === "to all")!;
    expect(popup).toMatchObject({ name: "Bakery crew", group: { id: 7, by: "Robin" } });
    expect(popup.replyTo ?? null).toBeNull();
    expect(tug.unreadTexts).toBe(2);
    called.length = 0;
    emit("toast-pressed", { id: TEXT_ID_BASE + m.id, kind: "read", text: null });
    expect(calls("markRead")).toEqual([[[m.id]]]);
  });

  it("a text whose group becomes known late moves out of the direct conversation", async () => {
    const tug = await start();
    const m = text(DANA, "to all");
    emit("message", m);
    await wait(TEXT_WAIT_MS);
    expect(tug.newText).toMatchObject({ title: DANA.name });
    emit("message", { ...m, ...inCrew });
    const convs = groupConversations(tug.notifications, tug.messages, tug.contacts);
    expect(convs.map((c) => c.key)).toEqual([groupKey(7)]);
    expect(tug.newText).toMatchObject({ title: "Dana Miller in Bakery crew", thread: groupKey(7) });
    expect(calls("showToast")).toHaveLength(1);
  });

  it("words from a pop-up wait in the group if its text turned out to be one's", async () => {
    const tug = await start();
    const m = text(DANA, "to all");
    emit("message", m);
    await wait(TEXT_WAIT_MS);
    emit("message", { ...m, ...inCrew });
    emit("toast-pressed", { id: TEXT_ID_BASE + m.id, kind: "draft", message: null, text: "yes" });
    expect([...tug.drafts]).toEqual([[groupKey(7), "yes"]]);
  });

  it("a draft answers the text it was begun under, not a later one", async () => {
    const tug = await start();
    const m = text(DANA, "are you in?");
    emit("message", m);
    tug.setDraft(direct, "y");
    emit("message", text(DANA, "hello?"));
    tug.setDraft(direct, "yes");
    expect(tug.answering.get(direct)).toBe(m.id);
  });

  it("deleting either leaves the other", async () => {
    const tug = await start();
    emit("message", text(DANA, "to you"));
    emit("message", text(DANA, "to all", inCrew));
    const conv = (key: string) => groupConversations(tug.notifications, tug.messages, tug.contacts).find((c) => c.key === key)!;
    await tug.deleteConversation(conv(direct));
    expect(tug.messages.map((m) => m.body)).toEqual(["to all"]);
    await tug.deleteConversation(conv(groupKey(7)));
    expect(calls("setGroupHidden")).toEqual([[7, null]]);
    expect(calls("setConversationHidden")).toHaveLength(1);
    expect(tug.messages).toEqual([]);
  });

  it("an answer goes to the group, a failed one is tried again there, and never as a text to a number", async () => {
    const tug = await start();
    const mine = text({ address: "", name: null as unknown as string }, "ok", { ...inCrew, direction: "out", status: "failed" });
    answer = { sendToGroup: () => ({ message: mine, why: "Your iPhone is locked." }), retryToGroup: () => ({ message: { ...mine, status: "accepted" }, why: null }) };
    expect(await tug.sendToGroup(7, "ok")).toBe("failed");
    expect(await tug.retryMessage(mine.id)).toBe(true);
    expect(calls("retryToGroup")).toEqual([[mine.id]]);
    expect([...calls("sendMessage"), ...calls("retryMessage")]).toEqual([]);
  });

  it("one that waits says so, and taken back it's gone with its words in the box again", async () => {
    const tug = await start();
    const mine = text({ address: "", name: null as unknown as string }, "I'll bring some", { ...inCrew, direction: "out", status: "pending" });
    let done!: (v: unknown) => void;
    answer = { sendToGroup: () => new Promise((resolve) => (done = resolve)) };
    const went = tug.sendToGroup(7, "I'll bring some");
    emit("message", mine);
    emit("group-sending", { id: mine.id, now: "waiting", says: "Unlock your iPhone" });
    expect(tug.groupSending[mine.id].says).toBe("Unlock your iPhone");
    void tug.dontSendToGroup(mine.id);
    expect(calls("dontSendToGroup")).toEqual([[mine.id]]);
    tug.setDraft(groupKey(7), "and");
    emit("group-sending", { id: mine.id, now: "takenBack", says: null });
    done({ message: mine, why: null, locked: false, takenBack: true });
    expect(await went).toBe("error");
    expect(tug.messages).toEqual([]);
    expect(tug.groupSending).toEqual({});
    expect(tug.drafts.get(groupKey(7))).toBe("and\nI'll bring some");
  });

  it("one that didn't go because the iPhone stayed locked says that until it's tried again", async () => {
    const tug = await start();
    emit("group-sending", { id: 5, now: "locked", says: null });
    expect(tug.groupSending[5].now).toBe("locked");
    emit("group-sending", { id: 5, now: "going", says: null });
    expect(tug.groupSending).toEqual({});
  });

  it("one nobody can tell about is said under it, and out loud only while that isn't in front", async () => {
    const tug = await start();
    const mine = text({ address: "", name: null as unknown as string }, "ok", { ...inCrew, direction: "out", status: "unconfirmed" });
    answer = { sendToGroup: () => ({ message: mine, why: "That took too long. Your text may have been sent. Check your iPhone.", locked: false, takenBack: false }) };
    tug.view = "settings";
    expect(await tug.sendToGroup(7, "ok")).toBe("unconfirmed");
    expect(tug.flash?.text).toContain("may have been sent");
    tug.flash = null;
    tug.view = "messages";
    tug.shownThread = groupKey(7);
    await tug.sendToGroup(7, "ok");
    expect(tug.flash).toBeNull();
  });

  it("looking on the iPhone says when nobody is new and what stopped it, and nothing when somebody is", async () => {
    const tug = await start();
    const LOCKED = "Unlock your iPhone, then look again.";
    for (const [go, says] of [[() => 0, "Nobody new."], [() => 2, null], [() => Promise.reject(LOCKED), LOCKED]] as const) {
      answer = { readTextGroup: go };
      expect(await tug.readTextGroup(7)).toBe(says);
    }
  });

  it("a rename shows on every text of it, and a taken name is said", async () => {
    const tug = await start();
    emit("message", text(DANA, "to all", inCrew));
    emit("text-groups", [{ ...CREW, name: "Bakers", title: "Bakers" }]);
    expect(tug.messages[0].groupName).toBe("Bakers");
    answer = { nameTextGroup: () => null };
    expect(await tug.nameTextGroup(7, "Family")).toBe("taken");
  });

  it("passes on which text a direct answer is for, so the app can refuse a group's", async () => {
    const tug = await start();
    answer = { sendMessage: () => Promise.reject("That text was written in a group") };
    expect(await tug.sendMessage(DANA.address, "yes", 41)).toBe("error");
    expect(calls("sendMessage")).toEqual([[DANA.address, "yes", 41]]);
  });
});
