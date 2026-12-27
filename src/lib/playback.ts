// What the song really is when the phone's Spotify app plays on another device (Spotify Connect).
// Pure, so it's unit-tested.
//
// On Spotify Connect the iPhone's Spotify app reports the track oddly over AMS (seen on a real
// iPhone, 2026-10-07): the title is "Song • Artist" and the artist is "Listening on <device>".
// tug never shows that hint as an artist.

const LISTENING_ON = /^\s*listening on\s+(.+?)\s*$/i;
const BULLET = " • ";

/** The device in a "Listening on <device>" artist line (Spotify Connect), else null. */
export function connectHint(artist: string | null | undefined): string | null {
  const m = artist ? LISTENING_ON.exec(artist) : null;
  return m && m[1] ? m[1] : null;
}

/**
 * Spotify Connect on an iPhone in any language: the English "Listening on" is matched directly;
 * otherwise (the hint is localized, e.g. "Écoute sur Cuisine") it's recognised by its shape: the
 * phone names Spotify as the player, the title is "Song • Artist", and the artist line isn't part
 * of the title, as a real artist would be. Mirrors `is_connect_line` in `src-tauri/src/media_keys.rs`.
 */
export function isConnectLine(np: { title: string | null; artist: string | null; player?: string | null }): boolean {
  if (connectHint(np.artist)) return true;
  if (!np.player || !/spotify/i.test(np.player)) return false;
  const title = np.title?.trim() ?? "";
  const artist = np.artist?.trim() ?? "";
  const at = title.lastIndexOf(BULLET);
  if (!artist || at <= 0 || !title.slice(at + BULLET.length).trim()) return false;
  return !title.toLowerCase().includes(artist.toLowerCase());
}

export interface TrackLines {
  title: string | null;
  /** The real artist, or null to hide the line (never the "Listening on" hint). */
  artist: string | null;
  album: string | null;
  /** The phone's "Listening on <device>" hint, when it gave one. */
  hint: string | null;
}

/**
 * The title and artist to show. On Spotify Connect the phone's artist is a device hint and its
 * title is "Song • Artist", so it's split at its last " • " (artist lists use commas, so a bullet in
 * a song name stays in the song name). Anything else is shown exactly as the phone sent it.
 */
export function trackLines(np: { title: string | null; artist: string | null; album: string | null; player?: string | null }): TrackLines {
  // The device is only read from the English hint; a localized one still splits the title.
  const hint = connectHint(np.artist);
  if (!isConnectLine(np)) return { title: np.title, artist: np.artist, album: np.album, hint: null };
  const raw = np.title?.trim() ?? "";
  const at = raw.lastIndexOf(BULLET);
  if (at > 0) {
    const artist = raw.slice(at + BULLET.length).trim();
    return { title: raw.slice(0, at).trim(), artist: artist || null, album: np.album, hint };
  }
  return { title: np.title, artist: null, album: np.album, hint };
}
