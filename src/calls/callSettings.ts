// What Settings › Calls says: the helper that has to
// be installed, what's in the way, and your CRM. Plain functions;
// `useCallSettings` has the presses, `CallSettings.vue` the look.

export type Trouble = { is: "headset"; name: string | null } | { is: "phoneLink" } | { is: "windowsUpdate" };

export interface CallSettings {
  on: boolean;
  /** `waiting`: finished calls it doesn't have yet. */
  crm: { name: string; address: string; running: boolean; waiting: number } | null;
  /** "Pickup Calls": whether it's installed, and whether Pickup came with a newer one. */
  helper: { shipped: boolean; installed: boolean; old: boolean; admin: boolean };
  troubles: Trouble[];
}

export type Reached = { is: "connected"; name: string } | { is: "notLocal" } | { is: "noAnswer" } | { is: "notACrm" };
/** `said`: Windows' own words when it failed. */
export interface Installed {
  is: "ok" | "declined" | "failed";
  said: string | null;
}

/** At the right of the row in Settings. */
export function callsValue(s: CallSettings | null): string {
  if (!s) return "";
  return !s.on || !s.helper.installed ? "Off" : s.troubles.length ? "Needs a look" : "On";
}

/** Where Pickup's card about the helper is. */
export type Step = "card" | "waiting" | "installing" | "declined" | "failed";
export interface Card {
  title: string;
  body: string;
  /** What the helper is, in a box of its own. */
  inset: boolean;
  lines: string[];
  button: string;
  busy: boolean;
}

const UNKNOWN = "Windows may call the publisher unknown for now. It's still Pickup.";
export function helperCard(step: Step, admin: boolean, said: string | null): Card {
  switch (step) {
    case "card":
      return {
        title: "One small helper first",
        body: "Windows gives a call's sound only to apps that were installed Windows' own way. Pickup wasn't, so it brings a small helper that is.",
        inset: true,
        lines: [
          admin
            ? "Windows then asks once if Pickup may install it. Press Yes."
            : "Windows then asks for an administrator's password, because this account isn't one. Somebody who has it types it once.",
          UNKNOWN,
        ],
        button: "Install Pickup Calls",
        busy: false,
      };
    case "waiting":
      return {
        title: admin ? "Press Yes in Windows' box" : "Windows wants a password",
        body: "If you can't see the box, look for a flashing shield on the taskbar.",
        inset: true,
        lines: [UNKNOWN],
        button: "Waiting for Windows…",
        busy: true,
      };
    case "installing":
      return {
        title: "Installing Pickup Calls",
        body: "This takes a moment. There's nothing more to press.",
        inset: true,
        lines: ["Calls can come to this PC as soon as it's done."],
        button: "Installing…",
        busy: true,
      };
    case "declined":
      return {
        title: "Nothing was installed",
        body: "Windows' box was closed without a yes, so calls stay on your iPhone. Ask again whenever you like.",
        inset: false,
        lines: [],
        button: "Ask again",
        busy: false,
      };
    case "failed":
      return {
        title: "Windows couldn't install it",
        body: "Pickup Calls isn't on this PC yet, so calls stay on your iPhone. Nothing else changed.",
        inset: false,
        lines: said ? [`Windows said: ${said}.`] : [],
        button: "Try again",
        busy: false,
      };
  }
}

export interface TroubleWords {
  title: string;
  body: string[];
  /** Where to click in Windows' settings. */
  path?: string[];
  button: string;
  /** The page of Windows' settings it opens. */
  opens: "optionalUpdates" | "bluetooth" | "apps";
  after?: string;
}
export function troubleWords(t: Trouble): TroubleWords {
  switch (t.is) {
    case "windowsUpdate":
      return {
        title: "Calls can't reach this PC right now",
        body: [
          "Your iPhone is connected, but Windows isn't passing its calls on. The likely reason is Windows' December update (KB5135566), which broke this for every app.",
          "KB5143899 fixes it, but Windows doesn't install it by itself. You find it under:",
        ],
        path: ["Windows Update", "Advanced options", "Optional updates"],
        button: "Open Windows Update",
        opens: "optionalUpdates",
        after: "Then restart this PC.",
      };
    case "headset":
      return {
        title: "A Bluetooth headset is connected to this PC",
        body: [`${t.name ? `That's ${t.name}. ` : ""}While it's connected, Windows keeps your calls on the iPhone. Disconnect it and calls come here again.`],
        button: "Open Bluetooth settings",
        opens: "bluetooth",
      };
    case "phoneLink":
      return {
        title: "Phone Link has the line",
        body: ["Windows' own Phone Link is still installed and takes your iPhone's calls first. Only one app can have them. Remove Phone Link and calls come here."],
        button: "Open installed apps",
        opens: "apps",
      };
  }
}

/** Why an address wasn't taken. */
export function addressError(r: Reached): string | null {
  switch (r.is) {
    case "connected":
      return null;
    case "notLocal":
      return "That address isn't on this PC. Pickup only connects to a CRM that runs right here, so its address starts with http://127.0.0.1 or http://localhost.";
    case "notACrm":
      return "Something answered there, but it isn't a CRM Pickup can talk to. Check the address, or see how to connect your own.";
    case "noAnswer":
      return "Nothing answered at that address. Is your CRM open? Check the number at the end too.";
  }
}

export function waitingWords(n: number): string {
  if (n > 1) return `${n} calls are waiting safely on this PC. They go over by themselves when you open it.`;
  if (n === 1) return "1 call is waiting safely on this PC. It goes over by itself when you open it.";
  return "Nothing is waiting. Calls from now on are kept safely on this PC until you open it.";
}
