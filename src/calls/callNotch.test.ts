import { describe, expect, it } from "vitest";
import { current, HAND, phase, strip, talkedFor, unnamed, who, withCall, type Around, type Hand, type Phase } from "./callNotch";
import { callQuestion, type LiveCall } from "./calls";
import { mockCall } from "./mock";

const NUMBER = { number: "+15550100177", name: null, inCrm: false, place: null, person: false };
const HIDDEN = { ...NUMBER, number: null, name: "No Caller ID", inCrm: null };
const ALL: Around = { crm: true, canPlayHere: true, two: false };
const maybe = (over: Partial<LiveCall>, around: Partial<Around>, at: Phase = "call") => strip(mockCall(over), at, HAND, { ...ALL, ...around });
const say = (over: Partial<LiveCall>, hand: Partial<Hand> = {}, at: Phase = "call") => strip(mockCall(over), at, { ...HAND, ...hand }, ALL)!;
const after = (over: Partial<NonNullable<LiveCall["after"]>> = {}) => ({ endedAt: 70_000, talked: true, recorded: true, stopped: false, failed: false, saved: true, ...over });

describe("who it is", () => {
  it("names the bar and the number, or says what's missing", () => {
    expect(who(mockCall())).toEqual({ name: "Dana Whitlock", first: "Dana", hidden: false, where: "Riverside Bar", detail: "Riverside Bar, (555) 010-0142" });
    expect(who(mockCall(NUMBER))).toMatchObject({ name: "(555) 010-0177", first: null, detail: "Not in your CRM" });
    expect(who(mockCall(HIDDEN))).toMatchObject({ name: "No Caller ID", hidden: true, detail: "Hidden number" });
  });

  it("claims nothing about the CRM before it answered, and gives a company no first name", () => {
    expect(who(mockCall({ inCrm: null, place: null })).detail).toBe("(555) 010-0142");
    expect(who(mockCall({ name: "Keystone Tap", place: null, person: false })).first).toBeNull();
  });
});

describe("the strip", () => {
  it("has the light only while something records", () => {
    expect(say({ recording: true })).toEqual({ look: "rec", title: "Recording", buttons: ["stop"] });
    for (const c of [{}, { problem: "sound" }, { here: false }] as const) expect(say(c).look).toBe("off");
  });

  it("offers Record for whoever it is, in one press, also while the call is on the iPhone", () => {
    for (const c of [{}, NUMBER, HIDDEN, { number: "+12155550199" }, { here: false }]) expect(say(c)).toMatchObject({ look: "off", buttons: ["record"] });
    expect([say({}).text, say({ here: false }).text]).toEqual(["A recording goes to your CRM.", "The call is on your iPhone. Record brings it to this PC."]);
    // This PC can't take the call, or there's no line to bring it with.
    for (const s of [maybe({ here: false }, { canPlayHere: false }), maybe({ here: null }, {})]) expect(s).toMatchObject({ text: "The call is on your iPhone.", buttons: [] });
  });

  it("has a title only for what records, starts, asks or went wrong", () => {
    const plain = [say({}), say({ here: false }), say({ state: "held" }), maybe({}, { two: true })!, say({ state: "dialing" }, {}, "calling")];
    for (const s of plain) expect([s.title, s.look]).toEqual([undefined, "off"]);
  });

  it("says that it's starting, and before they answer that it will", () => {
    expect(say({ armed: true, here: false })).toMatchObject({ look: "busy", title: "Starting to record", text: "The call is coming to this PC.", buttons: [] });
    const calling = (over: Partial<LiveCall>) => say({ state: "dialing", ...over }, {}, "calling");
    expect(calling({})).toMatchObject({ text: "A recording goes to your CRM.", buttons: ["record"] });
    expect(calling({ here: false }).text).toBe("Record brings the call to this PC when they answer.");
    expect(calling({ armed: true })).toMatchObject({ title: "Records when Dana answers", text: undefined, buttons: ["cancel"] });
    expect(calling({ armed: true, here: false }).text).toBe("The call comes to this PC then.");
  });

  it("asks by itself whether to record, in the small shape too", () => {
    const asks = { title: "Record this call?", question: true, buttons: ["record", "no"] };
    expect(say({ asks: true })).toMatchObject({ ...asks, text: undefined });
    // The question goes when Rust says so, not with what was said long enough before.
    expect(say({ asks: true }, { quiet: true })).toMatchObject(asks);
    expect(say({ asks: true, here: false })).toMatchObject({ ...asks, text: "It comes to this PC to record." });
    expect(say({ asks: true, recording: true }).title).toBe("Recording");
  });

  it("says why it isn't recording, with Try again", () => {
    for (const problem of ["phone", "sound", "disk"] as const) {
      const s = say({ problem, here: problem === "phone" ? false : true });
      expect(s).toMatchObject({ title: "Not recording", question: true, buttons: ["again"] });
      expect(s.text).toMatch(/\.$/);
      expect(say({ problem }, { quiet: true })).toMatchObject({ question: false, buttons: ["again"] });
    }
    // Also when there's no line at all.
    expect(say({ problem: "phone", here: null }).buttons).toEqual(["again"]);
  });

  it("has no button while Bluetooth is down, two calls go on, or this one is on hold", () => {
    expect(say({ state: "unknown" }).buttons).toEqual([]);
    expect(maybe({}, { two: true })).toMatchObject({ look: "off", text: "Pickup records one call at a time.", buttons: [] });
    expect(maybe({ state: "held" }, {})).toMatchObject({ look: "off", buttons: [] });
  });

  it("names nobody while the screen is shared", () => {
    const shown = unnamed(mockCall({ state: "dialing", armed: true }));
    expect(strip(shown, "calling", HAND, ALL)!.title).toBe("Records when they answer");
  });

  it("says nothing about recording without a CRM", () => {
    for (const c of [{}, { state: "held" }, { here: false }, { muted: true }] as const) expect(maybe(c, { crm: false })).toBeNull();
    expect(maybe({ state: "dialing" }, { crm: false }, "calling")).toBeNull();
    for (const crm of [true, false]) expect(maybe({ state: "unknown" }, { crm })?.title).toBe("Lost your iPhone");
  });
});

