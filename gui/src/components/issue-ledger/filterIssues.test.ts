import { expect, it } from "vitest";
import type { ProjectIssue } from "../../lib/reviewCollectionTypes";
import { filterIssues, type LedgerFilters } from "./filterIssues";

const issue = (
  id: string,
  overrides: Partial<ProjectIssue> = {},
  observed = "2026-01-01",
) =>
  ({
    id,
    title: id,
    section: "",
    note: "",
    severity: "",
    status: "open",
    occurrences: [
      {
        run_id: `run-${id}`,
        profile_id: `profile-${id}`,
        profile_name: `Workflow ${id}`,
        input_name: "draft.pdf",
        step_label: "Reviewer",
        body: `The body of ${id}`,
        observed_at: observed,
      },
    ],
    ...overrides,
  }) as unknown as ProjectIssue;

const all: LedgerFilters = {
  search: "",
  status: "all",
  severity: "all",
  workflow: "all",
  run: "all",
};
const ids = (issues: ProjectIssue[], filters: Partial<LedgerFilters> = {}) =>
  filterIssues(issues, { ...all, ...filters }).map(({ id }) => id);

it("lists by status, then severity in any case, then newest observation", () => {
  const issues = [
    issue("dismissed", { status: "dismissed", severity: "High" }),
    issue("minor", { severity: "minor" }),
    issue("older", { severity: "MAJOR" }),
    issue("newer", { severity: "high" }, "2026-02-01"),
    issue("regressed", { status: "regressed" }),
  ];
  expect(ids(issues)).toEqual([
    "regressed",
    "newer",
    "older",
    "minor",
    "dismissed",
  ]);
  expect(issues[0].id).toBe("dismissed");
});

it("narrows by each filter and searches what was observed", () => {
  const issues = [
    issue("a", { severity: "high" }),
    issue("b", { status: "addressed", note: "Ask the coauthor" }),
  ];
  expect(ids(issues, { status: "addressed" })).toEqual(["b"]);
  expect(ids(issues, { severity: "high" })).toEqual(["a"]);
  expect(ids(issues, { workflow: "profile-b" })).toEqual(["b"]);
  expect(ids(issues, { run: "run-a" })).toEqual(["a"]);
  expect(ids(issues, { search: "  THE BODY OF B " })).toEqual(["b"]);
  expect(ids(issues, { search: "coauthor" })).toEqual(["b"]);
  expect(ids(issues, { status: "addressed", severity: "high" })).toEqual([]);
});
