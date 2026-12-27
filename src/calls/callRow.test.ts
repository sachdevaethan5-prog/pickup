import { createSSRApp, h } from "vue";
import { renderToString } from "vue/server-renderer";
import { expect, it } from "vitest";
import CallNotch from "./CallNotch.vue";
import { HAND, phase, strip, who } from "./callNotch";
import type { LiveCall } from "./calls";
import { mockCall } from "./mock";
import type { CallNotch as Notch } from "./useCallNotch";

const around = { crm: true, canPlayHere: true, two: false };
/** The call window's small shape. */
async function small(over: Partial<LiveCall>, quiet = false): Promise<string> {
  const call = mockCall(over);
  const at = phase(call, around)!;
  const view = { call, phase: at, who: who(call), strip: strip(call, at, { ...HAND, quiet }, around), two: false, crm: true, open: false };
  const notch = { app: { previewsHidden: false, contactPhoto: () => null }, view: { value: view }, seconds: { value: 3 } } as unknown as Notch;
  return renderToString(createSSRApp({ render: () => h(CallNotch, { call: notch, desk: true }) }));
}
/** Everything in the row of the call itself, whether Record is a button there or only its room. */
const row = (html: string) =>
  html
    .split("<div data-below")[0]
    .replace(/<!--.*?-->/g, "")
    .replace('class="n-ask"', 'class=""')
    .replace(/<(button|span) class="pb pb-txt[^>]*>(.*?)<\/\1>/, "[Record $2]")
    .replace(/(<\/div>)+$/, "");

it("keeps End call where it is before, during and after the question", async () => {
  for (const where of [{ here: true }, { here: false }]) {
    const [plain, asks] = [await small(where), await small({ ...where, asks: true })];
    expect(asks).toContain("Record this call?");
    expect(plain).not.toContain("data-below");
    expect(row(asks)).toBe(row(plain));
    expect(row(asks)).toMatch(/\[Record .*End call/);
  }
  // The same while it says why it doesn't record, and after those 20 seconds.
  const [said, folded] = [await small({ here: false, problem: "phone" }), await small({ here: false, problem: "phone" }, true)];
  expect(said).toContain("Try again");
  expect(row(said)).toBe(row(folded));
});
