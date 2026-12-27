// The Now Playing cover. The phone never sends artwork, so while Show album art is on the album is
// looked up in Apple's public catalog through the backend (`album_art`, which caches it on disk,
// debounces skips and rate-limits lookups).

import { defineStore } from "pinia";
import { computed, shallowRef, watch } from "vue";
import { api } from "../lib/ipc";
import { latestOnly, pendingKey } from "../lib/latest";
import { useTugStore } from "./tug";

/** Covers kept in memory for albums played this session (the disk cache holds the rest). */
const MEMO_COVERS = 12;

export const useAlbumArtStore = defineStore("albumArt", () => {
  const tug = useTugStore();

  /** The album to look up: only for a song on show, and only with both names to send. */
  const album = computed(() => {
    if (!tug.settings.albumArt || !tug.status.services.media || tug.nowPlaying.title == null) return null;
    const artist = tug.trackView.artist?.trim();
    const name = tug.trackView.album?.trim();
    return artist && name ? { artist, name, key: `${artist.toLowerCase()}\n${name.toLowerCase()}` } : null;
  });

  /** Answers by album this session: a data URI, or null when Apple has no cover for it. */
  const covers = shallowRef(new Map<string, string | null>());
  const lookups = latestOnly();
  const pending = pendingKey();

  watch(
    [() => album.value?.key, () => tug.pageVisible],
    ([key, visible]) => {
      // Hidden in the tray: nothing is looked up; the song showing when tug comes back is.
      if (!key || !visible || !album.value || covers.value.has(key) || pending.has(key)) return;
      const live = lookups.begin();
      const done = pending.begin(key);
      api
        .albumArt(album.value.artist, album.value.name)
        .then((src) => {
          // A newer lookup replaced this one (the backend gave up on it, so its empty answer
          // means nothing): it isn't kept.
          if (!live()) return;
          covers.value = new Map([...covers.value, [key, src] as const].slice(-MEMO_COVERS));
        })
        // Offline or the lookup failed: the placeholder, asked again next time the album plays.
        .catch(() => undefined)
        // Only this lookup's own mark: an older one ending late never clears a newer one's.
        .finally(done);
    },
    { immediate: true },
  );

  /** The cover to show, or null for the placeholder. */
  const src = computed(() => (album.value ? (covers.value.get(album.value.key) ?? null) : null));

  return { src };
});
