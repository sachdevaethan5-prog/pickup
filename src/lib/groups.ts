// What a group is called and what's said about it (src-tauri groups). Pickup learns who is in a group as
// they write, so it can never be sure that it knows everyone, and all of these say so.
import { isAddressLike } from "./address";
import { cleanName, firstName, formatAddress } from "./format";
import type { TextGroup } from "../types/protocol";

type Member = TextGroup["members"][number];

/** Their name, or their number as people write it. */
export const memberName = (m: Member): string => (isAddressLike(m.name) ? formatAddress(m.name) : cleanName(m.name));
/** The number or email Pickup can write to and call, if it knows one. */
export const memberAddress = (m: Member): string | null => (isAddressLike(m.who) ? m.who : null);
/** The two people on its picture. */
export const groupFaces = (g: TextGroup): string[] => g.members.slice(0, 2).map(memberName);

/** With you in it. */
export const peopleCount = (g: TextGroup): string => `At least ${g.members.length + 1} people`;
/** "At least 3 people: Dana, Marcus and you" */
export const peopleLine = (g: TextGroup): string =>
  g.members.length ? `${peopleCount(g)}: ${g.members.map((m) => firstName(memberName(m))).join(", ")} and you` : "A group";

const OTHERS = " and others";
/** A long name in two parts: what may be cut, and the end that always shows. */
export const cutName = (title: string): [string, string] =>
  title.endsWith(OTHERS) ? [title.slice(0, -OTHERS.length), OTHERS] : [title, ""];

/** By its name, or by somebody in it. `query` in small letters. */
export const findsGroup = (g: TextGroup, query: string): boolean =>
  [g.name ?? "", ...g.members.map(memberName)].some((n) => n.toLowerCase().includes(query));
