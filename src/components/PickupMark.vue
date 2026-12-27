<script setup lang="ts">
// Pickup's logo, drawn from src-tauri/icons/source.svg. The one place its colours are written out.
defineProps<{ size: number }>();
</script>

<template>
  <svg :width="size" :height="size" viewBox="0 0 256 256" class="shrink-0" aria-hidden="true">
    <rect width="256" height="256" rx="56" fill="#F04A32" />
    <rect x="80" y="72" width="96" height="152" rx="16" fill="#FFF4DF" />
    <g fill="#2B1614">
      <path
        fill-rule="evenodd"
        d="M100 64H156A28 28 0 0 1 184 92V206A28 28 0 0 1 156 234H100A28 28 0 0 1 72 206V92A28 28 0 0 1 100 64ZM100 82A10 10 0 0 0 90 92V206A10 10 0 0 0 100 216H156A10 10 0 0 0 166 206V92A10 10 0 0 0 156 82H150V88A12 12 0 0 1 138 100H118A12 12 0 0 1 106 88V82Z"
      />
      <path d="M117 72V40A11 11 0 0 1 139 40V72Z" />
      <path transform="matrix(-1 0 0 1 256 0)" d="M130 56C128 28 154 14 200 18C198 46 172 62 130 56Z" />
    </g>
  </svg>
</template>
