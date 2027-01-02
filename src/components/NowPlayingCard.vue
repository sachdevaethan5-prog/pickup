<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from "vue";
import { FastForward, LoaderCircle, Pause, Play, Rewind, SkipBack, SkipForward, Speaker, ThumbsDown, ThumbsUp, Volume1, Volume2 } from "lucide-vue-next";
import { useTugStore } from "../stores/tug";
import { usePcAudioStore } from "../stores/pcAudio";
import { useAlbumArtStore } from "../stores/albumArt";
import { api } from "../lib/ipc";
import { createHoldRepeater, offersSkip, playPauseCommand, supportsDislike, supportsLike } from "../lib/media";
import { LAST_SONG_KEY, NOTHING_STARTED, readLastSong, restLines, type LastSong } from "../lib/lastSong";
import { volumeShown } from "../lib/volume";
import NowPlayingProgress from "./NowPlayingProgress.vue";
import NowPlayingVolume from "./NowPlayingVolume.vue";

// The music, at the foot of the phone panel, always: what the iPhone is playing, with the album's
// own picture washed over the card behind the controls. Nothing playing: the same player at rest,
// with the last song it saw (lib/lastSong) and a play button that starts music on the phone. With
// no cover to show it has Pickup's own record. It goes by the room it has (`np-room` in style.css):
// the big cover while there's room, a small one beside the title when there isn't.
const tug = useTugStore();
const pcAudio = usePcAudioStore();
const albumArt = useAlbumArtStore();
const np = computed(() => tug.nowPlaying);
const available = computed(() => tug.status.services.media && np.value.title != null);
const playing = computed(() => np.value.state === "playing");
// Playing on a speaker elsewhere, the phone sends "Listening on <device>" as the artist: shown as
// where it plays, never as a name (lib/playback).
const track = computed(() => tug.trackView);
const artistLine = computed(() => track.value.artist || (track.value.hint ? `On ${track.value.hint}` : track.value.album || "Unknown artist"));
const can = (c: string) => available.value && (np.value.available.length === 0 || np.value.available.includes(c as never));

// At rest: the last song this PC saw, kept for the next time Pickup starts.
const last = ref<LastSong | null>(readLastSong(localStorage.getItem(LAST_SONG_KEY)));
watch(
  () => (available.value ? track.value : null),
  (t) => {
    if (!t?.title) return;
    last.value = { title: t.title, artist: t.artist, album: t.album };
    localStorage.setItem(LAST_SONG_KEY, JSON.stringify(last.value));
  },
  { immediate: true },
);
const rest = computed(() => restLines(last.value));
const title = computed(() => (available.value ? track.value.title : rest.value.title));
const line = computed(() => (available.value ? artistLine.value : rest.value.line));
// Its cover: the one on show, or the last song's again (the backend keeps covers on disk).
const lastCover = ref<string | null>(null);
watch(
  () => albumArt.src,
  (src) => src && (lastCover.value = src),
  { immediate: true },
);
watch(
  [available, () => tug.settings.albumArt],
  ([playingNow, wanted]) => {
    if (!wanted) lastCover.value = null;
    const song = last.value;
    if (playingNow || !wanted || lastCover.value || !song?.artist || !song.album) return;
    void api
      .albumArt(song.artist, song.album)
      .then((src) => !available.value && (lastCover.value = src))
      .catch(() => undefined);
  },
  { immediate: true },
);
const cover = computed(() => (available.value ? albumArt.src : lastCover.value));

// Play at rest asks the phone to start its music. The phone takes the key either way, so whether
// a player there acted on it shows a moment later.
const starting = ref(false);
const reachable = computed(() => tug.connected && tug.status.services.media);
let startTimer: number | undefined;
async function play() {
  if (available.value) return void tug.media(playPauseCommand(np.value));
  if (starting.value) return;
  starting.value = true;
  const taken = await tug.media("play");
  window.clearTimeout(startTimer);
  startTimer = window.setTimeout(() => {
    if (starting.value && taken && !available.value) tug.notify("info", NOTHING_STARTED);
    starting.value = false;
  }, 5000);
}
watch(available, (now) => now && (starting.value = false));

// Play iPhone audio on this PC: while it's on (or connecting, or it dropped) a line says so, with
// the way out beside it.
const pc = computed(() => pcAudio.view);
const pcLine = computed(() => {
  if (pc.value.active) return pc.value.busy ? "Connecting to this PC…" : "Playing on this PC";
  // Trying again may not help here, so the card itself says what's wrong.
  if (pcAudio.status?.problem === "blocked") return pc.value.problem;
  return pc.value.problem ? "Not playing on this PC" : null;
});

// Press and hold for volume: one step on press, then a steady repeat (lib/media), stopping at either end.
const timers = { set: (fn: () => void, ms: number) => window.setTimeout(fn, ms), clear: (h: number) => window.clearTimeout(h) };
const volumeBar = ref<InstanceType<typeof NowPlayingVolume> | null>(null);
function holdButton(command: "volumeUp" | "volumeDown", atLimit: () => boolean) {
  const hold = createHoldRepeater(timers);
  const press = () => {
    volumeBar.value?.cancel(); // takes over from a drag on the bar that's still stepping
    hold.start(() => tug.media(command), atLimit);
  };
  const events = {
    pointerdown: press,
    pointerup: hold.stop,
    pointercancel: hold.stop,
    pointerleave: hold.stop,
    blur: hold.stop,
    // Ignore the keyboard's own repeat: our timer sets the pace.
    keydown: (e: KeyboardEvent) => {
      if ((e.key !== " " && e.key !== "Enter") || e.repeat) return;
      e.preventDefault();
      press();
    },
    keyup: hold.stop,
  };
  return { stop: hold.stop, events };
}
const down = holdButton("volumeDown", () => (np.value.volume ?? 1) <= 0);
const up = holdButton("volumeUp", () => (np.value.volume ?? 0) >= 1);
// Leaving the window ends a hold even without a pointer or key up.
function stopHolds() {
  down.stop();
  up.stop();
}
onMounted(() => {
  window.addEventListener("blur", stopHolds);
  document.addEventListener("visibilitychange", stopHolds);
});
onUnmounted(() => {
  window.removeEventListener("blur", stopHolds);
  document.removeEventListener("visibilitychange", stopHolds);
  stopHolds();
  window.clearTimeout(startTimer);
});
const showVolume = computed(() => volumeShown(np.value, tug.connected, available.value));
</script>

