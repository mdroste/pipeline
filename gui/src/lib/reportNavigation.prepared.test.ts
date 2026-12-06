import { describe, expect, it } from "vitest";
import {
  prepareReportMarkdown,
  takeLegacyMathParse,
} from "./legacyMathMarkdown";
import { buildNavigationIndex, sectionMarkdown } from "./reportNavigation";

const REPORTS = [
  // Explicit math only, with headings, issue cards, a table and a footnote.
  `# Referee report on $\beta$-convergence\n\n## Summary\n\nThe estimate $\hat\beta_1 = 0.4$ and\n\n$$\ny_{it} = \alpha_i + \beta x_{it} + \varepsilon_{it}\n$$\n\n**#1. Clarify the sample**\n\nText with \$5 and a [link](https://example.com).\n\n| a | b_1 |\n|---|---|\n| x^2 | y |\n\n### Details $^{*}$\n\nMore.[^1]\n\n[^1]: A note with _emphasis_.\n\n**#2. Robustness to $\sigma^2$**\n\nEnd.`,
  // Legacy math that preparation rewrites: the index must still match.
  `# Results\n\nThe coefficient β̂ is 0.3 and σ² grows with x_i.\n\n## Model with α and β\n\n**#1. Check β**\n\n\`code with x_1\` stays.`,
  // Delimiter forms that normalization rewrites, then nothing to promote.
  `# Intro\n\nInline \(x_1 + y^2\) and display:\n\n\[\n\int_0^1 f(x)\,dx\n\]\n\n## Two\n\n## Two\n\n**#3. Repeated heading ids**`,
  // Explicit math only, nothing to promote: the preparation parse is reused.
  `# Intro with $x_1$\n\nInline $x_1 + y^2$ here.\n\n$$\n\int_0^1 f(x)\,dx\n$$\n\n## Two\n\n## Two\n\n**#1. Check $\beta_1$**\n\nBody.\n\n### Deeper $^{*}$`,
  // No math characters at all: preparation never parses.
  `# Plain\n\nNo formulas here.\n\n## Next\n\n**#1. Something**`,
];

describe("navigation index from the preparation parse", () => {
  it.each(REPORTS.map((report, at) => [at, report] as const))(
    "matches a fresh parse for report %i",
    (_, report) => {
      const prepared = prepareReportMarkdown(report);
      const handedOff = buildNavigationIndex(prepared);
      // Nothing is left over for a second reader of the same text.
      expect(takeLegacyMathParse(prepared)).toBeNull();
      const fresh = buildNavigationIndex(prepared);
      expect(handedOff).toEqual(fresh);
      for (const entry of fresh.entries)
        expect(sectionMarkdown(prepared, handedOff.entries, entry.id)).toBe(
          sectionMarkdown(prepared, fresh.entries, entry.id),
        );
    },
  );

  it("covers both paths: a handed-off parse and a fresh one", () => {
    const handed = REPORTS.map(
      (report) => takeLegacyMathParse(prepareReportMarkdown(report)) !== null,
    );
    expect(handed).toContain(true);
    expect(handed).toContain(false);
  });

  it("hands a parse only to the same text, and only once", () => {
    const prepared = prepareReportMarkdown(REPORTS[3]);
    expect(takeLegacyMathParse(`${prepared} `)).toBeNull();
    expect(takeLegacyMathParse(prepared)).not.toBeNull();
    expect(takeLegacyMathParse(prepared)).toBeNull();
  });

  it("drops an untaken parse after the current task", async () => {
    const prepared = prepareReportMarkdown(REPORTS[3]);
    await Promise.resolve();
    expect(takeLegacyMathParse(prepared)).toBeNull();
  });
});
