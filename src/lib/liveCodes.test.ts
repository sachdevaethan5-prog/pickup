import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { effectScope, nextTick, ref } from "vue";

const ask = vi.hoisted(() => vi.fn(async () => ({ near: true, tool: null, codes: [] })));
vi.mock("./ipc", () => ({ api: { authenticatorCodes: ask } }));
import { useLiveCodes } from "./liveCodes";

beforeEach(() => {
  vi.useFakeTimers();
  ask.mockClear();
  vi.stubGlobal("window", globalThis);
  vi.stubGlobal("document", { visibilityState: "visible", addEventListener() {}, removeEventListener() {} });
});
afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

test("asks only while there's something to show", async () => {
  const added = ref(false);
  const scope = effectScope();
  scope.run(() => useLiveCodes(() => added.value));
  await vi.advanceTimersByTimeAsync(10_000);
  expect(ask).not.toHaveBeenCalled();

  added.value = true;
  await nextTick();
  await vi.advanceTimersByTimeAsync(4_000);
  expect(ask.mock.calls.length).toBeGreaterThanOrEqual(2);

  added.value = false;
  await nextTick();
  ask.mockClear();
  await vi.advanceTimersByTimeAsync(10_000);
  expect(ask).not.toHaveBeenCalled();
  scope.stop();
});

test("the Codes page asks once when there are no accounts", async () => {
  const scope = effectScope();
  scope.run(() => useLiveCodes((l) => l?.codes.length !== 0));
  await vi.advanceTimersByTimeAsync(10_000);
  expect(ask).toHaveBeenCalledTimes(1);
  scope.stop();
});
