import { onScopeDispose, ref, watch } from "vue";
import type { LiveCodes } from "../types/protocol";
import { api } from "./ipc";
import { useNow } from "./useNow";

/**
 * This PC's own authenticator codes, asked for again every 2 seconds while they're on screen (the
 * iPhone may come or go) and the moment one runs out. Null until the first answer. Nothing is asked
 * while `wanted` says there's nothing to show.
 */
export function useLiveCodes(wanted: (live: LiveCodes | null) => boolean) {
  const live = ref<LiveCodes | null>(null);
  const now = useNow(() => wanted(live.value), 1000);
  let asked = 0;
  let gone = false;
  async function ask() {
    asked = Date.now();
    const answer = await api.authenticatorCodes().catch(() => null);
    if (answer && !gone) live.value = answer;
  }
  watch(
    now,
    (t) => {
      if (!wanted(live.value)) return;
      if (t - asked >= 1900 || live.value?.codes.some((c) => c.endsAt <= t)) void ask();
    },
    { immediate: true },
  );
  onScopeDispose(() => (gone = true));
  return live;
}
