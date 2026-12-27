// The small window that comes up by itself for a verification code or a sign-in request
// (src-tauri/src/sign_in.rs opens it). Its own page, so it's up fast and doesn't load the app.
import { createApp } from "vue";
import "@fontsource/inter/400.css";
import "@fontsource/inter/500.css";
import "@fontsource/inter/600.css";
import "../style.css";
import SignInCard from "./SignInCard.vue";
import { install as installErrorReporting } from "../lib/errorReport";
import { startTheme } from "../lib/theme";

startTheme(false);

async function boot() {
  // Plain-browser preview, as in src/main.ts: /sign-in.html, with ?duo, ?onscreen, ?noactions or ?hidden.
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    await import("../lib/devMock");
  }
  const app = createApp(SignInCard);
  installErrorReporting(app);
  app.mount("#app");
}

void boot();
