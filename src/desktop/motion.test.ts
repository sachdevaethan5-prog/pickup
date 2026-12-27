import { expect, it } from "vitest";
import { both, spring } from "./motion";

it("goes a little too far and then settles", () => {
  expect(spring(0)).toBeCloseTo(0);
  const all = Array.from({ length: 46 }, (_, n) => spring(n / 100));
  expect(Math.max(...all)).toBeGreaterThan(1.02);
  expect(Math.max(...all)).toBeLessThan(1.03);
  expect(all[45]).toBeCloseTo(1, 2);
});

it("cuts nothing off a tall card that turns into a wide row", () => {
  const card = { width: 420, height: 179, shapes: [{ x: 32, y: -8, width: 400, height: 177 }] };
  const row = { width: 448, height: 92, shapes: [{ x: 18, y: -8, width: 428, height: 90 }] };
  expect(both(row, card)).toEqual({ width: 448, height: 179, shapes: [...row.shapes, ...card.shapes] });
});
