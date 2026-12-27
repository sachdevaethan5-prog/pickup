// The live phone, as the main window knows it: the phone itself for the iPhone page (PhonePage),
// and how its own window (src/live) is doing, which that window says over LIVE_CHANNEL.

import { defineStore } from "pinia";
import { computed, ref, shallowRef } from "vue";
import { livePhone, type LivePhone, type LiveState } from "../lib/livePhone";
import { LIVE_CHANNEL, type LiveNote } from "../lib/liveLook";
import { useDevToolsStore } from "./devtools";
import { useTugStore } from "./tug";

export const useLiveStore = defineStore("live", () => {
  const tug = useTugStore();

  /** Made the first time the iPhone page is opened. Null in a build without a phone to show. */
  const phone = shallowRef<LivePhone | null>(null);
  async function ready() {
    if (phone.value) return;
    // In a plain browser, while developing (lib/devMock stands in for the backend there), a
    // made-up phone (lib/livePhoneMock).
    const mocked = import.meta.env.DEV && (globalThis as { pickupDevMock?: boolean }).pickupDevMock === true;
    phone.value = mocked ? (await import("../lib/livePhoneMock")).mockLivePhone() : livePhone(() => !!useDevToolsStore().confirm);
  }

  /** How the phone's own window is doing. Null: there is no such window. */
  const windowState = ref<LiveState | null>(null);
  const channel = new BroadcastChannel(LIVE_CHANNEL);
  channel.onmessage = (e: MessageEvent<LiveNote>) => {
    if ("state" in e.data) windowState.value = e.data.state;
    // "Open Settings" in that window, when the screen link isn't paired.
    else if ("settings" in e.data) tug.openSettings("developer");
  };
  channel.postMessage({ ask: true } satisfies LiveNote);
  /** The phone goes back into its page: its own window closes and says so. */
  const closeWindow = () => channel.postMessage({ close: true } satisfies LiveNote);

  /** The phone's picture is on this PC right now, on the page or in its window. */
  const live = computed(() => phone.value?.state.value === "live" || windowState.value === "live");

  return { phone, ready, windowState, closeWindow, live };
});
