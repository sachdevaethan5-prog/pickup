<script setup lang="ts">
// "Restart tug to update?": the only way an update is applied while tug runs. Focus starts on
// Later and Esc means Later, so a stray key press never restarts tug. While a call rings, Tugboat
// is moving files or voice typing is busy, the backend holds the restart and this says what to
// finish first; the Update button stays either way.
import { computed, nextTick, onMounted, ref } from "vue";
import { CircleAlert, LoaderCircle } from "lucide-vue-next";
import { useUpdateStore } from "../stores/update";
import { useFocusTrap } from "../lib/focusTrap";
import { blockerText } from "../lib/update";

const update = useUpdateStore();
const root = ref<HTMLElement | null>(null);
const laterButton = ref<HTMLButtonElement | null>(null);
useFocusTrap(root, () => update.later());
onMounted(async () => {
  await nextTick();
  laterButton.value?.focus();
});

const c = computed(() => (update.confirm.open ? update.confirm : null));
</script>

<template>
  <div v-if="c" class="fixed inset-0 z-50 flex items-start justify-center bg-scrim">
    <div
      ref="root"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="update-title"
      aria-describedby="update-notes"
      class="bark hang animate-hang-in w-[400px] max-w-[calc(100vw-24px)] p-5"
    >
      <p id="update-title" class="headline text-[20px] leading-tight">
        Update to {{ c.version }}?
      </p>
      <p id="update-notes" class="mt-2 text-[13px] leading-snug text-body">
        <template v-if="c.headline">{{ c.headline }} </template>
        Pickup restarts and comes back to this screen.
      </p>
      <button class="mt-2 text-[13px] font-medium text-primary-ink underline-offset-2 hover:underline" @click="update.openReleasePage()">
        What changed
      </button>

      <p v-if="c.held" role="status" class="mt-4 flex items-center gap-2 rounded-lg bg-surface-card px-3 py-2 text-[13px] text-ink">
        <CircleAlert :size="14" class="shrink-0 text-warning" />
        {{ blockerText(c.held) }}. The update will wait.
      </p>
      <p v-else-if="c.error" role="status" class="mt-4 flex items-center gap-2 rounded-lg bg-error/10 px-3 py-2 text-[13px] text-ink">
        <CircleAlert :size="14" class="shrink-0 text-error" />
        {{ c.error }}
      </p>

      <div class="mt-5 grid grid-cols-2 gap-2">
        <button ref="laterButton" class="btn-secondary" @click="update.later()">Later</button>
        <button class="btn-primary" :disabled="c.applying" @click="update.restart()">
          <LoaderCircle v-if="c.applying" :size="14" class="animate-spin" />
          {{ c.applying ? "Restarting…" : "Restart now" }}
        </button>
      </div>
    </div>
  </div>
</template>
