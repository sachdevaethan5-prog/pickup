// Light, dark, or whatever Windows is set to. style.css reads the answer from <html data-theme>.
// The choice lives in localStorage, which the sign-in window shares, so both windows agree.
import { ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type Theme = "system" | "light" | "dark";
export const THEMES: Array<{ id: Theme; label: string }> = [
  { id: "system", label: "System" },
  { id: "light", label: "Light" },
  { id: "dark", label: "Dark" },
];

const KEY = "pickup.theme";
const read = (): Theme => {
  const saved = localStorage.getItem(KEY);
  return saved === "light" || saved === "dark" ? saved : "system";
};
export const theme = ref<Theme>(read());

/** Call once, before the window's first paint. Only the main window owns a title bar to match. */
export function startTheme(titleBar: boolean) {
  const windowsDark = window.matchMedia("(prefers-color-scheme: dark)");
  const show = () => {
    const now = theme.value === "system" ? (windowsDark.matches ? "dark" : "light") : theme.value;
    document.documentElement.dataset.theme = now;
  };
  windowsDark.addEventListener("change", show);
  window.addEventListener("storage", (e) => {
    if (e.key === KEY) theme.value = read();
  });
  watch(
    theme,
    (t) => {
      localStorage.setItem(KEY, t);
      show();
      if (titleBar && "__TAURI_INTERNALS__" in window) {
        void getCurrentWindow()
          .setTheme(t === "system" ? null : t)
          .catch(() => undefined);
      }
    },
    { immediate: true, flush: "sync" },
  );
}
