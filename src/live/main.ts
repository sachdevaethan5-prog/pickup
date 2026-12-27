// The live phone's window (`open_live_phone` opens it). Its own page, so it's up fast and has only
// the permissions it needs.
import { createApp } from "vue";
import { invoke } from "@tauri-apps/api/core";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "../style.css";
import LiveWindow from "./LiveWindow.vue";
import { install as installErrorReporting } from "../lib/errorReport";
import { LIVE_CHANNEL, type LiveNote } from "../lib/liveLook";
import { livePhone } from "../lib/livePhone";
import { startTheme } from "../lib/theme";

startTheme(false);

// In a plain browser, while developing, the window makes one up (lib/livePhoneMock).
const inPickup = "__TAURI_INTERNALS__" in window;
const app = createApp(LiveWindow, inPickup ? { phone: livePhone() } : {});
// "Open Settings": the main window hears it and opens them. It also has to come to the front.
new BroadcastChannel(LIVE_CHANNEL).onmessage = (e: MessageEvent<LiveNote>) => {
  if (inPickup && "settings" in e.data) void invoke("live_phone_settings");
};
installErrorReporting(app);
app.mount("#app");
