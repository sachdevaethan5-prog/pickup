// The mouse wheel as a finger on the phone, for the live phone. iOS only scrolls for a finger, so one
// goes down where the mouse is and follows the wheel with a short glide.

export type Touch = { kind: "down" | "move" | "up"; x: number; y: number };

/** iOS takes a finger for a tap until it has moved this far. The list only starts to follow then, in
 *  points. */
const SLOP = 12;
/** How soon the finger has caught up with the wheel: a third is left after this long. */
const GLIDE = 55;
/** A finger that has arrived waits this long for the next notch before it goes up. It stands still by
 *  then, so the list stays where the wheel left it. */
const REST = 140;
/** Out of these, in points: a swipe from an edge goes back, or opens Control Centre or the switcher. */
const SIDE = 30;
const TOP = 70;
const BOTTOM = 60;

/** Everything in points of the phone's screen, and milliseconds. */
export class WheelFinger {
  private at: { x: number; y: number } | null = null;
  private left = { x: 0, y: 0 };
  private mouse = { x: 0, y: 0 };
  private then = 0;
  private busy = 0;
  /** It's down and hasn't moved. Going up like that would be a tap. */
  private fresh = false;
  private way = "";
  private turned = false;

  constructor(private readonly size: () => { width: number; height: number }) {}

  get active(): boolean {
    return this.at !== null || this.left.x !== 0 || this.left.y !== 0;
  }

  turn(dx: number, dy: number, x: number, y: number, now: number): void {
    if (!this.active) this.then = now;
    this.mouse = { x, y };
    this.busy = now;
    const along = Math.abs(dx) > Math.abs(dy) ? "x" : "y";
    const by = along === "x" ? -dx : -dy;
    if (by === 0) return;
    // One finger only ever goes one way, so it never ends where it began. The other way starts at once,
    // without what was left.
    const way = along + Math.sign(by);
    if (way !== this.way) {
      this.turned = this.at !== null && !this.fresh;
      this.way = way;
      this.left = { x: 0, y: 0, [along]: this.at && this.fresh ? Math.sign(by) * SLOP : 0 };
    }
    this.left[along] += by;
  }

  /** What the finger does by now. Called for every picture the window draws. */
  step(now: number): Touch[] {
    const gone = now - this.then;
    this.then = now;
    const along = this.left.x !== 0 ? "x" : "y";
    const left = this.left[along];
    if (this.turned) {
      this.turned = false;
      if (this.at) return this.lift();
    }
    if (!this.at) {
      if (left === 0) return [];
      this.at = this.start(along, Math.sign(left));
      this.left[along] += Math.sign(left) * SLOP;
      this.fresh = true;
      return [{ kind: "down", ...this.at }];
    }
    if (left === 0) return now - this.busy < REST ? [] : this.lift();
    let by = left * (1 - Math.exp(-gone / GLIDE));
    // The first move makes it a scroll, before anything under it can count it as a press.
    if (Math.abs(by) < 1 || Math.abs(left) <= SLOP) by = left;
    else if (this.fresh) by = Math.sign(left) * Math.max(Math.abs(by), SLOP);
    this.fresh = false;
    const [from, to] = this.room(along);
    const next = Math.min(to, Math.max(from, this.at[along] + by));
    const stuck = next !== this.at[along] + by;
    this.at = { ...this.at, [along]: next };
    this.left[along] = left - by;
    this.busy = now;
    const move: Touch = { kind: "move", ...this.at };
    // At the edge a new finger takes over. This one is moving, so the list rolls on until then.
    return stuck ? [move, ...this.lift()] : [move];
  }

  /** The finger goes up now, and the rest is forgotten. */
  stop(): Touch[] {
    this.left = { x: 0, y: 0 };
    if (!this.at) return [];
    if (!this.fresh) return this.lift();
    this.at.y += this.at.y > this.size().height / 2 ? -2 * SLOP : 2 * SLOP;
    return [{ kind: "move", ...this.at }, ...this.lift()];
  }

  private lift(): Touch[] {
    const up: Touch = { kind: "up", ...this.at! };
    this.at = null;
    return [up];
  }

  private room(along: "x" | "y"): [number, number] {
    const { width, height } = this.size();
    return along === "x" ? [SIDE, width - SIDE] : [TOP, height - BOTTOM];
  }

  /** Where the mouse is, so that the list under it scrolls. In the middle when there's no way to go. */
  private start(along: "x" | "y", way: number): { x: number; y: number } {
    const inside = (axis: "x" | "y") => {
      const [from, to] = this.room(axis);
      return Math.min(to, Math.max(from, this.mouse[axis]));
    };
    const at = { x: inside("x"), y: inside("y") };
    const [from, to] = this.room(along);
    const space = way > 0 ? to - at[along] : at[along] - from;
    if (space < (to - from) / 3) at[along] = (from + to) / 2;
    return at;
  }
}
