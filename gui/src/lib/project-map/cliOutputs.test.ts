import { describe, expect, it } from "vitest";
import cases from "../../../tests/fixtures/project-map/cli-outputs-v1.json";
import { agentsBlock } from "./agentsMap";
import { readmeTable } from "./derive";
import type { ProjectMap } from "./types";

// `pipeline-cli project map --format markdown` and `--agents` print these two
// texts from Rust (`cli/project_markdown.rs`). Both sides are held to the
// same fixture, so a change to one fails until the other matches.
describe("the README table and AGENTS.md block the CLI also prints", () => {
  it.each(cases)("$name", ({ map, readme, agents }) => {
    const read = map as unknown as ProjectMap;
    expect(readmeTable(read)).toBe(readme);
    expect(agentsBlock(read)).toBe(agents);
  });
});
