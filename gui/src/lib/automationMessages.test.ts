/** Instructions in automation messages name pages the project really has. */
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, it } from "vitest";
import { sectionLabel, tabLabel } from "./workspaceNavigation";

const read = (folder: string): string[] =>
  readdirSync(folder, { withFileTypes: true }).flatMap((entry) => {
    const path = join(folder, entry.name);
    if (entry.isDirectory()) return entry.name === "tests" ? [] : read(path);
    return /\.(rs|tsx?)$/.test(path) && !/tests?\.(rs|tsx?)$/.test(path)
      ? [readFileSync(path, "utf8")]
      : [];
  });

it("sends the researcher to the page that approves commands", () => {
  const sources = [
    ...read("src-tauri/src/orchestration"),
    ...read("src/components/tasks"),
    ...read("src/components/research-missions"),
  ].join("\n");
  const page = `${sectionLabel("execution")} → ${tabLabel("execution")}`;
  expect(page).toBe("Project settings → Commands");
  expect(sources).toContain(`Approve it in ${page}`);
  expect(sources).not.toMatch(/Results\s+view|in (Analyze|Automate)\b/);
});
