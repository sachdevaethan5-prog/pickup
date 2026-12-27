import { describe, expect, it } from "vitest";
import { phoneModel } from "./phoneModel";

describe("phoneModel", () => {
  it("names the models it knows", () => {
    expect(phoneModel("iPhone10,1")).toBe("iPhone 8");
    expect(phoneModel(" iPhone16,2 ")).toBe("iPhone 15 Pro Max");
    expect(phoneModel("iPhone18,5")).toBe("iPhone 17e");
  });

  it("has no name for unknown or missing ones", () => {
    for (const id of ["iPhone19,1", "iPhone9,1", "iPad13,1", "", null, undefined]) expect(phoneModel(id)).toBeNull();
  });
});
