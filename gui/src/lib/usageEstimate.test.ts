import { expect, it } from "vitest";
import { formatUsd } from "./usageEstimate";

it("shows cents, and tenths of a cent only under ten cents", () => {
  expect(formatUsd(0)).toBe("$0.00");
  expect(formatUsd(0.0042)).toBe("$0.004");
  expect(formatUsd(0.045)).toBe("$0.045");
  expect(formatUsd(0.0999)).toBe("$0.10");
  expect(formatUsd(0.86)).toBe("$0.86");
  expect(formatUsd(2.4)).toBe("$2.40");
});
