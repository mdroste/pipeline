import { describe, expect, it } from "vitest";
import { verdictFor } from "./verdict";

describe("flappy verdict", () => {
  it.each([
    [0, "Desk reject"],
    [1, "Reject"],
    [9, "Reject"],
    [10, "Reject and resubmit"],
    [24, "Reject and resubmit"],
    [25, "Revise and resubmit"],
    [49, "Revise and resubmit"],
    [50, "Conditional accept"],
    [99, "Conditional accept"],
    [100, "Accepted"],
    [149, "Accepted"],
    [150, "Best paper award"],
    [1000, "Best paper award"],
  ])("gives score %i a %s", (score, label) => {
    expect(verdictFor(score).label).toBe(label);
  });
});
