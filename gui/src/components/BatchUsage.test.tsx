import { render, screen, within } from "@testing-library/react";
import { expect, it } from "vitest";
import BatchUsage from "./BatchUsage";
import { prepareBatchDocuments, type BatchDocument } from "../lib/batchReview";
import type { ExecutionPlanEnvelope } from "../lib/appRunPreparation";

function plan(
  calls: number,
  cost: number,
  notices: string[] = [],
): ExecutionPlanEnvelope {
  return {
    profileId: "review",
    profileConfigSnapshotId: "cfg",
    profileSnapshotId: "run",
    variables: [],
    inputSlots: [],
    stages: [],
    inputMode: "document",
    inputInterpretation: "document",
    inputNotices: notices,
    readiness: { deps: [], ready: true },
    usageEstimate: {
      callsLow: calls,
      callsHigh: calls + 1,
      apiCostLow: cost,
      apiCostHigh: cost * 2,
      documentTokens: 2000,
      inputTokensLow: 100,
      inputTokensHigh: 200,
      outputTokensLow: 100,
      outputTokensHigh: 200,
      unpricedCalls: 0,
      subscriptionCallsHigh: 0,
      exceedsCallLimit: false,
      exceedsCostLimit: false,
      maxCalls: 20,
    },
  };
}

it("shows the same total and file-specific warning in either document order", () => {
  const first: BatchDocument = { path: "short.pdf", plan: plan(1, 0.5) };
  const second: BatchDocument = {
    path: "long.pdf",
    plan: plan(4, 2, ["Appendix exceeds the input limit."]),
  };
  const view = render(<BatchUsage documents={[first, second]} />);
  for (const documents of [
    [first, second],
    [second, first],
  ]) {
    view.rerender(<BatchUsage documents={documents} />);
    expect(screen.getByText(/5–7 model calls across 2/)).toBeVisible();
    expect(screen.getByText(/\$2\.50–\$5\.00/)).toBeVisible();
    expect(
      within(
        screen.getByRole("status", { name: "Warnings for long.pdf" }),
      ).getByText("long.pdf"),
    ).toBeVisible();
    expect(screen.getByText("Appendix exceeds the input limit.")).toBeVisible();
    expect(
      screen.getByText(/Limits per review · 20 model calls/),
    ).toBeVisible();
  }
});

it("identifies the failing document during batch preparation", async () => {
  const prepare = async (path: string) =>
    path === "good.pdf"
      ? plan(1, 1)
      : { ...plan(2, 1), readiness: { deps: [], ready: false } };
  await expect(
    prepareBatchDocuments(["good.pdf", "broken.pdf"], prepare),
  ).rejects.toThrow(/broken.pdf/);
});
it("identifies different recipients and missing estimates by document", () => {
  render(
    <BatchUsage
      documents={[
        { path: "a.pdf", plan: { ...plan(1, 2), providers: ["claude"] } },
        {
          path: "b.pdf",
          plan: {
            ...plan(2, 1),
            providers: ["antigravity"],
            usageEstimate: undefined,
          },
        },
      ]}
    />,
  );
  expect(screen.getByText("b.pdf").closest("section")).toHaveTextContent(
    "Gemini",
  );
  expect(screen.getByText("a.pdf").closest("section")).toHaveTextContent(
    "Claude",
  );
  expect(
    screen.getByText("Usage unavailable for 1 of 2 documents."),
  ).toBeVisible();
});
it("accepts a distinct launch fingerprint per paper", async () => {
  const docs = await prepareBatchDocuments(
    ["a.pdf", "b.pdf"],
    async (path) => ({ ...plan(1, 1), profileSnapshotId: path }),
  );
  expect(docs.map((doc) => doc.plan.profileSnapshotId)).toEqual([
    "a.pdf",
    "b.pdf",
  ]);
});
it("refuses mixed profile settings with the affected path", async () => {
  await expect(
    prepareBatchDocuments(["a.pdf", "b.pdf"], async (path) => ({
      ...plan(1, 1),
      profileConfigSnapshotId: path,
    })),
  ).rejects.toThrow(/b.pdf.*changed/);
});
