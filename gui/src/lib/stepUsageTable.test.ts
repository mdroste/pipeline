import { describe, expect, it } from "vitest";
import type { PipelineReport, StepCallRecord } from "./reviewTypes";
import { buildRunProvenance } from "./runProvenance";
import {
  buildUsageTable,
  compactCount,
  modelWithThinking,
  runModels,
} from "./stepUsageTable";

const call = (overrides: Partial<StepCallRecord>): StepCallRecord => ({
  provider: "codex",
  model: "gpt-6.3-astra",
  model_transport: "cli",
  effort: "xhigh",
  model_round_trips: 1,
  ...overrides,
});

function report(): PipelineReport {
  return {
    orientation: null,
    stage_usage: [
      // Local extraction: time only.
      { stage: "extracting", label: "Reading document", duration_secs: 112 },
      {
        stage: "orienting",
        label: "Choosing reviewers",
        duration_secs: 73,
        calls: [
          call({
            input_tokens: 509_292,
            cached_input_tokens: 412_880,
            output_tokens: 6_940,
            peak_input_tokens: 118_305,
            model_round_trips: 6,
            duration_secs: 70,
          }),
        ],
      },
    ],
    step_outputs: [
      {
        step_id: "contribution",
        step_label: "Contribution & Literature",
        phase: "parallel",
        agent: "codex",
        raw_text: "{}",
        duration_secs: 192,
        calls: [
          call({
            input_tokens: 1_141_904,
            cached_input_tokens: 998_933,
            output_tokens: 7_562,
            peak_input_tokens: 142_944,
            model_round_trips: 10,
            duration_secs: 150,
            tool_calls: {
              text_file: 8,
              image: 0,
              web: 0,
              shell_or_other: 0,
              unknown: 0,
            },
          }),
        ],
      },
      {
        step_id: "rank",
        step_label: "Rank Findings",
        phase: "sequential",
        agent: "codex",
        raw_text: "{}",
        duration_secs: 49,
        calls: [
          call({
            effort: "",
            input_tokens: 702_211,
            cached_input_tokens: 612_905,
            output_tokens: 21_233,
            model_round_trips: 4,
          }),
        ],
      },
    ],
    report_date: "2026-12-14",
    paper_hash: "hash",
  };
}

