import { describe, expect, it } from "vitest";
import { template, output } from "./taskTemplates";
import { taskTime, stateLabel } from "./taskPresentation";
import { type Step } from "./taskTypes";
import reviewChain from "../../src-tauri/src/orchestration/fixtures/review-chain.json";
function flatten(steps: Step[]): Step[] {
  return steps.flatMap((s) => [
    s,
    ...(s.kind === "repeat" || s.kind === "while" || s.kind === "forEach"
      ? flatten(s.steps)
      : s.kind === "if"
        ? [...flatten(s.thenSteps), ...flatten(s.elseSteps ?? [])]
        : s.kind === "parallel"
          ? s.branches.flatMap(flatten)
          : s.kind === "chain"
            ? flatten(s.chain.steps)
            : []),
  ]);
}
describe("task templates", () => {
  it("keeps the default review template aligned with the Rust validation fixture", () => {
    expect(
      template("review", "A macroeconomic idea", "auto-paper-review", 3),
    ).toEqual(reviewChain);
  });
  it("allows enough actions for every review the builder offers", () => {
    for (const rounds of [1, 3, 21, 22, 32]) {
      const { limits } = template("review", "An idea", "auto", rounds);
      // Draft, paper snapshot and delivery, plus one full cycle per review.
      expect(limits.maxActions).toBeGreaterThanOrEqual(3 + 3 * rounds);
      expect(limits.maxActions).toBeLessThanOrEqual(1024);
    }
    expect(template("review", "An idea", "auto", 3).limits.maxActions).toBe(64);
  });
  it("always ends a revision round with a review of an immutable artifact", () => {
    const chain = template(
      "review",
      "A macroeconomic idea",
      "auto-paper-review",
      3,
    );
    const loop = chain.steps.find((s) => s.kind === "repeat");
    expect(loop?.kind).toBe("repeat");
    if (loop?.kind !== "repeat") throw new Error("Missing loop");
    expect(loop.maxIterations).toBe(3);
    expect(loop.steps[loop.steps.length - 1].kind).toBe("review");
    expect(chain.steps[chain.steps.length - 1].kind).toBe("deliver");
    const steps = flatten(chain.steps);
    expect(new Set(steps.map((s) => s.id)).size).toBe(steps.length);
    expect(steps.find((s) => s.id === "revisedPaper")).toMatchObject({
      kind: "snapshot",
      requireChange: true,
    });
    expect(JSON.stringify(loop.until)).toContain("unknownPriorityCount");
    expect(JSON.stringify(loop.until)).toContain("complete");
  });
  it("captures an existing paper without first drafting another", () => {
    const chain = template(
      "review",
      "Preserve the notation",
      "auto-paper-review",
      2,
      "/research/paper.pdf",
    );
    expect(chain.steps[0]).toMatchObject({
      kind: "snapshot",
      filename: "paper.pdf",
      input: { kind: "literal", value: { path: "/research/paper.pdf" } },
    });
    expect(flatten(chain.steps).some((s) => s.id === "draft")).toBe(false);
    expect(flatten(chain.steps).find((s) => s.id === "revise")).toMatchObject({
      prompt: expect.stringContaining("Preserve the notation"),
    });
  });
  it("revises a LaTeX paper in its own files", () => {
    const steps = flatten(
      template("review", "Keep it short", "auto", 2, "paper/main.tex").steps,
    );
    const find = (id: string) => steps.find((step) => step.id === id);
    const file = { kind: "literal", value: { path: "paper/main.tex" } };
    for (const id of ["initialPaper", "revisedPaper"])
      expect(find(id)).toMatchObject({ input: file, filename: "main.tex" });
    // An edit that never reached the files must not pass for a revision.
    expect(find("revisedPaper")).toMatchObject({ requireChange: true });
    const revise = find("revise");
    if (revise?.kind !== "workspace") throw new Error("Missing revision");
    expect(revise.prompt).toContain("Keep it short");
    expect(revise.prompt).toContain("paper/main.tex");
    expect(revise.prompt).toContain("{{output:review#/report}}");
    expect(revise.prompt).not.toMatch(/Markdown|paperText/);
  });
  it("waits for durable input before the follow-up", () => {
    const chain = template("input", "Use the new calibration", "");
    expect(chain.steps.map((s) => s.kind)).toEqual(["input", "workspace"]);
    expect(chain.steps[1]).toMatchObject({
      prompt: expect.stringContaining("{{output:answer}}"),
    });
  });
  it("a single follow-up does not require a Review profile", () => {
    expect(template("prompt", "Check progress", "").steps).toEqual([
      {
        id: "followup",
        label: "Continue the conversation",
        kind: "workspace",
        prompt: "Check progress",
      },
    ]);
  });
});

describe("task presentation", () => {
  it("retains waiting and status labels including fallback casing", () => {
    expect(taskTime(null)).toBe("Waiting for input");
    expect(taskTime(0)).toBe(
      new Date(0).toLocaleString([], {
        month: "short",
        day: "numeric",
        hour: "numeric",
        minute: "2-digit",
      }),
    );
    expect(
      [
        "attention",
        "draft",
        "cancelling",
        "finished",
        "cancelled",
        "running",
        "",
      ].map(stateLabel),
    ).toEqual([
      "Needs you",
      "Ready to start",
      "Stopping",
      "Finished",
      "Stopped",
      "Running",
      "",
    ]);
  });
  it("keeps an explicit empty output pointer and selected revision path", () => {
    expect(output("draft")).toEqual({
      kind: "output",
      step: "draft",
      pointer: "",
    });
    expect(
      template("review", "", "profile", 2, "C:\\paper.md").steps[0],
    ).toMatchObject({
      filename: "paper.md",
      input: { kind: "literal", value: { path: "C:\\paper.md" } },
    });
  });
});
