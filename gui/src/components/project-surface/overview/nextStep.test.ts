import { expect, it } from "vitest";
import { nextStep } from "./nextStep";
import { versionControlText } from "./Status";
import type { OverviewData } from "./useOverviewData";
import type { RepositoryStatus } from "../../../lib/repositoryClient";

const model = (patch: Partial<OverviewData>) =>
  ({ due: [], tiles: [], documents: [], ...patch }) as unknown as OverviewData;

it("picks the first open item, then the work left off, then what is missing", () => {
  const row = {
    id: "edit-1",
    text: "Tighten Section 5",
    detail: "Edit ready for your decision",
    action: { kind: "tab", label: "Review edit", tab: "edits" },
  };
  const tile = {
    id: "conversation",
    label: "Conversation",
    title: "Event study",
    where: "What about leads?",
    at: "2026-12-01",
    sessionId: "s1",
  };
  expect(
    nextStep(model({ due: [row], tiles: [tile] } as never), true),
  ).toMatchObject({
    title: "Tighten Section 5",
    button: "Review edit",
    rowId: "edit-1",
  });
  expect(nextStep(model({ tiles: [tile] } as never), true)).toMatchObject({
    title: "Event study",
    button: "Resume",
    tileId: "conversation",
  });
  expect(nextStep(model({}), false)).toMatchObject({
    button: "Attach folder",
    run: { kind: "attach" },
  });
  expect(nextStep(model({}), true)).toMatchObject({
    button: "Add document",
  });
  expect(nextStep(model({ documents: [{}] } as never), true)).toMatchObject({
    title: "Nothing needs your attention.",
    button: "Ask",
  });
});

it("states version control without branch names, ahead or behind", () => {
  const status = {
    branch: "main",
    upstream: "origin/main",
    ahead: 0,
    behind: 0,
    fetchedAt: "2026-12-01T00:00:00Z",
    changed: 2,
    untracked: 1,
    conflicts: 0,
    remote: { name: "origin", host: "github.com" },
  } as unknown as RepositoryStatus;
  expect(versionControlText(status, false)).toBe(
    "3 changes not yet saved · Up to date with GitHub",
  );
  expect(
    versionControlText(
      { ...status, changed: 0, untracked: 0, behind: 1 },
      false,
    ),
  ).toBe("All changes saved to version history · 1 new commit on GitHub");
  expect(versionControlText({ ...status, ahead: 2 }, true)).toBe(
    "3 changes not yet saved · Sync needed · may be out of date",
  );
  expect(
    versionControlText({ ...status, remote: null, conflicts: 1 }, false),
  ).toBe("1 file has conflicting changes · 3 changes not yet saved");
});
