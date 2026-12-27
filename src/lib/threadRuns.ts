// How a conversation's bubbles sit together: messages from one person close up into a run, the
// other person's start a new one, and a time heads the thread only after a pause or on a new day.
import { clockTime, dayLabel } from "./format";

/** A pause longer than this gets its own time heading. */
const PAUSE_MS = 60 * 60 * 1000;

export interface Spot {
  /** "Today 3:42 PM", above this item, or null. */
  stamp: string | null;
  /** The first / last bubble of a run. */
  first: boolean;
  last: boolean;
}

/** Where each of `items` from index `from` on sits, judged against the whole conversation. */
export function spots(items: ReadonlyArray<{ at: Date; out: boolean; who?: string }>, from = 0, now = new Date()): Spot[] {
  const headed = (i: number) => {
    if (i === 0) return true;
    const gap = items[i].at.getTime() - items[i - 1].at.getTime();
    return gap > PAUSE_MS || items[i].at.toDateString() !== items[i - 1].at.toDateString();
  };
  const starts = (i: number) => headed(i) || items[i].out !== items[i - 1].out || items[i].who !== items[i - 1].who;
  return items.slice(from).map((item, n) => {
    const i = from + n;
    return {
      stamp: headed(i) ? `${dayLabel(item.at, now)} ${clockTime(item.at)}` : null,
      first: starts(i),
      last: i === items.length - 1 || starts(i + 1),
    };
  });
}
