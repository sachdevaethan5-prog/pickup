// Settings › Calls: how it's set up now, and the steps of installing the helper and connecting a CRM.
// A store, so an install goes on while you look at another page.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { defineStore } from "pinia";
import { computed, ref } from "vue";
import { useTugStore } from "../stores/tug";
import { addressError, type CallSettings, type Installed, type Reached, type Step } from "./callSettings";

type Change = { on: boolean } | "disconnect";

export const useCallSettingsStore = defineStore("callSettings", () => {
  const tug = useTugStore();
  const shown = ref<CallSettings | null>(null);
  /** Pickup's card about the helper, once you pressed Set up. */
  const step = ref<Step | null>(null);
  const said = ref<string | null>(null);
  const updating = ref(false);
  const address = ref("");
  const checking = ref(false);
  const wrong = ref<string | null>(null);

  const there = computed(() => shown.value?.helper.installed === true);
  /** A call can come to this PC. */
  const on = computed(() => there.value && shown.value?.on === true);
  async function load() {
    try {
      shown.value = await invoke<CallSettings>("calls_settings");
    } catch (e) {
      tug.notify("error", String(e));
    }
  }
  async function change(to: Change) {
    try {
      await invoke("calls_set", { change: to });
    } catch (e) {
      tug.notify("error", String(e));
    }
    await load();
  }

  /** Windows asks, then installs it. `null`: it didn't come to that, and you've been told why. */
  async function run(): Promise<Installed | null> {
    try {
      return await invoke<Installed>("calls_install");
    } catch (e) {
      tug.notify("error", String(e));
      return null;
    }
  }
  async function install() {
    step.value = "waiting";
    const stop = await listen("calls-installing", () => (step.value = "installing"));
    const done = await run();
    stop();
    if (done?.is === "ok") {
      // That's what it was installed for.
      await change({ on: true });
      step.value = null;
    } else {
      said.value = done?.said ?? null;
      step.value = done ? done.is : "card";
    }
  }
  async function update() {
    updating.value = true;
    const done = await run();
    if (done?.is === "failed") tug.notify("error", `Windows couldn't install it.${done.said ? ` Windows said: ${done.said}.` : ""}`);
    await load();
    updating.value = false;
  }

  async function connect() {
    if (checking.value || !address.value.trim()) return;
    checking.value = true;
    wrong.value = null;
    try {
      const reached = await invoke<Reached>("calls_connect_crm", { address: address.value.trim() });
      wrong.value = addressError(reached);
      if (reached.is === "connected") await load();
    } catch (e) {
      tug.notify("error", String(e));
    }
    checking.value = false;
  }
  async function disconnect() {
    // It stays in the field, to connect again.
    address.value = shown.value?.crm?.address ?? "";
    await change("disconnect");
  }

  return { shown, step, said, updating, address, checking, wrong, there, on, load, change, install, update, connect, disconnect };
});
