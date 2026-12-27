// The music player at rest (NowPlayingCard): the last song this PC saw, kept so the foot of the
// phone panel has it again the next time Pickup starts, and what the player says while nothing
// plays. Pure, so it's tested.

export interface LastSong {
  title: string;
  artist: string | null;
  album: string | null;
}

export const LAST_SONG_KEY = "pickup.music.last";

/** Read it back, accepting only what the player can show. */
export function readLastSong(saved: string | null | undefined): LastSong | null {
  if (!saved) return null;
  try {
    const s = JSON.parse(saved) as Partial<Record<keyof LastSong, unknown>> | null;
    if (!s || typeof s.title !== "string" || !s.title.trim()) return null;
    const text = (v: unknown) => (typeof v === "string" && v.trim() ? v : null);
    return { title: s.title, artist: text(s.artist), album: text(s.album) };
  } catch {
    return null;
  }
}

/** The two lines of the player at rest: the last song, or what to do before there ever was one. */
export function restLines(last: LastSong | null): { title: string; line: string } {
  if (!last) return { title: "Nothing playing", line: "Press play to start your music" };
  return { title: last.title, line: last.artist ?? last.album ?? "Last played" };
}

/** Play was pressed at rest, the phone took it, and no player there started. */
export const NOTHING_STARTED = "Nothing started. Start a song on your iPhone once, then play works from here.";
