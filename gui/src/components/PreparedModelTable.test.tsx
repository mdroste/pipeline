import { render, screen, within } from "@testing-library/react";
import { expect, it } from "vitest";
import PreparedModelTable from "./PreparedModelTable";
import type { RosterEntry } from "../lib/reviewModelTypes";

it("shows the prepared model, thinking, source, extraction, and backup choices", () => {
  const entry = (patch: Partial<RosterEntry>): RosterEntry => ({
    stage: "parallel",
    label: "Review",
    step_ids: [],
    step_labels: [],
    provider: "codex",
    transport: "api",
    model: { mode: "automatic" },
    effort: "",
    source: "default",
    note: null,
    ...patch,
  });
  render(
    <PreparedModelTable
      entries={[
        entry({
          step_labels: ["Proofs"],
          model: { mode: "pinned", model: "saved-model-v2" },
          effort: "high",
          source: "workflow",
        }),
        entry({ stage: "extraction", label: "Read PDF" }),
        entry({
          stage: "adaptive",
          label: "Subject and method specialists",
          model: { mode: "pinned", model: "review-model" },
          note: "2–6 calls per document. Selected during preparation.",
        }),
        entry({
          stage: "sequential",
          step_ids: ["auto_synthesis", "auto_validate"],
          step_labels: ["Check Related Comments", "Rank Findings"],
          model: { mode: "pinned", model: "editor-model" },
        }),
        entry({
          stage: "fallback",
          label: "Backup",
          note: "Used when the first provider reaches its usage limit.",
        }),
      ]}
    />,
  );
  const proof = screen
    .getByRole("rowheader", { name: "Proofs" })
    .closest("tr")!;
  expect(
    within(proof).getByText("saved-model-v2", { exact: false }),
  ).toBeVisible();
  expect(within(proof).getByText("high")).toBeVisible();
  expect(
    screen.getAllByText("Automatic — chosen at launch", { exact: false }),
  ).toHaveLength(2);
  expect(screen.getByRole("rowheader", { name: "Read PDF" })).toBeVisible();
  const adaptive = screen.getByRole("row", {
    name: /^Subject and method specialists/,
  });
  expect(within(adaptive).getByText(/2–6 calls per document/)).toBeVisible();
  expect(within(adaptive).getByText(/review-model/)).toBeVisible();
  expect(
    screen.getByRole("row", {
      name: /^Validate reviewer feedback, Produce final review/,
    }),
  ).toHaveTextContent("editor-model");
  expect(
    screen.getByText(/first provider reaches its usage limit/),
  ).toBeVisible();
});
