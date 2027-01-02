<script setup lang="ts">
// A sheet that hangs from the top bar of a conversation, under the button that opened it (`data-sheet`).
// Esc, the x and a press anywhere else close it.
import { onMounted, onUnmounted, ref } from "vue";
import { X } from "lucide-vue-next";

defineProps<{ title: string; label: string }>();
const emit = defineEmits<{ close: [] }>();

const root = ref<HTMLElement | null>(null);
function pressed(e: PointerEvent) {
  const at = e.target as Element;
  if (!root.value?.contains(at) && !at.closest("[data-sheet]")) emit("close");
}
function key(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  e.stopPropagation();
  emit("close");
}
onMounted(() => {
  document.addEventListener("pointerdown", pressed);
  document.addEventListener("keydown", key, true);
});
onUnmounted(() => {
  document.removeEventListener("pointerdown", pressed);
  document.removeEventListener("keydown", key, true);
});
</script>

<template>
  <div
    ref="root"
    role="dialog"
    :aria-label="label"
    class="header-sheet absolute top-[52px] right-3 z-20 max-h-[calc(100%-68px)] w-80 max-w-[calc(100%-24px)] overflow-x-hidden overflow-y-auto rounded-b-[20px] bg-raised px-1.5 pt-1 pb-2 shadow-float [--ring:var(--color-raised)]"
  >
    <h3 class="flex h-9 items-center justify-between pr-0.5 pl-2 text-[13px] font-semibold text-ink">
      <span class="min-w-0 truncate">{{ title }}</span>
      <button class="btn-icon size-6" title="Close" aria-label="Close" @click="emit('close')"><X :size="14" /></button>
    </h3>
    <slot />
  </div>
</template>

<style scoped>
.header-sheet { transform-origin: top; animation: come 0.18s cubic-bezier(0.22, 1, 0.36, 1); }
@keyframes come { from { opacity: 0; transform: translateY(-6px); } }
@media (prefers-reduced-motion: reduce) { .header-sheet { animation: none; } }
</style>
