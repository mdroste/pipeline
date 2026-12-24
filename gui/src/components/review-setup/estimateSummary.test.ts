import { describe, expect, it } from "vitest";
import type { ExecutionPlanEnvelope } from "../../lib/appRunPreparation";
import type { RosterEntry } from "../../lib/reviewModelTypes";
import type { UsageEstimate } from "../../lib/usageEstimate";
import {
  batchHeadline,
  confirmationReasons,
  estimateHeadline,
  inputKindLabel,
  modelSummary,
  subscriptionPlans,
} from "./estimateSummary";

const estimate: UsageEstimate = {
  documentTokens: 1000,
  callsLow: 18,
  callsHigh: 30,
  inputTokensLow: 1,
  inputTokensHigh: 2,
  cachedInputTokensLow: 0,
  cachedInputTokensHigh: 0,
  outputTokensLow: 1,
  outputTokensHigh: 2,
  apiCostLow: 0.4,
  apiCostHigh: 1.1,
  unpricedCalls: 0,
  subscriptionCallsHigh: 0,
  exceedsCostLimit: false,
  exceedsCallLimit: false,
};

function entry(patch: Partial<RosterEntry>): RosterEntry {
  return {
    stage: "parallel",
    label: "Reviewers",
    step_ids: [],
    step_labels: [],
    provider: "codex",
    transport: "cli",
    model: { mode: "pinned", model: "gpt-5.2" },
    effort: "high",
    source: "review",
    note: null,
    ...patch,
  };
}

function plan(patch: Partial<ExecutionPlanEnvelope>): ExecutionPlanEnvelope {
  return {
    profileId: "paper",
    profileConfigSnapshotId: "cfg",
    profileSnapshotId: "run",
    inputMode: "document",
    inputInterpretation: "document",
    variables: [],
    inputSlots: [],
    readiness: { deps: [], ready: true },
    stages: [],
    usageEstimate: estimate,
    ...patch,
  };
}

describe("estimate summaries", () => {
  it("says so when nothing calls a model", () => {
    expect(estimateHeadline({ ...estimate, callsLow: 0, callsHigh: 0 })).toBe(
      "No model calls",
    );
  });

  it("leads with calls, then list price or whose plan", () => {
    expect(estimateHeadline(estimate)).toBe(
      "About 18–30 model calls · $0.40–$1.10 at API list price",
    );
    expect(
      estimateHeadline(
        {
          ...estimate,
          apiCostLow: null,
          apiCostHigh: null,
          subscriptionCallsHigh: 30,
        },
        [entry({}), entry({ provider: "claude" })],
      ),
    ).toBe(
      "About 18–30 model calls · counts toward your ChatGPT and Claude plans",
    );
  });

  it("leaves the usage-limit backup and API models out of the plan", () => {
    expect(
      subscriptionPlans([
        entry({ stage: "fallback", provider: "claude" }),
        entry({ provider: "antigravity", transport: "api" }),
      ]),
    ).toBe("your plan");
    expect(
      modelSummary([
        entry({}),
        entry({ stage: "fallback", provider: "claude" }),
      ]),
    ).toBe("ChatGPT gpt-5.2 (high)");
  });

  it("says how many requests an API reviewer may send against a call limit", () => {
    const over = { ...estimate, exceedsCallLimit: true, maxCalls: 40 };
    const reasons = (requestsHigh: number) =>
      confirmationReasons([plan({ usageEstimate: { ...over, requestsHigh } })]);
    expect(reasons(600)).toHaveLength(2);
    expect(reasons(600)[1]).toContain(
      "limit of 40 model calls. This review may send up to 600.",
    );
    // A subscription sends no more than the calls already shown.
    expect(reasons(estimate.callsHigh)).toHaveLength(1);
  });

  it("asks for confirmation only for limits, unpriced calls, and left-out files", () => {
    expect(confirmationReasons([plan({})])).toEqual([]);
    expect(
      confirmationReasons([
        plan({ usageEstimate: { ...estimate, exceedsCallLimit: true } }),
        plan({ inputNotices: ["3 files won't fit."] }),
      ]),
    ).toEqual([
      expect.stringMatching(/may exceed your limit/),
      "3 files won't fit.",
    ]);
  });

  it("totals a batch and names input kinds in words", () => {
    expect(batchHeadline([plan({}), plan({})])).toBe(
      "2 documents · About 36–60 model calls in total · $0.80–$2.20 at API list price",
    );
    expect(inputKindLabel("latex_project")).toBe("LaTeX project");
    expect(inputKindLabel("source_tree")).toBe("Source folder");
    expect(inputKindLabel("odd_kind")).toBe("Odd kind");
  });
});

describe("a local model's time", () => {
  const local = (low: number | null, high: number | null) =>
    estimateHeadline({
      ...estimate,
      apiCostLow: null,
      apiCostHigh: null,
      unpricedCalls: 0,
      subscriptionCallsHigh: 0,
      localCallsHigh: 12,
      localSecondsLow: low,
      localSecondsHigh: high,
    });

  it("is given once the model has been timed", () => {
    expect(local(null, null)).toContain("runs on your local model");
    expect(local(1200, 3100)).toContain(
      "about 20–50 minutes on your local model",
    );
    expect(local(6000, 17000)).toContain("about 2–5 hours on your local model");
    expect(local(100, 420)).toContain("about 2–7 minutes on your local model");
    expect(local(20, 60)).toContain(
      "about a minute or two on your local model",
    );
  });
});
