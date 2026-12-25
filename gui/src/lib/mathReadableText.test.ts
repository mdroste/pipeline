import { expect, it } from "vitest";
import { latexToReadableText } from "./mathReadableText";

it("creates a readable fallback without inventing mathematical content", () => {
  expect(
    latexToReadableText(
      String.raw`\frac{\alpha_t}{\sqrt{x}} \notARealCommand{z}`,
    ),
  ).toBe("(α_t)/(√(x)) notARealCommandz");
});
