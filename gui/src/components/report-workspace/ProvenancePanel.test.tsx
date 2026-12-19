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

it("shows skipped steps on their own when no step ran", () => {
  render(
    <ProvenancePanel
      provenance={provenance}
      quality={quality({ skipped: ["a", "b", "c"] })}
      status="completed"
    />,
  );
  expect(summary()).toHaveTextContent("3steps skipped");
  expect(summary()).not.toHaveTextContent("0 of 0");
  expect(summary()).not.toHaveTextContent("steps completed");
});

it("counts completed steps against those that ran, with skipped ones apart", () => {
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
  expect(summary()).toHaveTextContent("2 of 3steps completed · 1 skipped");
});
