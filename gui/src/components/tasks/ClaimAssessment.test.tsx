import { render, screen } from "@testing-library/react";
import { expect, it } from "vitest";
import ClaimAssessment from "./ClaimAssessment";
import type { ClaimRecord } from "../../lib/claimRecord";

it("names a check imported from a package as run on another computer", () => {
  const record: ClaimRecord = {
    schemaVersion: 1,
    subjectVersion: "round-1",
    assessorRole: "Challenger",
    assessorChild: "child",
    acceptedAt: null,
    supported: false,
    objections: [],
    claims: [
      {
        subject: 0,
        target: "Table 2",
        claim: "The slope is 0.42.",
        scope: "Main sample",
        kind: "empirical",
        verdict: "supported",
        required: ["output"],
        meetsRequirements: false,
        objections: ["Missing inspection: checked output."],
        evidence: [
          {
            role: "output",
            evidenceId: "r1-checked1",
            location: "result:slope",
            observed: "0.42",
            origin: "importedExecution",
            digest: "d",
          },
        ],
      },
    ],
  };
  render(<ClaimAssessment record={record} earlier={false} busy={false} />);
  expect(
    screen.getByText(/r1-checked1 \(check run on another computer\)/),
  ).toBeInTheDocument();
  expect(screen.queryByText(/completed check/)).toBeNull();
});
