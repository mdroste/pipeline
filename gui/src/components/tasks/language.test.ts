import { describe, expect, it } from "vitest";
import cases from "../../../src-tauri/src/orchestration/fixtures/named-inputs.json";
import type { Step } from "../../lib/taskTypes";
import { namedInputs, requiredInputs } from "./language";

const ask = (prompt: string): Step => ({
  id: "ask",
  label: "Ask",
  kind: "workspace",
  prompt,
});

describe("named inputs", () => {
  // The native check reads the same cases, so the editor asks for exactly the
  // names it would refuse to start without.
  it.each(cases)("$name", ({ steps, required, mentioned }) => {
    expect(requiredInputs(steps as Step[])).toEqual(required);
    expect(namedInputs(steps as Step[])).toEqual(mentioned);
  });

  it("offers a name that is tested in one step and read in another", () => {
    const steps: Step[] = [
      {
        id: "maybe",
        label: "Only if",
        kind: "if",
        condition: { op: "exists", value: { kind: "input", key: "x" } },
        thenSteps: [],
      },
      ask("{{input:x}}"),
    ];
    expect(namedInputs(steps)).toEqual(["x"]);
    expect(requiredInputs(steps)).toEqual(["x"]);
  });

  it("leaves out what the timing gives", () => {
    const steps = [ask("Explain {{input:event#/summary}} for {{input:topic}}")];
    expect(namedInputs(steps, ["event"])).toEqual(["topic"]);
    expect(requiredInputs(steps, ["event"])).toEqual(["topic"]);
    expect(requiredInputs(steps)).toEqual(["event", "topic"]);
  });
});
