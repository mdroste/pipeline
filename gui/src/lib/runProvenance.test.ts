import { describe, expect, it } from "vitest";
import type { PipelineReport } from "./reviewTypes";
import {
  aggregateProviderModelUsage,
  aggregateStepModelUsage,
  buildRunProvenance,
  namedModelSummary,
  provenanceMarkdown,
} from "./runProvenance";

function report(): PipelineReport {
  return {
    orientation: {
      metadata: {
        title: "Networks and Policy",
        authors: ["Ada Economist"],
        date: "",
        paper_type: "theory",
      },
      sections: [],
      formal_results: [],
      tables_figures: [],
      notation: [],
      stated_contribution: "",
      key_references: [],
      extraction_quality_notes: [],
    },
    step_outputs: [
      {
        step_id: "technical",
        step_label: "Technical",
        phase: "parallel",
        agent: "codex+claude",
        provider: "codex",
        model: "gpt-5.6-sol",
        raw_text: "",
        input_tokens: 999,
        output_tokens: 999,
        calls: [
          {
            provider: "codex",
            model: "gpt-5.6-sol",
            model_transport: "cli",
            effort: "high",
            input_tokens: 1_000,
            output_tokens: 100,
            cached_input_tokens: 700,
          },
          {
            provider: "claude",
            model: "claude-opus-4-8",
            model_transport: "api",
            effort: "max",
            input_tokens: 2_000,
            output_tokens: 200,
            cached_input_tokens: 1_500,
          },
        ],
      },
    ],
    failed_steps: [],
    report_date: "2026-08-09T12:00:00Z",
    paper_hash: "hash",
  };
}

