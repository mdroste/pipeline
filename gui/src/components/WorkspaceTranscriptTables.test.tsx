import { readFileSync } from "node:fs";
import { join } from "node:path";
import { render } from "@testing-library/react";
import { expect, it } from "vitest";
import { TranscriptMarkdown } from "./WorkspaceTranscriptMessage";

const css = readFileSync(join(__dirname, "WorkspaceTranscript.css"), "utf8");
const rule = (selector: string) => {
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return css.match(new RegExp(`(?:^|\\n)${escaped} \\{([^}]*)\\}`))?.[1] ?? "";
};

it("renders a Markdown table in an answer as a real table", () => {
  const { container } = render(
    <div className="workspace-message-body">
      <TranscriptMarkdown
        text={
          "| Model | Estimate |\n| --- | ---: |\n| OLS | 0.42 |\n| IV | 0.57 |"
        }
      />
    </div>,
  );
  const table = container.querySelector(".workspace-message-body table");
  expect(table).not.toBeNull();
  expect(
    [...table!.querySelectorAll("th")].map((cell) => cell.textContent),
  ).toEqual(["Model", "Estimate"]);
  expect(table!.querySelectorAll("tbody tr")).toHaveLength(2);
});

it("gives answer tables plain ruled cells and their own scroll", () => {
  const table = rule(".workspace-message-body table");
  expect(table).toMatch(/display: block;/);
  expect(table).toMatch(/max-width: 100%;/);
  expect(table).toMatch(/overflow-x: auto;/);
  expect(table).toMatch(/border-collapse: collapse;/);
  expect(table).toMatch(/font-size: var\(--ui-text-label\);/);
  expect(table).toMatch(/font-variant-numeric: tabular-nums;/);
  const cells = rule(".workspace-message-body th,\n.workspace-message-body td");
  expect(cells).toMatch(/border: 1px solid var\(--ui-border\);/);
  expect(cells).toMatch(/padding: 0\.375rem 0\.625rem;/);
  expect(cells).toMatch(/text-align: left;/);
  const header = rule(".workspace-message-body th");
  expect(header).toMatch(/background: var\(--ui-sunken\);/);
  expect(header).toMatch(/font-weight: var\(--ui-weight-semibold\);/);
  // Tokens only, so both themes follow, and no zebra stripes.
  for (const body of [table, cells, header])
    expect(body).not.toMatch(/#[0-9a-f]{3,8}\b|rgb\(/i);
  expect(css).not.toMatch(/workspace-message-body [^{]*nth-child/);
});
