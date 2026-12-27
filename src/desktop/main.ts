// The small window that comes up by itself for a phone call (src-tauri/src/desktop.rs opens it).
// Its own page, so it's up fast and doesn't load the app.
import { createApp } from "vue";
import { createPinia } from "pinia";
import "@fontsource/inter/400.css";
import "@fontsource/inter/600.css";
import "../style.css";
import "./gray.css";
import Desktop from "./Desktop.vue";
import { install as installErrorReporting } from "../lib/errorReport";
import { startTheme } from "../lib/theme";

startTheme(false);

async function boot() {
  // Plain-browser preview, as in src/main.ts: /desktop.html?call=recording and the other scenes of src/calls/mock.ts.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    await import("../lib/devMock");
  }
  const app = createApp(Desktop).use(createPinia());
  installErrorReporting(app);
  app.mount("#app");
}

void boot();
