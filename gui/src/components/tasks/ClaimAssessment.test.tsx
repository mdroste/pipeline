import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ClaimAssessment, { claimRows, numberEvidence } from "./ClaimAssessment";
import type { ClaimRecord } from "../../lib/claimRecord";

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

it("names a command imported from a package as run on another computer", () => {
  render(<ClaimAssessment record={record} earlier={false} busy={false} />);
  expect(
    screen.getByText(/Evidence 1 \(command run on another computer\)/),
  ).toBeInTheDocument();
  expect(screen.queryByText(/completed command/)).toBeNull();
});

it("says what each claim came to in words, and leaves the IDs to Technical details", () => {
  const open = vi.fn();
  const { container } = render(
    <ClaimAssessment
      record={record}
      earlier={false}
      busy={false}
      onEvidence={open}
    />,
  );
  expect(screen.getByText("Evidence incomplete")).toBeInTheDocument();
  expect(
    screen.getByText("Supported · Empirical · Table 2"),
  ).toBeInTheDocument();
  expect(container).not.toHaveTextContent("Accepted");
  for (const internal of ["r1-checked1", "round-1", "child", "Challenger"])
    expect(container).not.toHaveTextContent(internal);
  fireEvent.click(screen.getByRole("button", { name: "Evidence 1" }));
  expect(open).toHaveBeenCalledWith("r1-checked1", expect.any(HTMLElement));
  expect([...numberEvidence(record)]).toEqual([["r1-checked1", "Evidence 1"]]);
  expect(claimRows(record, "Round 1")).toEqual([
    ["Round 1 assessor", "Challenger (child)"],
    ["Round 1 version assessed", "round-1"],
    ["Round 1, Evidence 1", "r1-checked1"],
  ]);
  // A pane that numbers its own records gives the same names here.
  expect(claimRows(record, "Round 1", () => "Evidence 4")).toContainEqual([
    "Round 1, Evidence 4",
    "r1-checked1",
  ]);
});
