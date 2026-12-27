// Now Playing rules that don't need the DOM, so they can be tested.
import type { MediaCommand, NowPlaying } from "../types/protocol";

/**
 * The extra AMS controls (skip back/forward, like/dislike) appear only when the current player lists the
 * command, unlike the transport buttons, which show on an empty list (before it arrives). A button
 * that does nothing is worse than no button, and iOS only lists what the player actually accepts.
 */
export function lists(np: { available: readonly string[] }, command: MediaCommand): boolean {
  return np.available.includes(command);
}

/**
 * Skip back or forward inside the song. Spotify on the iPhone lists the commands but treats them as
 * track controls (Back 15 restarted the song from 0:00 on a real iPhone, 2026-10-06), so never for it.
 */
export function offersSkip(np: { available: readonly string[]; player: string | null }, direction: "back" | "forward"): boolean {
  return np.player !== "Spotify" && lists(np, direction === "back" ? "skipBackward" : "skipForward");
}
/**
 * What the play button sends: play while it shows Play, pause while it shows Pause. Never "the
 * other one" if the player takes these two: when the sound leaves the PC the iPhone pauses by itself,
 * and a toggle pressed in that second started it again. The toggle is for players that only list that.
 * (The keyboard's media keys go by the same rule: `command_for` in src-tauri/src/media_keys.rs.)
 */
export function playPauseCommand(np: { state: NowPlaying["state"]; available: readonly string[] }): MediaCommand {
  const shown = np.state === "playing" ? "pause" : "play";
  return !lists(np, shown) && lists(np, "togglePlayPause") ? "togglePlayPause" : shown;
}
export const supportsLike = (np: { available: readonly string[] }): boolean => lists(np, "likeTrack");
export const supportsDislike = (np: { available: readonly string[] }): boolean => lists(np, "dislikeTrack");

/**
 * Where the song is now, in seconds. AMS only reports the position on a state change, so while
 * playing it advances from when the phone reported it (never from the last update of any kind: a
 * volume change must not rewind the bar), at the player's rate, and stops at the song's end.
 */
export function elapsedSeconds(
  np: Pick<NowPlaying, "elapsed" | "elapsedAt" | "state" | "rate" | "duration">,
  nowMs: number,
): number | null {
  const base = np.elapsed;
  if (base == null) return null;
  const reportedAt = np.elapsedAt ?? nowMs;
  const drift = np.state === "playing" ? (Math.max(0, nowMs - reportedAt) / 1000) * (np.rate ?? 1) : 0;
  return np.duration != null ? Math.min(base + drift, np.duration) : base + drift;
}

/**
 * The position only moves while a song plays from a known position, so only then does anything
 * need to tick: paused, stopped or unknown, the bar and the time stay put without a timer.
 */
export function positionMoves(np: Pick<NowPlaying, "elapsed" | "state">): boolean {
  return np.state === "playing" && np.elapsed != null;
}

// --- Press-and-hold volume --------------------------------------------------
// Holding the volume up/down button should keep changing the volume: one step on press,
// then a steady (slightly accelerating) repeat. Each step is one AMS VolumeUp/VolumeDown.
// The timing is kept here, pure and with injectable timers, so the component stays thin and
// this can be unit-tested without the DOM.

/** Wait after the first press step before auto-repeat begins. */
export const HOLD_INITIAL_MS = 400;
/** Interval between the first few auto-repeat steps. */
export const HOLD_REPEAT_MS = 180;
/** Fastest interval the repeat accelerates to. */
export const HOLD_MIN_REPEAT_MS = 90;
/** Each repeat multiplies the interval by this, easing down toward HOLD_MIN_REPEAT_MS. */
export const HOLD_ACCEL = 0.85;

export interface HoldConfig {
  initialMs?: number;
  repeatMs?: number;
  minRepeatMs?: number;
  accel?: number;
}

/** Injectable timer pair, so tests drive a fake clock and the app passes window timers. */
export interface HoldTimers {
  set: (fn: () => void, ms: number) => number;
  clear: (handle: number) => void;
}

/**
 * Interval before the (step+1)-th auto-repeat, counting from step 0 (the first). Starts at
 * repeatMs and eases geometrically toward minRepeatMs so a long hold speeds up a little.
 */
export function holdDelay(step: number, cfg: HoldConfig = {}): number {
  const base = cfg.repeatMs ?? HOLD_REPEAT_MS;
  const min = cfg.minRepeatMs ?? HOLD_MIN_REPEAT_MS;
  const accel = cfg.accel ?? HOLD_ACCEL;
  return Math.max(min, Math.round(base * accel ** Math.max(0, step)));
}

export interface HoldRepeater {
  /**
   * Begin a hold: `step` performs one change (resolving when the phone has accepted the write),
   * `atLimit` reports whether the volume is already at the end in this direction. One step fires
   * immediately; auto-repeat follows after the initial delay and stops at the limit.
   */
  start(step: () => Promise<unknown>, atLimit: () => boolean): void;
  /** End a hold (pointer up/leave/cancel, key up, blur, unmount). Safe to call when idle. */
  stop(): void;
  /** True between start() and stop(). */
  readonly active: boolean;
}

/**
 * A press-and-hold repeater. Never lets more than one step be in flight: a tick that lands while
 * the previous step is still resolving is skipped and retried next interval, so a slow AMS write
 * can't stack up queued commands. Stops itself once the limit is reached so it won't spam there.
 */
export function createHoldRepeater(timers: HoldTimers, cfg: HoldConfig = {}): HoldRepeater {
  const initialMs = cfg.initialMs ?? HOLD_INITIAL_MS;
  let handle: number | null = null;
  let active = false;
  let busy = false;
  let repeats = 0;
  let stepFn: () => Promise<unknown> = () => Promise.resolve();
  let atLimitFn: () => boolean = () => false;

  function schedule(ms: number) {
    handle = timers.set(tick, ms);
  }

  function send() {
    busy = true;
    // Resolve order doesn't matter; the finally just frees the next tick to run.
    void Promise.resolve(stepFn()).finally(() => {
      busy = false;
    });
  }

  function tick() {
    handle = null;
    if (!active) return;
    if (atLimitFn()) return stop();
    // A write is still in flight: skip this beat and try again, rather than queue a second one.
    if (busy) return schedule(holdDelay(repeats, cfg));
    send();
    schedule(holdDelay(repeats, cfg));
    repeats += 1;
  }

  function stop() {
    active = false;
    busy = false;
    if (handle != null) {
      timers.clear(handle);
      handle = null;
    }
  }

  return {
    start(step, atLimit) {
      if (active) return;
      active = true;
      busy = false;
      repeats = 0;
      stepFn = step;
      atLimitFn = atLimit;
      // One step on press even at the limit (a normal tap); the first repeat tick stops there.
      send();
      schedule(initialMs);
    },
    stop,
    get active() {
      return active;
    },
  };
}
