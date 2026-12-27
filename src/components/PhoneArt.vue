<script setup lang="ts">
// The phone from the logo, stem and leaf and all, for wherever Pickup pictures the iPhone. The leaf
// is green while it's connected. With `level` its screen is a battery: dark where it's empty, cream
// as far as the charge goes (green with a bolt while charging), so 9% looks like 9%. `hang` runs
// the stem up out of the picture, so it hangs from whatever edge is above it.
withDefaults(defineProps<{ height?: number; on?: boolean; level?: number | null; charging?: boolean; hang?: boolean }>(), {
  height: 56,
  on: false,
  level: undefined,
});
</script>

<template>
  <svg :height="height" :width="(height * 136) / 226" viewBox="50 12 136 226" class="shrink-0 overflow-visible fill-current" aria-hidden="true">
    <template v-if="level !== undefined">
      <!-- The screen, 152 tall: dark all the way up, bright as far as the battery goes. -->
      <rect x="80" y="72" width="96" height="152" rx="16" :class="level == null ? 'fill-cream opacity-25' : 'fill-bark opacity-55'" />
      <svg v-if="level != null" x="80" y="72" width="96" height="152" viewBox="0 0 96 152">
        <rect
          width="96"
          height="152"
          :class="['phone-level', charging ? 'fill-leaf' : 'fill-cream']"
          :style="{ transform: `translateY(${152 - Math.max(6, (level / 100) * 136)}px)` }"
        />
      </svg>
    </template>
    <path
      fill-rule="evenodd"
      d="M100 64H156A28 28 0 0 1 184 92V206A28 28 0 0 1 156 234H100A28 28 0 0 1 72 206V92A28 28 0 0 1 100 64ZM100 82A10 10 0 0 0 90 92V206A10 10 0 0 0 100 216H156A10 10 0 0 0 166 206V92A10 10 0 0 0 156 82H150V88A12 12 0 0 1 138 100H118A12 12 0 0 1 106 88V82Z"
    />
    <!-- Charging: a bolt on the screen. -->
    <path v-if="charging" d="M134 122L110 160H126L120 188L146 148H130Z" class="fill-cream" />
    <path
      transform="matrix(-1 0 0 1 256 0)"
      d="M130 56C128 28 154 14 200 18C198 46 172 62 130 56Z"
      :class="['phone-leaf', on ? 'text-leaf' : 'text-muted opacity-50']"
    />
    <path d="M117 72V40A11 11 0 0 1 139 40V72Z" />
    <!-- The stalk it hangs by, thinner than the stem, up out of the picture. -->
    <path v-if="hang" d="M124 36V-400H132V36Z" />
  </svg>
</template>