describe("run provenance", () => {
  it("uses per-call records to split multi-provider and multi-model usage", () => {
    expect(aggregateProviderModelUsage(report())).toEqual([
      expect.objectContaining({
        provider: "ChatGPT",
        model: "gpt-5.6-sol",
        transports: ["CLI"],
        efforts: ["high"],
        input_tokens: 1_000,
        output_tokens: 100,
        cached_input_tokens: 700,
      }),
      expect.objectContaining({
        provider: "Claude",
        model: "claude-opus-4-8",
        transports: ["API"],
        efforts: ["max"],
        input_tokens: 2_000,
        output_tokens: 200,
        cached_input_tokens: 1_500,
      }),
    ]);
  });

  it("keeps step boundaries while splitting a multi-model step", () => {
    const usage = aggregateStepModelUsage(report());

    expect(usage).toEqual([
      expect.objectContaining({
        step_id: "technical",
        step_label: "Technical",
        provider: "ChatGPT",
        model: "gpt-5.6-sol",
        input_tokens: 1_000,
        output_tokens: 100,
      }),
      expect.objectContaining({
        step_id: "technical",
        step_label: "Technical",
        provider: "Claude",
        model: "claude-opus-4-8",
        input_tokens: 2_000,
        output_tokens: 200,
      }),
    ]);
  });

  it("names a recorded model and marks one that was only expected", () => {
    const expected = report();
    expected.step_outputs[0].calls![0].model_basis = "expected";
    expected.step_outputs[0].calls![1].effort = "";
    const rows = aggregateProviderModelUsage(expected);
    expect(rows.map((row) => row.model)).toEqual([
      "gpt-5.6-sol (expected)",
      "claude-opus-4-8",
    ]);
    expect(rows[1].efforts).toEqual(["Anthropic API default"]);
  });

  it("separates the provider default placeholder from named models", () => {
    const withDefault = report();
    withDefault.step_outputs[0].calls![1].model = "Provider default";
    expect(
      namedModelSummary(buildRunProvenance({ report: withDefault })),
    ).toEqual({ models: "gpt-5.6-sol", usesProviderDefault: true });

    const allDefault = report();
    allDefault.step_outputs[0].calls![0].model = "Provider default";
    allDefault.step_outputs[0].calls![1].model = "Provider default";
    expect(
      namedModelSummary(buildRunProvenance({ report: allDefault })),
    ).toEqual({
      models:
        "ChatGPT's choice (not recorded), Anthropic API's choice (not recorded)",
      usesProviderDefault: false,
    });

    expect(namedModelSummary(buildRunProvenance({ report: report() }))).toEqual(
      {
        models: "gpt-5.6-sol, claude-opus-4-8",
        usesProviderDefault: false,
      },
    );
  });

  it("says no model ran when Pipeline checks did all the work", () => {
    const checks = report();
    checks.step_outputs = [
      {
        ...checks.step_outputs[0],
        agent: "pipeline",
        provider: "pipeline",
        model: "replication_static@1",
        calls: [],
      },
    ];
    expect(buildRunProvenance({ report: checks }).model_summary).toBe(
      "No model",
    );
    checks.step_outputs = [
      { ...checks.step_outputs[0], agent: "", provider: "", model: "" },
    ];
    expect(buildRunProvenance({ report: checks }).model_summary).not.toBe(
      "No model",
    );
  });

  it("calls the manifest's creation time the start of the run", () => {
    const { started } = buildRunProvenance({
      report: report(),
      manifest: {
        created: "2026-10-31T15:00:00-04:00",
        duration_secs: 3_000,
      } as never,
    });
    expect(started).toBe("2026-10-31T15:00:00-04:00");
  });

  it("keeps every provider and model visible and uses run-wide totals", () => {
    const provenance = buildRunProvenance({
      report: report(),
      runId: "run-123",
      manifest: {
        run_id: "run-123",
        profile_name: "Paper Review (Full)",
        provider: "codex",
        usage: {
          input_tokens: 3_500,
          output_tokens: 350,
          cached_input_tokens: 2_300,
        },
      },
    });

    expect(provenance.provider_summary).toBe("ChatGPT, Claude");
    expect(provenance.model_summary).toBe("gpt-5.6-sol, claude-opus-4-8");
    expect(provenance.totals.input_tokens).toBe(3_500);
    expect(provenance.usage_matches_total).toBe(false);

    const markdown = provenanceMarkdown(provenance);
    expect(markdown).toContain("# Pipeline");
    expect(markdown).toContain("**Document:** Networks and Policy");
    expect(markdown).toContain("**Review:** Paper Review (Full)");
    expect(markdown).toContain(
      "**Token usage:** 3,500 input · 350 output · 2,300 cached",
    );
    expect(markdown).toContain(
      "**Models / providers:** ChatGPT (CLI) / gpt-5.6-sol / effort high; Claude (API) / claude-opus-4-8 / effort max",
    );
    expect(markdown).not.toContain("## Run provenance");
    expect(markdown).not.toContain("**Run total**");
  });

  it("lists planning calls first so the rows add up to the run total", () => {
    const withPlanning: PipelineReport = {
      ...report(),
      stage_usage: [
        {
          stage: "orienting",
          label: "Choosing reviewers",
          duration_secs: 73,
          calls: [
            {
              provider: "codex",
              model: "gpt-5.6-sol",
              model_transport: "cli",
              effort: "xhigh",
              input_tokens: 500,
              output_tokens: 50,
              cached_input_tokens: 100,
              peak_input_tokens: 300,
              model_round_trips: 2,
              tool_calls: {
                text_file: 3,
                image: 0,
                web: 0,
                shell_or_other: 0,
                unknown: 0,
              },
            },
          ],
        },
        // Local extraction calls no model and adds no row.
        { stage: "extracting", label: "Reading document", calls: [] },
      ],
    };

    const rows = aggregateStepModelUsage(withPlanning);
    expect(rows.map((row) => row.step_label)).toEqual([
      "Choosing reviewers",
      "Technical",
      "Technical",
    ]);
    expect(rows[0]).toEqual(
      expect.objectContaining({
        step_id: "stage:orienting",
        provider: "ChatGPT",
        model: "gpt-5.6-sol",
        efforts: ["xhigh"],
        input_tokens: 500,
        peak_input_tokens: 300,
        requests: 2,
        tools: 3,
      }),
    );
    expect(aggregateProviderModelUsage(withPlanning)[0].efforts).toEqual([
      "xhigh",
      "high",
    ]);

    const provenance = buildRunProvenance({
      report: withPlanning,
      manifest: {
        run_id: "run-123",
        usage: {
          input_tokens: 3_500,
          output_tokens: 350,
          cached_input_tokens: 2_300,
        },
      },
    });
    expect(provenance.usage_matches_total).toBe(true);
  });

  it("survives a paper-shaped survey with no metadata or authors", () => {
    // Schema-less profiles validate the survey only as a JSON object, so a
    // paper-shaped survey (stated_contribution present) may omit metadata
    // entirely or return authors as null; the view must not throw.
    const partial = report();
    partial.orientation = {
      stated_contribution: "A new estimator",
    } as PipelineReport["orientation"];
    const provenance = buildRunProvenance({
      report: partial,
      summary: null,
      manifest: null,
      durationSecs: null,
    });
    expect(provenance.subject).toBe("Pipeline report");
    expect(provenance.authors).toEqual([]);

    const nullAuthors = report();
    (nullAuthors.orientation as Record<string, unknown>).metadata = {
      title: "T",
      authors: null,
    };
    const fromNull = buildRunProvenance({
      report: nullAuthors,
      summary: null,
      manifest: null,
      durationSecs: null,
    });
    expect(fromNull.subject).toBe("T");
    expect(fromNull.authors).toEqual([]);
  });
});

it("takes per-request maxima and flags only measured Astra API crossings", () => {
  const r = report();
  const step = r.step_outputs[0];
  const call = {
    provider: "codex",
    model: "gpt-6.3-astra",
    model_transport: "api",
    input_tokens: 880000,
    peak_input_tokens: 272000,
    model_round_trips: 3,
    tool_calls: {
      web: 2,
      image: 1,
      unknown: 0,
      text_file: 0,
      shell_or_other: 0,
    },
  };
  step.calls = [
    call,
    { ...call, model_transport: "cli", peak_input_tokens: 380000 },
  ];
  const [row] = aggregateStepModelUsage(r);
  expect(row.peak_input_tokens).toBe(380000);
  expect(row.requests).toBe(6);
  expect(row.tools).toBe(6);
  expect(row.long_context_api).toBeUndefined();
  step.calls.push({ ...call, peak_input_tokens: 272001 });
  expect(aggregateStepModelUsage(r)[0].long_context_api).toBe(true);
  expect(
    aggregateStepModelUsage(report())[0].peak_input_tokens,
  ).toBeUndefined();
});
