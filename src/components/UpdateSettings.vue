<script setup lang="ts">
// Settings › About › Updates: the version line's neighbour. Says where updates are (Checking…,
// You're up to date, Downloading…, Ready. Restart to update, Couldn't update. Try again), the
// "Download updates automatically" switch and a link to the release notes. Builds without an update
// key say so and offer nothing to press.
import { computed } from "vue";
import { LoaderCircle } from "lucide-vue-next";
import { useUpdateStore } from "../stores/update";
import SettingsRow from "./SettingsRow.vue";
import SettingsSwitch from "./SettingsSwitch.vue";

const update = useUpdateStore();
const about = computed(() => update.about);
const auto = computed({
  get: () => update.status?.auto ?? true,
  set: (v: boolean) => void update.setAuto(v),
});

function press() {
  switch (about.value.action?.run) {
    case "check":
      return void update.check();
    case "download":
      return void update.download();
    case "restart":
      return update.pressPill();
    case "open":
      return void update.openReleasePage();
  }
}
</script>

<template>
  <SettingsRow label="Updates" :description="about.line">
    <button v-if="about.action" class="btn-secondary btn-sm" :disabled="about.busy" @click="press">
      <LoaderCircle v-if="about.busy" :size="14" class="animate-spin" />
      {{ about.action.label }}
    </button>
    <LoaderCircle v-else-if="about.busy" :size="16" class="animate-spin text-muted" aria-hidden="true" />
  </SettingsRow>
  <SettingsRow
    v-if="about.showAuto"
    :label="update.status?.portable ? 'Check for updates automatically' : 'Download updates automatically'"
  >
    <SettingsSwitch v-model="auto" :label="update.status?.portable ? 'Check for updates automatically' : 'Download updates automatically'" />
  </SettingsRow>
  <SettingsRow v-if="about.showAuto" label="Release notes" description="On GitHub">
    <button class="btn-secondary btn-sm" @click="update.openReleasePage()">Open</button>
  </SettingsRow>
</template>
