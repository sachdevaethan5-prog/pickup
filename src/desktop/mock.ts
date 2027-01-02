// Made-up pop-ups for the browser preview: /desktop.html?popups=text,missed. And what an AI tool asks: &ask=tap.
import { MESSAGES_APP } from "../lib/format";
import type { DevToolsConfirm, DevToolsConfirmPhone, PopupCard } from "../types/protocol";

const EMPTY: Omit<PopupCard, "key" | "what"> = {
  title: "",
  name: "",
  lines: [],
  count: 1,
  tag: "",
  appId: "",
  came: 0,
  code: null,
  reply: false,
  replies: [],
  open: false,
  markRead: false,
  callBack: false,
  clear: false,
  again: false,
  faces: [],
  by: [],
  dont: false,
};
const LONG = "Can you do Thursday at 10 instead? The delivery truck is booked on Wednesday.";
const text = (title: string, lines: string[], more: Partial<PopupCard> = {}): Partial<PopupCard> & Pick<PopupCard, "what"> => ({
  what: "message", title, lines, count: lines.length, appId: MESSAGES_APP, reply: true, markRead: true, ...more,
});
const group = (title: string, by: string[], lines: string[], faces: string[], more: Partial<PopupCard> = {}) =>
  text(title, lines, { by, faces, markRead: false, ...more });
const LAKE = "Lake house weekend";
const SUGGESTED = ["Thursday at 10 works", "Can't do Thursday", "Call you in a bit"];

/** What `src-tauri/src/toast/list.rs` makes of the ones `toast/pretend.rs` shows, and of a few follow-ups. */
export const POPUPS: Record<string, Partial<PopupCard> & Pick<PopupCard, "what">> = {
  text: text("Dana Whitlock", [LONG], { replies: SUGGESTED }),
  photo: text("Lena Marsh", ["📷 Photo"]),
  late: text("Priya Nair", ["Running ten minutes late, start without me."], { replies: ["No problem", "See you soon"] }),
  three: text("Dana Whitlock", ["Are you at your desk?", "Quick question about the order", LONG], { replies: SUGGESTED }),
  several: text("Tom Okafor", ["Send me the price list when you can."], { reply: false, open: true }),
  remind: text("Dana Whitlock", [LONG], { tag: "Reminder", replies: SUGGESTED }),
  number: text("(555) 010-0177", ["Is this still your number?"], { reply: false }),
  long: { what: "app", title: "Mail", name: "Riverside Bar", lines: ["<b>Hello</b> <img src=x onerror=alert(1)> see https://example.com/menu?a=1&b=2\nThe new menu starts on Monday. We moved the tasting to the back room, so come in through the side door."], clear: true },
  app: { what: "app", title: "Parcel Path", name: "Out for delivery", lines: ["Your parcel arrives today between 2 and 4 PM."], clear: true },
  missed: { what: "missedCall", title: "Marcus Bell", lines: ["mobile"], callBack: true, clear: true },
  code: { what: "code", name: "Northgate Bank", lines: ["Your Northgate Bank code is 482193."], code: "482193", clear: true },
  battery: { what: "battery", title: "iPhone battery low", lines: ["10% left. Time to charge it."] },
  typed: { what: "info", title: "Code typed", lines: ["From Northgate Bank"] },
  waiting: { what: "waiting", title: "Look at your iPhone to open Books" },
  away: { what: "summary", title: "While you were away", lines: ["3 texts, 1 missed call"] },
  group: group(LAKE, ["Dana"], ["Who can drive on Friday?"], ["Dana Whitlock", "Marcus Bell"]),
  writers: group(LAKE, ["Dana", "Marcus", "Priya"], ["Who can drive on Friday?", "I can take four people.", "Then I bring the food. Is there an oven?"], ["Dana Whitlock", "Marcus Bell"]),
  noname: group("Tom, Lena and others", ["Lena"], ["Running ten minutes late."], ["Tom Okafor", "Lena Marsh"], { reply: false, open: true }),
  street: group("Potluck planning for the whole street, second Saturday", ["Tom"], ["📷 Photo"], ["Lena Marsh", "Tom Okafor"], { count: 2 }),
  numbers: group("Allotment keys", ["(555) 010-0177"], ["Is the gate locked at night?"], ["Marcus Bell", "(555) 010-0177"]),
  gsending: { what: "busy", title: `Sending to ${LAKE} on your iPhone…`, name: LAKE },
  gsent: { what: "line", title: "Sent to Potluck planning for the whole street, second Saturday", name: "Potluck planning for the whole street, second Saturday" },
  unlock: { what: "waiting", title: "Unlock your iPhone", lines: [`Then your text goes to ${LAKE}.`], dont: true },
  gmaybe: { what: "failed", title: `May have sent to ${LAKE}`, lines: ["Check your iPhone before you send it again."] },
  gunsent: { what: "failed", title: `Not sent to ${LAKE}`, lines: ["Your iPhone stayed locked. Your words are kept."], again: true },
  unsent: { what: "failed", title: "Not sent to Dana Whitlock", lines: ["Your iPhone didn't send that text. Your words are kept."], again: true },
  nocall: { what: "failed", title: "Couldn't call Marcus Bell", lines: ["Your iPhone didn't start the call."], again: true, callBack: true },
  noline: { what: "failed", title: "Couldn't call Dana Whitlock", name: "Dana Whitlock", lines: ["Pickup can't reach your iPhone right now."] },
  oncall: { what: "failed", title: "Couldn't call Dana Whitlock", name: "Dana Whitlock", lines: ["You're already on a call."] },
  unsure: { what: "failed", title: "Call not made", lines: ["Your CRM didn't confirm it. Press Call there again."] },
  sent: { what: "line", title: "Sent to Dana Whitlock" },
  copied: { what: "line", title: "482193 copied, from Northgate Bank" },
  calling: { what: "busy", title: "Calling Marcus Bell on your iPhone…" },
};

