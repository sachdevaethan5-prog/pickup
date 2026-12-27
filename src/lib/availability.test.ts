import { describe, expect, it } from "vitest";
import { callsEmptyHint, dialable, replyUnavailable, TEXTS_OFF, TEXTS_RECONNECTING, TEXTS_UNREACHABLE } from "./availability";
import type { DeviceStatus } from "../types/protocol";

const UP: DeviceStatus = {
  radio: "on",
  peripheralSupported: true,
  advertising: "on",
  device: { id: "x", name: "iPhone", model: null },
  connection: "connected",
  battery: 76,
  services: { notifications: true, media: true, battery: true, messages: true },
  lastError: null,
  lastErrorAt: null,
  pairingStale: false,
  awaitingPhoneAllow: false,
  awaitingUnlock: false,
  reconnecting: false,
  messagesError: null,
  contactsError: null,
  contactsShared: true,
  contactsOff: false,
  textsPairing: "ok",
  textsDevice: "iPhone",
  liveTexts: "off",
};
const textsDown = { ...UP, services: { ...UP.services, messages: false } };
// Long enough after connecting that the texts switch isn't still "checking".
const ctx = { now: 10 * 60_000, connectedSince: 0, messagesSince: null, savedContacts: 0 };

it("a PC that leaves texts to another one doesn't call either, and calls again once it's switched back", () => {
  expect(dialable({ dialing: true, notificationsOnly: false })).toBe(true);
  expect(dialable({ dialing: true, notificationsOnly: true })).toBe(false);
  expect(dialable({ dialing: false, notificationsOnly: false })).toBe(false);
});

describe("replyUnavailable", () => {
  it("says nothing while texts work", () => {
    expect(replyUnavailable({ ...UP, textsWereConnected: true }, ctx)).toBeNull();
  });

  it("says what the phone panel says when the iPhone forgot this PC, not where else to look", () => {
    const said = replyUnavailable({ ...UP, services: { ...UP.services, messages: false }, connection: "disconnected", pairingStale: true, textsPairing: "broken" }, ctx);
    expect(said).toBe("Your iPhone forgot this PC. Pair again to reconnect.");
  });

  it("calls a drop after texts worked a reconnect (the iPhone closes message access now and then)", () => {
    expect(replyUnavailable({ ...textsDown, textsWereConnected: true }, ctx)).toBe(TEXTS_RECONNECTING);
  });

  it("says it was chosen when texts are off on this PC, not that something is wrong", () => {
    const off = { ...textsDown, textsOff: true, messagesError: "refused", contactsError: "refused" };
    expect(replyUnavailable(off, ctx)).toBe(TEXTS_OFF);
    expect(callsEmptyHint(off, ctx)).toBe(TEXTS_OFF);
  });

  it("says plainly when texts stay unreachable after several tries", () => {
    expect(replyUnavailable({ ...textsDown, textsWereConnected: true, textsUnreachable: true }, ctx)).toBe(TEXTS_UNREACHABLE);
  });

  it("keeps the setup wording only before texts have ever connected with this phone", () => {
    expect(replyUnavailable(textsDown, ctx)).toMatch(/hasn't opened message access yet/);
  });

  it("puts the phone being away, and the phone's own reason, first", () => {
    expect(replyUnavailable({ ...textsDown, textsWereConnected: true, connection: "disconnected" }, ctx)).toMatch(
      /once your iPhone reconnects/,
    );
    expect(replyUnavailable({ ...textsDown, textsWereConnected: true, messagesError: "turn on Show Notifications." }, ctx)).toBe(
      "Turn on Show Notifications.",
    );
  });
});