describe("after a call", () => {
  const at = (over: Partial<LiveCall>, around: Partial<Around> = {}) => phase(mockCall({ state: "over", ...over }), { ...ALL, ...around });

  it("says it's saved only once the CRM has it", () => {
    expect(at({ after: after({ saved: null }) })).toBe("ended");
    expect(at({ after: after({ saved: false }) })).toBe("waiting");
    expect(at({ after: after() })).toBe("saved");
  });

  it("says what went along", () => {
    const text = (over: Partial<LiveCall>) => say({ after: after(), ...over }, {}, "saved").text;
    expect(text({})).toBe("The summary is on its way.");
    expect(text({ note: "x" })).toBe("Your note is in there too. The summary is on its way.");
    expect(text({ note: "x", after: after({ stopped: true }) })).toBe("Up to where it stopped. The summary is on its way.");
    // Only a note waits: nothing about a recording that isn't there.
    expect(say({ note: "x", after: after({ recorded: false, saved: false }) }, {}, "waiting").text).toMatch(/^It's closed. Your note is safe here/);
  });

  it("just goes when nothing was recorded, but for a note", () => {
    for (const saved of [null, false, true]) expect(at({ after: after({ recorded: false, saved }) })).toBeNull();
    const noted = (saved: boolean | null) => at({ note: "x", after: after({ recorded: false, saved }) });
    expect([null, false, true].map(noted)).toEqual(["ended", "waiting", "noted"]);
    expect(at({ after: after({ recorded: false, saved: null }) }, { crm: false })).toBeNull();
  });

  it("says so when Record was pressed and nothing came of it", () => {
    for (const saved of [null, false, true]) expect(at({ note: "x", after: after({ recorded: false, failed: true, saved }) })).toBe("failed");
  });

  it("says nothing about a call nobody took, or another app's", () => {
    expect(at({ after: after({ talked: false, recorded: false }) })).toBeNull();
    expect(at({ otherApp: "com.apple.facetime", after: after() })).toBeNull();
    expect(phase(mockCall({ state: "ringing" }), ALL)).toBeNull();
  });
});

describe("before a call", () => {
  const card = { number: "+15550100142", name: "Dana Whitlock", place: "Riverside Bar", person: true, inCrm: true };

  it("asks by the name there is", () => {
    expect(callQuestion(card)).toBe("Call Dana at Riverside Bar?");
    expect(callQuestion({ ...card, name: null, place: null, person: false })).toBe("Call (555) 010-0142?");
    expect(callQuestion({ ...card, name: "Riverside Bar", person: false })).toBe("Call Riverside Bar?");
  });
});

describe("the time", () => {
  it("counts from when they were connected, stands still after, and isn't made up", () => {
    const c = mockCall({ connectedAt: 10_000 });
    expect(talkedFor(c, 262_900)).toBe(252);
    expect(talkedFor({ ...c, after: after() }, 999_999)).toBe(60);
    expect(talkedFor({ ...c, connectedAt: null }, 262_900)).toBeNull();
  });
});

describe("its place in the notch", () => {
  const all = { unlock: true, code: true, drop: true, text: true, track: true };
  const none = { unlock: false, code: false, drop: false, text: false, track: false };

  it("leaves everything as it was without a call", () => {
    expect(withCall(all, null)).toBe("unlock");
    expect(withCall(none, null)).toBe("rest");
  });

  it("gives way to unlocking, and to a code unless its card is open", () => {
    for (const hold of ["open", "asks", "quiet"] as const) expect(withCall(all, hold)).toBe("unlock");
    const code = { ...all, unlock: false };
    expect([withCall(code, "open"), withCall(code, "asks"), withCall(code, "quiet")]).toEqual(["call", "code", "code"]);
  });

  it("lets a new text lie over the small shape only, and keeps the rest for later", () => {
    const text = { ...all, unlock: false, code: false };
    expect([withCall(text, "open"), withCall(text, "asks"), withCall(text, "quiet")]).toEqual(["call", "call", "text"]);
    expect(withCall({ ...none, drop: true, track: true }, "quiet")).toBe("call");
  });

  it("is about the newest call going on, then the last one with something to say", () => {
    const [a, b] = [mockCall({ uuid: "a" }), mockCall({ uuid: "b" })];
    const [ringing, done] = [mockCall({ uuid: "r", state: "ringing" }), mockCall({ uuid: "d", state: "over" })];
    expect(current([a, b, ringing, done], () => true)?.uuid).toBe("b");
    expect(current([done, ringing], () => true)?.uuid).toBe("d");
    expect(current([done, ringing], () => false)).toBeNull();
    expect(current([mockCall({ otherApp: "com.apple.facetime" })], () => true)).toBeNull();
  });
});
