import { readFileSync } from "node:fs";
import { expect, it } from "vitest";

// Home keeps its color splash. Help and the About game stay neutral, and
// green is reserved for status indicators.
it("keeps Help tiles and the About game free of green and colored tints", () => {
  for (const path of [
    "./HelpContent.tsx",
    "./topics.tsx",
    "./parts.tsx",
    "./HelpPage.css",
    "../HelpPage.tsx",
    "../FlappyBirdGame.tsx",
  ]) {
    const source = readFileSync(new URL(path, import.meta.url), "utf8");
    expect(source, path).not.toMatch(
      /\b(?:emerald|green|violet|blue)-\d|\b(?:bg|text|ring|border)-success(?:-soft)?\b/,
    );
  }
});