/** As Rust sends them while the screen is shared: only the app or what it is. Pickup's own words stay. */
function covered(c: PopupCard): PopupCard {
  const title = { message: "New message", code: "New message", missedCall: "Missed call", app: c.title }[c.what as "app"];
  if (!title) return c;
  return { ...EMPTY, key: c.key, came: c.came, what: c.what === "code" ? "message" : c.what, title };
}

/** `more` or `more5` among the names: that many don't fit. */
export function mockPopups(which: string | null, hidden: boolean): { cards: PopupCard[]; more: number } {
  const names = (which ?? "").split(",").filter(Boolean);
  const cards = names.filter((n) => n in POPUPS).map((n, i) => ({ ...EMPTY, came: Date.now(), ...POPUPS[n], key: i + 1 }));
  const more = names.find((n) => /^more\d*$/.test(n));
  return { cards: hidden ? cards.map(covered) : cards, more: more ? Number(more.slice(4) || 2) : 0 };
}

const row = (y: number, name: string) => `<rect x="16" y="${y}" width="361" height="52" rx="12" fill="#fff"/><text x="32" y="${y + 32}" font-size="17">${name}</text>`;
const SCREEN =
  `<svg xmlns="http://www.w3.org/2000/svg" width="393" height="852" font-family="Segoe UI"><rect width="393" height="852" fill="#f2f2f7"/>` +
  `<text x="16" y="110" font-size="32" font-weight="600">Groceries</text>${row(150, "Search")}${row(230, "Milk")}${row(290, "Eggs")}${row(350, "Coffee")}` +
  `<rect x="16" y="730" width="361" height="52" rx="12" fill="#0a84ff"/><text x="196" y="762" font-size="17" fill="#fff" text-anchor="middle">Share list</text></svg>`;
const step = (sentence: string, text: string | null = null) => ({ sentence, text });

/**
 * What an AI tool asks, by name: tap, type, steps, text, files, waiting (its picture never comes), arrives
 * (it comes after two seconds, as from Rust), small (a small button), long (a long text).
 */
export function mockAsk(which: string | null, arrived = false): DevToolsConfirm | null {
  const base = { id: 3, tool: "Claude Code (an AI tool)", expiresAt: Date.now() + 112_000 };
  const image = which === "waiting" || (which === "arrives" && !arrived) ? "" : `data:image/svg+xml,${encodeURIComponent(SCREEN)}`;
  const phone: Omit<DevToolsConfirmPhone, "sentence"> = { ...base, kind: "phone", text: null, steps: [], image, mark: { x: 41, y: 857, w: 919, h: 61 } };
  switch (which) {
    case "tap":
    case "waiting":
    case "arrives":
      return { ...phone, sentence: 'Tap "Share list" in Notes.' };
    case "small":
      return { ...phone, sentence: 'Tap "Eggs" in Notes.', mark: { x: 61, y: 350, w: 130, h: 42 } };
    case "type":
      return { ...phone, sentence: 'Type this into the field "Search" in Notes.', text: "oat milk", mark: { x: 41, y: 176, w: 919, h: 61 } };
    case "steps":
      return {
        ...phone,
        sentence: "Do these 5 steps, in this order.",
        steps: [step("Open Notes."), step('Tap "Search".'), step("Type this:", "oat milk"), step('Scroll down until "Groceries for Friday" shows.'), step('Tap "Groceries for Friday".')],
        mark: null,
      };
    case "text":
      return { ...base, kind: "text", toName: "Dana Whitlock", toAddress: "+15550100142", message: "Running 10 minutes late, start without me!" };
    case "long":
      return { ...base, kind: "text", toName: "Dana Whitlock", toAddress: "+15550100142", message: `${LONG}\n\n`.repeat(6).trim() };
    case "files":
      return {
        ...base,
        kind: "files",
        files: [
          { name: "report.pdf", size: 2_202_010, folder: "C:\\Users\\Jordan\\Projects\\harbor\\docs" },
          { name: "notes.txt", size: 1_804, folder: null },
        ],
      };
    default:
      return null;
  }
}
