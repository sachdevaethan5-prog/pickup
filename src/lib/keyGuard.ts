// The keyboard changes hands: an AI tool's card comes up while someone types to their iPhone, or goes
// away while a key is still down. Keys that were on their way to the one never count for the other,
// so none of them can press "Do it" or "Send", and the answer to a card is never typed on the phone.

/** Once there was no key for this long, the next one is meant for what has the keyboard now. */
export const QUIET = 600;

export function keyGuard(target: Pick<EventTarget, "addEventListener">) {
  let until: number | null = null;
  let card = false;
  const wait = () => (until = performance.now() + QUIET);
  const hear = (e: Event) => {
    if (until === null) return;
    // A key that was down before repeats for as long as it's held, and its first repeat can take a second.
    if (e.type === "keydown" && !(e as KeyboardEvent).repeat && performance.now() >= until) return void (until = null);
    wait();
    e.preventDefault();
    e.stopImmediatePropagation();
  };
  // Before anything on the page.
  for (const type of ["keydown", "keyup"]) target.addEventListener(type, hear, true);
  // A card brings the window to the front, away from whatever was being typed in.
  target.addEventListener("focus", () => card && wait());
  return (up: boolean) => {
    card = up;
    wait();
  };
}

/** Say it when a card comes or changes (true), and when it goes (false). */
export const cardIsUp = "addEventListener" in (globalThis.window ?? {}) ? keyGuard(window) : () => {};
