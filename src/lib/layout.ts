// The window's two widths, for Pickup snapped beside another window. style.css has the same
// numbers as the `two:` and `wide:` variants. Under WIDE the phone panel is a rail of icons. Under
// TWO a list and what's open in it show one at a time.
import { onScopeDispose, ref, type Ref } from "vue";

export const TWO = 700;
export const WIDE = 900;

/** True while the window is narrower than `px`. */
export function useNarrowerThan(px: number): Ref<boolean> {
  // No window to measure (tests): wide.
  if (typeof matchMedia !== "function") return ref(false);
  const query = matchMedia(`(width < ${px}px)`);
  const narrow = ref(query.matches);
  const changed = () => (narrow.value = query.matches);
  query.addEventListener("change", changed);
  onScopeDispose(() => query.removeEventListener("change", changed));
  return narrow;
}
