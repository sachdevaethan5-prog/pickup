import { describe, expect, it } from "vitest";
import { isFreshText, TEXT_ID_BASE, TextNotices, textAsNotification } from "./textNotices";
import type { PhoneNotification, SmsMessage } from "../types/protocol";

const NOW = new Date(2026, 9, 5, 15, 0, 0).getTime();
const local = (at: number) => {
  const d = new Date(at);
  const p = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${p(d.getMonth() + 1)}-${p(d.getDate())}T${p(d.getHours())}:${p(d.getMinutes())}:${p(d.getSeconds())}`;
};
const DANA = { address: "+15550100199", name: "Dana Miller" };
let next = 1;
const text = (body: string, at = NOW, extra: Partial<SmsMessage> = {}): SmsMessage => ({
  id: next++, source: "iphone-map", direction: "in", address: DANA.address, contactName: DANA.name, body,
  sentAt: local(at), receivedAt: at, status: "received", msgType: "IM", gapBefore: false, ...extra,
});
const note = (message: string, at = NOW, extra: Partial<PhoneNotification> = {}): PhoneNotification => ({
  ...textAsNotification(text(message, at), []), id: next++, live: true, ...extra,
});

describe("a new text is told once", () => {
  it("speaks for itself when the phone sent no notification", () => {
    const m = text("on my way");
    expect(new TextNotices().text(m, [note("something else")], [DANA])).toMatchObject({ id: TEXT_ID_BASE + m.id, title: "Dana Miller", message: "on my way" });
  });

  it("leaves it to the notification that came first, spaces and all", () => {
    expect(new TextNotices().text(text("on my  way "), [note("on my way", NOW - 6000)], [DANA])).toBeNull();
  });

  it("a notification after the text says nothing more, a second one with the same words does", () => {
    const t = new TextNotices();
    t.text(text("ok"), [], [DANA]);
    expect(t.alreadyTold(note("ok", NOW + 9000), [DANA])).toBe(true);
    expect(t.alreadyTold(note("ok", NOW + 12_000), [DANA])).toBe(false);
  });

  it("knows a notification that got here minutes late by when it was posted", () => {
    const t = new TextNotices();
    t.text(text("ok"), [], [DANA]);
    const replayed = note("ok", NOW + 8 * 60_000, { postedAt: local(NOW) });
    replayed.flags = { ...replayed.flags, preExisting: true };
    expect(t.alreadyTold(replayed, [DANA])).toBe(true);
  });

  it("one notification stands for one text only", () => {
    const t = new TextNotices();
    const n = [note("ok")];
    expect(t.text(text("ok"), n, [DANA])).toBeNull();
    expect(t.text(text("ok", NOW + 5000), n, [DANA])).not.toBeNull();
  });

  it("tells two people with the same words apart", () => {
    const sam = { address: "+15550100142", contactName: "Sam Reed" };
    const t = new TextNotices();
    expect(t.text(text("Merry Christmas!", NOW, sam), [note("Merry Christmas!")], [DANA])).not.toBeNull();
    expect(t.alreadyTold(note("Merry Christmas!", NOW + 1000), [DANA])).toBe(false);
  });

  it("matches a number it has no name for yet by the words", () => {
    expect(new TextNotices().text(text("hi there", NOW, { contactName: null }), [note("hi there")], [])).toBeNull();
  });

  it("matches a text without readable words to its notification", () => {
    expect(new TextNotices().text(text("\uFFFD"), [note("see you")], [DANA])).toBeNull();
  });
});

describe("history isn't news", () => {
  it("goes by when the phone sent it, a slow look included", () => {
    expect(isFreshText(text("a", NOW, { sentAt: local(NOW - 35_000) }))).toBe(true);
    expect(isFreshText(text("a", NOW, { sentAt: local(NOW - 3 * 60_000) }))).toBe(false);
    expect(isFreshText(text("a", NOW, { sentAt: null }))).toBe(true);
  });
  it("tells nothing for a caught-up text", () => {
    expect(new TextNotices().text(text("a", NOW, { sentAt: local(NOW - 60 * 60_000) }), [], [DANA])).toBeNull();
  });
});