<template>
  <div class="np-room">
    <section :class="['np bark', !available && 'np-rest']" aria-label="Music on your iPhone" :title="title ?? undefined">
      <!-- The cover, out of focus, under a wash of bark so the words keep their contrast. -->
      <img v-if="cover" :src="cover" alt="" class="np-wash" aria-hidden="true" />
      <span v-if="cover" class="absolute inset-0 bg-bark/70" aria-hidden="true" />

      <div class="np-in">
        <div v-if="pcLine" class="flex items-center gap-2 text-[12px] text-ink">
          <Speaker :size="14" class="shrink-0" />
          <span class="min-w-0 flex-1 truncate" :title="pc.problem || undefined">{{ pcLine }}</span>
          <button class="shrink-0 font-medium text-primary-ink underline-offset-2 hover:underline" :title="pc.title" @click="pcAudio.press()">
            {{ pc.label }}
          </button>
        </div>

        <!-- The cover, as big as the room leaves. No cover: Pickup's own record. -->
        <div class="np-art" aria-hidden="true">
          <img v-if="cover" :src="cover" alt="" class="np-cover" />
          <span v-else class="np-record" />
        </div>
        <div class="np-head flex items-center gap-2.5">
          <img v-if="cover" :src="cover" alt="" class="np-thumb size-9 shrink-0 rounded-md object-cover" />
          <span v-else class="np-thumb np-record size-9 shrink-0" aria-hidden="true" />
          <div class="np-text min-w-0 flex-1">
            <p class="truncate text-[13px] leading-tight font-medium text-ink">{{ title }}</p>
            <p class="mt-0.5 truncate text-[12px] leading-tight text-body">{{ line }}</p>
          </div>
          <button v-if="available && pc.show && !pcLine" class="np-side btn-icon -mr-1.5 text-body" aria-label="Play on this PC" :title="pc.title" @click="pcAudio.press()">
            <Speaker :size="15" />
          </button>
        </div>

        <NowPlayingProgress :np="np" />

        <!-- The outer controls show only for a player that offers them. -->
        <div class="np-keys flex items-center justify-center gap-0.5">
          <button v-if="available && supportsDislike(np)" class="btn-icon text-body" aria-label="Dislike song" title="Dislike this song" @click="tug.media('dislikeTrack')">
            <ThumbsDown :size="14" />
          </button>
          <button v-if="available && offersSkip(np, 'back')" class="btn-icon text-body" aria-label="Skip back" title="Skip back" @click="tug.media('skipBackward')">
            <Rewind :size="15" />
          </button>
          <button class="btn-icon text-ink" :disabled="!can('previousTrack')" aria-label="Previous" title="Previous" @click="tug.media('previousTrack')">
            <SkipBack :size="16" fill="currentColor" />
          </button>
          <button
            class="np-play btn-icon mx-1 rounded-full bg-cream text-bark hover:bg-white hover:text-bark"
            :disabled="!available && !reachable"
            :aria-label="playing ? 'Pause' : available ? 'Play' : 'Play music on your iPhone'"
            :title="available ? undefined : reachable ? 'Play music on your iPhone' : 'Your iPhone isn\'t connected'"
            @click="play"
          >
            <LoaderCircle v-if="starting" :size="16" class="animate-spin" />
            <Pause v-else-if="playing" :size="16" fill="currentColor" stroke-width="1" />
            <Play v-else :size="16" fill="currentColor" stroke-width="1" />
          </button>
          <button class="btn-icon text-ink" :disabled="!can('nextTrack')" aria-label="Next" title="Next" @click="tug.media('nextTrack')">
            <SkipForward :size="16" fill="currentColor" />
          </button>
          <button v-if="available && offersSkip(np, 'forward')" class="btn-icon text-body" aria-label="Skip forward" title="Skip forward" @click="tug.media('skipForward')">
            <FastForward :size="15" />
          </button>
          <button v-if="available && supportsLike(np)" class="btn-icon text-body" aria-label="Like song" title="Like this song" @click="tug.media('likeTrack')">
            <ThumbsUp :size="14" />
          </button>
        </div>

        <div v-if="showVolume" class="np-volume -mx-1.5 items-center gap-0.5">
          <button class="btn-icon text-body" :disabled="!can('volumeDown')" aria-label="Volume down" title="Volume down (hold to keep going)" v-on="down.events">
            <Volume1 :size="15" />
          </button>
          <NowPlayingVolume ref="volumeBar" :volume="np.volume ?? 0" :adjustable="can('volumeUp') && can('volumeDown')" />
          <button class="btn-icon text-body" :disabled="!can('volumeUp')" aria-label="Volume up" title="Volume up (hold to keep going)" v-on="up.events">
            <Volume2 :size="15" />
          </button>
        </div>
      </div>
    </section>
  </div>
</template>
