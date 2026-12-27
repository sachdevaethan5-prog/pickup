<script setup lang="ts">
// An on/off switch: the logo's rounded square, in a slot of the same shape. Leaf green when on.
defineProps<{ label: string; disabled?: boolean }>();
const model = defineModel<boolean>({ required: true });
</script>

<template>
  <button
    type="button"
    role="switch"
    :aria-checked="model"
    :aria-label="label"
    :disabled="disabled"
    :class="[
      'relative block h-6 w-[42px] rounded-lg transition-colors disabled:opacity-40',
      model ? 'bg-on' : 'bg-surface-strong',
    ]"
    @click="model = !model"
  >
    <span
      :class="[
        'absolute top-[3px] left-[3px] size-[18px] rounded-[5px] bg-white shadow-sm transition-transform',
        model && 'translate-x-[18px]',
      ]"
    />
  </button>
</template>
