import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, expect, it } from "vitest";
import ProvenancePanel from "./ProvenancePanel";
import type { RunProvenance } from "../../lib/runProvenance";
import type { ReportQuality } from "../../lib/reviewTypes";

afterEach(cleanup);

const provenance: RunProvenance = {
  subject: "Paper",
  authors: [],
  workflow: "Paper review",
  started: "2026-12-01T10:00:00Z",
  duration_secs: null,
  run_id: "run-1",
  status: "completed",
  usage: [],
  step_usage: [],
  totals: {
    input_tokens: 0,
    output_tokens: 0,
    cached_input_tokens: 0,
    cache_write_input_tokens: 0,
  },
  usage_matches_total: true,
  provider_summary: "",
  model_summary: "",
};

const quality = (steps: {
  completed?: string[];
  failed?: string[];
  skipped?: string[];
}): ReportQuality => ({
  schema_version: 1,
  status: "completed",
  extraction_method: "",
  input_bytes: 0,
  orientation_included_bytes: 0,
  orientation_omitted_bytes: 0,
  recovered_pages: 0,
  recovered_blocks: 0,
  recovered_assets: 0,
  completed_steps: steps.completed ?? [],
  failed_steps: steps.failed ?? [],
  skipped_steps: steps.skipped ?? [],
  schema_retry_events: 0,
  verified_evidence: 0,
  partially_verified_evidence: 0,
  unverified_evidence: 0,
  manual_review_items: 0,
  reproducibility_hash: "",
});

const summary = () => screen.getByLabelText("Report details");

it("counts completed, failed and skipped steps apart", () => {
  render(
    <ProvenancePanel
      provenance={provenance}
      quality={quality({
        completed: ["a", "b"],
        failed: ["c"],
        skipped: ["d"],
      })}
      status="completed"
    />,
  );
  expect(summary()).toHaveTextContent(
    "Steps2 completed · 1 failed · 1 skipped",
  );
});

it("keeps the time and tokens used, and leaves out what was not reported", () => {
  const { unmount } = render(
    <ProvenancePanel provenance={provenance} status="completed" />,
  );
  expect(screen.queryByText("Duration")).toBeNull();
  expect(screen.queryByText("Tokens")).toBeNull();
  unmount();
  render(
    <ProvenancePanel
      provenance={{
        ...provenance,
        duration_secs: 90,
        totals: { ...provenance.totals, input_tokens: 1200, output_tokens: 30 },
      }}
      status="completed"
    />,
  );
  expect(screen.getByText("Duration")).toBeVisible();
  expect(summary()).toHaveTextContent("Tokens1.2k input · 30 output");
});

it("says who chose a model that was not reported", () => {
  const used = (model: string) => ({
    provider: "Claude",
    model,
    transports: ["CLI"],
    efforts: [],
    input_tokens: 1,
    output_tokens: 1,
    cached_input_tokens: 0,
    cache_write_input_tokens: 0,
  });
  render(
    <ProvenancePanel
      provenance={{
        ...provenance,
        usage: [
          used("claude-opus-5-6"),
          used("Claude Code’s choice (not recorded)"),
        ],
      }}
      status="completed"
    />,
  );
  expect(
    screen.getByText(
      "Some steps ran on a model Claude Code chose and did not report.",
    ),
  ).toBeVisible();
});

it("explains a total that is smaller than the steps, and one that is larger", () => {
  const show = (inputTokens: number) =>
    render(
      <ProvenancePanel
        provenance={{
          ...provenance,
          step_usage: [
            {
              step_id: "claims",
              step_label: "Claims",
              provider: "ChatGPT",
              model: "gpt-6.3-astra",
              transports: ["CLI"],
              efforts: [],
              input_tokens: 5_000,
              output_tokens: 0,
              cached_input_tokens: 0,
              cache_write_input_tokens: 0,
            },
          ],
          totals: { ...provenance.totals, input_tokens: inputTokens },
          usage_matches_total: false,
        }}
        quality={quality({ completed: ["claims"] })}
        status="completed"
      />,
    );
  show(2_000);
  expect(
    screen.getByText(/Steps reused from an earlier review show what they used/),
  ).toBeInTheDocument();
  expect(screen.queryByText(/Totals may include setup/)).toBeNull();
  cleanup();
  show(9_000);
  expect(screen.getByText(/Totals may include setup/)).toBeInTheDocument();
  expect(screen.queryByText(/Steps reused from/)).toBeNull();
});