describe("step usage table", () => {
  it("lists preparation first, then steps by how they ran", () => {
    const provenance = buildRunProvenance({
      report: report(),
      durationSecs: 943,
    });
    const table = buildUsageTable(provenance, report());

    expect(
      table.groups.map((group) => [
        group.label,
        group.rows.map((row) => row.label),
      ]),
    ).toEqual([
      ["Preparation", ["Reading document", "Choosing reviewers"]],
      ["Ran in parallel · 1 step", ["Contribution & Literature"]],
      ["Ran in order", ["Rank Findings"]],
    ]);

    const [reading, planning] = table.groups[0].rows;
    expect(reading).toEqual(
      expect.objectContaining({ model: "", seconds: 112 }),
    );
    // A stage's own wall-clock time, not just its call time.
    expect(planning).toEqual(
      expect.objectContaining({
        model: "gpt-6.3-astra-xhigh",
        provider: "ChatGPT CLI",
        seconds: 73,
        requests: 6,
        uncached: 96_412,
        cached: 412_880,
        peak: 118_305,
        output: 6_940,
      }),
    );
    expect(table.groups[1].rows[0]).toEqual(
      expect.objectContaining({ seconds: 192, requests: 10, tools: 8 }),
    );
    // A provider default thinking level adds nothing to the model name.
    expect(table.groups[2].rows[0].model).toBe("gpt-6.3-astra");

    expect(table.total).toEqual(
      expect.objectContaining({
        seconds: 943,
        requests: 20,
        tools: 8,
        uncached: 2_353_407 - 2_024_718,
        cached: 2_024_718,
        peak: 142_944,
        output: 35_735,
      }),
    );
    expect(table.modelSeconds).toBe(73 + 192 + 49);
    expect(table.showCacheWrite).toBe(false);
  });

  it("says when reused steps used more than the review itself", () => {
    const rows = { input_tokens: 2_353_407, cached_input_tokens: 2_024_718 };
    const exceeds = (usage: { input_tokens: number; output_tokens: number }) =>
      buildUsageTable(
        buildRunProvenance({
          report: report(),
          manifest: {
            run_id: "run-1",
            usage: { ...rows, cache_write_input_tokens: 0, ...usage },
          },
        }),
        report(),
      ).rowsExceedTotal;
    expect(exceeds({ input_tokens: 2_353_407, output_tokens: 35_735 })).toBe(
      false,
    );
    // Reading and planning calls that no row holds.
    expect(exceeds({ input_tokens: 2_900_000, output_tokens: 40_000 })).toBe(
      false,
    );
    expect(exceeds({ input_tokens: 700_000, output_tokens: 21_000 })).toBe(
      true,
    );
  });

  it("keeps planning rows when an older caller passes no report", () => {
    const provenance = buildRunProvenance({ report: report() });
    const table = buildUsageTable(provenance);
    expect(table.groups[0].rows.map((row) => row.label)).toEqual([
      "Choosing reviewers",
    ]);
  });

  it("leaves out skipped steps and names no model for a Pipeline check", () => {
    const base = report();
    const withChecks: PipelineReport = {
      ...base,
      step_outputs: [
        ...base.step_outputs,
        {
          step_id: "code",
          step_label: "Code review",
          phase: "parallel",
          agent: "",
          raw_text: "_(skipped: run_if condition not met)_",
          skipped: true,
        },
        {
          step_id: "references",
          step_label: "Reference check",
          phase: "sequential",
          agent: "pipeline",
          provider: "pipeline",
          model: "references@2",
          raw_text: "{}",
          duration_secs: 4,
        },
      ],
    };
    const provenance = buildRunProvenance({ report: withChecks });
    const table = buildUsageTable(provenance, withChecks);
    const labels = table.groups.flatMap((group) =>
      group.rows.map((row) => row.label),
    );
    expect(labels).not.toContain("Code review");
    expect(table.groups[1].label).toBe("Ran in parallel · 1 step");
    expect(
      table.groups[2].rows.find((row) => row.label === "Reference check"),
    ).toEqual(expect.objectContaining({ model: "", provider: "", seconds: 4 }));
    expect(table.modelSeconds).toBe(73 + 192 + 49);
    // Neither appears as a model, and no model went unreported.
    expect(runModels(provenance)).toEqual({
      lines: [{ model: "gpt-6.3-astra-xhigh", provider: "ChatGPT CLI" }],
      usesProviderDefault: false,
    });
  });

  it("shows what a failed step spent under the name the run showed", () => {
    const failed: PipelineReport = {
      ...report(),
      failed_steps: [
        {
          step_id: "auto_synthesis",
          step_label: "Check Related Comments",
          phase: "sequential",
          error: "The checker’s answer was incomplete.",
          calls: [
            call({
              input_tokens: 9_000,
              output_tokens: 400,
              duration_secs: 30,
            }),
            call({
              input_tokens: 6_000,
              output_tokens: 200,
              duration_secs: 20,
            }),
          ],
        },
        // A failure that made no call adds no row.
        {
          step_id: "auto_validate",
          step_label: "Rank Findings",
          phase: "sequential",
          error: "Not started",
        },
      ],
    };
    const table = buildUsageTable(
      buildRunProvenance({ report: failed }),
      failed,
    );
    expect(table.groups[2].rows.map((row) => row.label)).toEqual([
      "Rank Findings",
      "Validate reviewer feedback (failed)",
    ]);
    expect(table.groups[2].rows[1]).toEqual(
      expect.objectContaining({ seconds: 50, output: 600, requests: 2 }),
    );
  });

  it("names the last Paper Review steps as the preview and progress do", () => {
    const base = report();
    const paper: PipelineReport = {
      ...base,
      step_outputs: base.step_outputs.map((step) =>
        step.step_id === "rank" ? { ...step, step_id: "auto_validate" } : step,
      ),
    };
    const table = buildUsageTable(buildRunProvenance({ report: paper }), paper);
    expect(table.groups[2].rows[0].label).toBe("Produce final review");
  });

  it("names each model once for the run facts", () => {
    const provenance = buildRunProvenance({ report: report() });
    expect(runModels(provenance)).toEqual({
      lines: [{ model: "gpt-6.3-astra-xhigh", provider: "ChatGPT CLI" }],
      usesProviderDefault: false,
    });
  });
});

describe("step usage formatting", () => {
  it("joins a model and its thinking level", () => {
    expect(modelWithThinking("gpt-6.3-astra", ["xhigh"])).toBe(
      "gpt-6.3-astra-xhigh",
    );
    expect(modelWithThinking("gpt-6.3-astra", ["ChatGPT default"])).toBe(
      "gpt-6.3-astra",
    );
    expect(modelWithThinking("claude-opus", ["high", "max"])).toBe(
      "claude-opus · high, max",
    );
  });

  it("keeps three significant digits and rolls over units", () => {
    expect(compactCount(412)).toBe("412");
    expect(compactCount(7_562)).toBe("7.56k");
    expect(compactCount(142_944)).toBe("143k");
    expect(compactCount(998_933)).toBe("999k");
    expect(compactCount(999_700)).toBe("1M");
    expect(compactCount(1_141_904)).toBe("1.14M");
    expect(compactCount(25_825_885)).toBe("25.8M");
  });
});
