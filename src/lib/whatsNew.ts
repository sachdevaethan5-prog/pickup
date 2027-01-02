// What's new: the short, end-user release notes Pickup shows once after it updates, and the pure
// logic for deciding which entries to show. This is NOT the developer CHANGELOG.md (PR numbers,
// caveats, known limits) — it's a handful of friendly lines per release, written for the person
// using it.
//
// ⚠️ EVERY RELEASE: add an entry here, newest first, and keep the top version in step with
//    package.json / tauri.conf.json. An entry whose version is newer than the installed app is
//    held back until the app actually reaches it.

/** One release's notes, as shown in the "What's new" card. */
export interface ReleaseNote {
  /** Dotted version, e.g. "0.5.8" — must match the app version it ships in. */
  version: string;
  /** One friendly line summarising the release. */
  title: string;
  /** 1 to 6 short bullets, each a thing the person can now do. */
  highlights: string[];
}

/** Newest first. The first entry's version is the one that ships next. */
export const RELEASE_NOTES: ReleaseNote[] = [
  {
    version: "0.2.0",
    title: "Pickup fits beside your other windows",
    highlights: [
      "The window goes much smaller now, down to half a laptop screen or a third of a big one. Messages then shows the list or one conversation, with a way back.",
      "When an AI tool asks to tap, type or send, the question comes down at the top of your screen and you answer it there. Pickup's window stays where it is.",
      "A new switch in Settings, AI tools: Tap and type without asking. It starts off. What sends, buys, deletes or changes something still asks.",
      "After the iPhone's Wi-Fi link drops, it comes back by itself. Before, Focus, Wi-Fi and signal in the bar stood still until Pickup was restarted.",
      "If you use the phone's screen, get the newer agent-iphone too. It is a separate program, so Pickup can't update it: github.com/sachdevaethan5-prog/agent-iphone/releases",
      "A missed call reaches a linked CRM once, not twice.",
    ],
  },
  {
    version: "0.1.1",
    title: "A small fix",
    highlights: [
      "A part that reads data is newer. The old one could be made to crash Pickup. Nothing of yours could get out.",
    ],
  },
  {
    version: "0.1.0",
    title: "Your iPhone, picked up",
    highlights: [
      "Texts and calls come to your PC. Everything else stays on the phone unless you choose it in Settings.",
      "A verification code opens in its own window by itself, already copied, without taking the keyboard.",
      "Sign-in requests like Duo come up the same way, with the phone's own buttons when it offers them.",
    ],
  },
];

/** Parse a dotted version into numbers; non-numeric parts become 0. */
function parts(version: string): number[] {
  return version.split(".").map((p) => {
    const n = Number.parseInt(p, 10);
    return Number.isNaN(n) ? 0 : n;
  });
}

/** True for a string that looks like a dotted version (at least one number). */
export function isVersion(value: string | null | undefined): value is string {
  return typeof value === "string" && /^\d+(\.\d+)*$/.test(value.trim());
}

/**
 * Compare two dotted versions numerically. Returns a negative number when `a` is older than `b`,
 * 0 when they're equal, a positive number when `a` is newer. Missing trailing parts count as 0,
 * so "0.5" === "0.5.0" and "0.5.9" > "0.5.8".
 */
export function compareVersions(a: string, b: string): number {
  const pa = parts(a);
  const pb = parts(b);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i++) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return 0;
}

/** Release notes at or below `current`, newest first (what the About link reopens). */
export function notesUpTo(notes: ReleaseNote[], current: string): ReleaseNote[] {
  if (!isVersion(current)) return [...notes].sort((a, b) => compareVersions(b.version, a.version));
  return notes
    .filter((n) => compareVersions(n.version, current) <= 0)
    .sort((a, b) => compareVersions(b.version, a.version));
}

/**
 * Which notes to show on launch, newest first: entries at or below the running version and newer
 * than the last version the user saw. Empty when there's nothing new to show — the user has
 * already seen this version (or a newer one), the version can't be read, or `lastSeen` is null (a
 * fresh install, which the caller records silently rather than greeting with a card).
 *
 * When several versions were skipped it returns them all newest-first, so the card can show the
 * newest prominently and collapse the rest.
 */
export function whatsNewToShow(notes: ReleaseNote[], current: string | null, lastSeen: string | null): ReleaseNote[] {
  if (!isVersion(current) || lastSeen === null) return [];
  // A stored value that isn't a version (corruption) is treated as "nothing seen yet": show
  // everything up to the current version rather than silently skipping the card forever.
  const seen = isVersion(lastSeen) ? lastSeen : null;
  return notesUpTo(notes, current).filter((n) => seen === null || compareVersions(n.version, seen) > 0);
}
