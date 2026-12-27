import { describe, expect, it } from "vitest";
import type { Contact, SmsMessage, TextGroup } from "../types/protocol";
import { groupKey, groupTitle } from "./format";
import { cutName, findsGroup, groupFaces, memberAddress, peopleCount, peopleLine } from "./groups";
import { textAsNotification } from "./textNotices";
import { toastSpec } from "./toastSpec";

const KEYS: TextGroup = {
  id: 7,
  name: "Allotment keys",
  title: "Allotment keys",
  members: [
    { who: "+15550100142", name: "Marcus Bell" },
    { who: "+15550100177", name: "+15550100177" },
  ],
};
const unnamed = (...members: string[]) => `Group with ${members.join("; ")}`;

describe("what a group is called", () => {
  it("is its name, or first names in the order Pickup met them, never as if that were everyone", () => {
    expect(groupTitle("Allotment keys")).toBe("Allotment keys");
    expect(groupTitle(unnamed("Tom Okafor"))).toBe("Tom and others");
    expect(groupTitle(unnamed("Priya Nair", "Sam Reed", "Tom Okafor"))).toBe("Priya, Sam and others");
    expect(groupTitle("Group")).toBe("Group");
    expect(groupTitle(null)).toBe("Group");
  });
  it("says a number only when there's no name", () => {
    expect(groupTitle(unnamed("+15550100177", "Marcus Bell"))).toBe("Marcus and others");
    expect(groupTitle(unnamed("+15550100177", "+15550100178"))).toBe("(555) 010-0177 and others");
  });
  it("is cut before its end", () => {
    expect(cutName("Priya, Sam and others")).toEqual(["Priya, Sam", " and others"]);
    expect(cutName("Allotment keys")).toEqual(["Allotment keys", ""]);
  });
});

describe("who is in it", () => {
  it("counts you, and never says that's all", () => {
    expect(peopleCount(KEYS)).toBe("At least 3 people");
    expect(peopleLine(KEYS)).toBe("At least 3 people: Marcus, (555) 010-0177 and you");
    expect(groupFaces(KEYS)).toEqual(["Marcus Bell", "(555) 010-0177"]);
  });
  it("one the phone only showed a name for can't be written to", () => {
    expect(memberAddress(KEYS.members[0])).toBe("+15550100142");
    expect(memberAddress({ who: "Dana", name: "Dana" })).toBeNull();
  });
  it("finds it by its name and by theirs", () => {
    expect(["allot", "bell", "0177"].map((q) => findsGroup(KEYS, q))).toEqual([true, true, true]);
    expect(findsGroup(KEYS, "dana")).toBe(false);
  });
});

describe("its pop-up", () => {
  const people: Contact[] = [{ address: "+15550100142", name: "Marcus Bell" }];
  const text = (id: number, body: string, more: Partial<SmsMessage> = {}): SmsMessage => ({
    id, source: "iphone-map", direction: "in", address: "+15550100142", contactName: "Marcus Bell", body, sentAt: null,
    receivedAt: Date.now(), status: "received", msgType: "IM", gapBefore: false, groupId: 7, groupName: KEYS.title, ...more,
  });
  const spec = (m: SmsMessage, g = KEYS, can = true) =>
    toastSpec(textAsNotification(m, people), [m], people, { enabled: true, defaults: ["Ok"] }, { list: [g], can });

  it("has the group's name, who wrote, and a reply that goes to the group and to no number", () => {
    const s = spec(text(1, "is the gate locked?"));
    expect(s).toMatchObject({ name: "Allotment keys", title: "Messages · Allotment keys", body: "is the gate locked?", replyTo: null, open: false, replies: [] });
    expect(s.group).toEqual({ id: 7, faces: ["Marcus Bell", "(555) 010-0177"], by: "Marcus", can: true });
    expect(textAsNotification(text(1, "x"), people).thread).toBe(groupKey(7));
  });
  it("opens Pickup when it can't be found on the iPhone, or that's switched off", () => {
    expect(spec(text(1, "hi"), KEYS, false)).toMatchObject({ open: true, group: { can: false } });
    const s = spec(text(1, "hi", { groupName: unnamed("Marcus Bell") }), { ...KEYS, name: null, title: unnamed("Marcus Bell") });
    expect(s).toMatchObject({ name: "Marcus and others", open: true, group: { can: false } });
  });
  it("a direct text is still a person's", () => {
    const m = text(2, "just you", { groupId: null, groupName: null });
    const s = toastSpec(textAsNotification(m, people), [m, text(1, "just you")], people, undefined, { list: [KEYS], can: true });
    expect(s).toMatchObject({ name: "Marcus Bell", replyTo: "+15550100142" });
    expect(s.group).toBeUndefined();
  });
  it("a phone's notification for words that also came directly never has a reply for everyone", () => {
    const both = [text(1, "ok"), text(2, "ok", { groupId: null, groupName: null })];
    const n = { ...textAsNotification(both[1], people), id: 5 };
    const s = toastSpec(n, both, people, undefined, { list: [KEYS], can: true });
    expect(s).toMatchObject({ replyTo: null, open: true, group: { can: false } });
    expect(toastSpec(n, [both[0]], people, undefined, { list: [KEYS], can: true })).toMatchObject({ open: false, group: { can: true } });
  });
  it("a code is a code, whoever else got it", () => {
    const s = spec(text(1, "Your Northgate code is 482193"));
    expect(s.code).toBe("482193");
    expect(s.group).toBeUndefined();
  });
});
