<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { Phone, UserRound } from "lucide-vue-next";
import { avatarTone, initials, isNameless } from "../lib/format";
import { useTugStore } from "../stores/tug";

// `person`: the avatar stands for someone (a conversation), not the app. They get their contact
// photo when the iPhone shared one, otherwise their initials on a colour of their own, never the
// app's icon, so a friend never looks like a company. `photoKey` finds that photo (a number is more
// precise than a name); it defaults to the label, which the backend resolves as a name or number.
// An app gets its icon, otherwise the first letter of its name (Slack is S); the Phone app gets a
// handset. Someone with no name to show (a bare number, "No caller ID") gets the plain silhouette.
const props = defineProps<{ appId: string; label: string; size?: "xs" | "sm" | "md"; person?: boolean; photoKey?: string }>();
const tug = useTugStore();
const PHONE_APPS = ["com.apple.mobilephone", "com.apple.facetime"];
const glyph = computed(() => (props.person ? (isNameless(props.label) ? UserRound : null) : PHONE_APPS.includes(props.appId) ? Phone : null));
const tone = computed(() => {
  if (props.person) return isNameless(props.label) ? "bg-surface-strong text-muted" : avatarTone(props.label.trim().toLowerCase());
  return avatarTone(props.appId);
});
const letters = computed(() => (props.person ? initials(props.label) : initials(props.label).slice(0, 1)));
const SIZES = { xs: "size-7 text-[12px]", sm: "size-8 text-[12px]", md: "size-10 text-[13px]" };
const box = computed(() => SIZES[props.size ?? "md"]);
const broken = ref(false);
watch([() => props.appId, () => props.photoKey, () => props.label], () => (broken.value = false));
// A person shows their photo (if any); an app shows its icon. Either falls back to the tile below.
const icon = computed(() => {
  if (broken.value) return null;
  return props.person ? tug.contactPhoto(props.photoKey ?? props.label) : tug.iconFor(props.appId);
});
</script>

<template>
  <img
    v-if="icon"
    :src="icon"
    :alt="label"
    :title="label"
    :class="[box, 'shrink-0 object-cover', person ? 'preview-private rounded-full' : 'rounded-[10px]']"
    draggable="false"
    @error="broken = true"
  />
  <div
    v-else
    :class="[
      tone,
      box,
      'flex shrink-0 items-center justify-center font-medium',
      person ? 'preview-private rounded-full' : 'rounded-[10px]',
    ]"
    :title="label"
  >
    <component :is="glyph" v-if="glyph" :size="size === 'sm' || size === 'xs' ? 16 : 19" aria-hidden="true" />
    <template v-else>{{ letters }}</template>
  </div>
</template>
