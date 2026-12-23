import { expect, it } from "vitest";
import { nextStep } from "./nextStep";
import { versionControlText } from "./Status";
import type { OverviewData } from "./useOverviewData";
import type { RepositoryStatus } from "../../../lib/repositoryClient";

const model = (patch: object) =>
  ({
    due: [],
    tiles: [],
    documents: [],
    preferences: {},
    ...patch,
  }) as unknown as OverviewData;

const row = (id: string, category: string, action: object, text = id) => ({
  id,
  text,
  category,
  version: "1",
  action: { kind: "tab", label: "Open", ...action },
});
const blocker = row("build", "blocker", { tab: "writing" });
const edit = row("edit-1", "decision", { label: "Review edit", tab: "edits" });
const stale = row("output:t4", "decision", { tab: "exhibits" });
const suggested = row("note-1", "decision", { kind: "notes", noteId: "1" });
const task = row("task-1", "task", { label: "Open task", tab: "tasks" });
const suggestion = row("draft", "suggestion", { tab: "reviews" });
const nextStepNote = { id: "n1", body: "Re-estimate Table 4" };
const conversation = {
  id: "conversation",
  title: "Event study",
  where: "What about leads?",
  sessionId: "s1",
};
const file = { id: "code", title: "event_study.do", where: "line 12" };

it("puts what the researcher decided before what Pipeline noticed", () => {
  // Each step removes the winner and expects the next in line.
  const due = [stale, suggested, suggestion, task, edit, blocker];
  const tiles = [conversation];
  const pick = (patch: object) =>
    nextStep(model({ due, tiles, nextStepNote, ...patch }), true);
  expect(pick({})).toMatchObject({ rowId: "build" });
  const clear = due.filter((item) => item !== blocker);
  expect(pick({ due: clear })).toMatchObject({
    rowId: "edit-1",
    button: "Review edit",
  });
  const decided = clear.filter((item) => item !== edit);
  expect(pick({ due: decided })).toMatchObject({
    title: "Re-estimate Table 4",
    button: "Open note",
    run: { action: { kind: "notes", noteId: "n1" } },
  });
  expect(pick({ due: decided, nextStepNote: undefined })).toMatchObject({
    rowId: "task-1",
  });
  expect(
    pick({ due: [suggested, suggestion, stale], nextStepNote: undefined }),
  ).toMatchObject({ rowId: "output:t4" });
  expect(
    pick({ due: [suggested, suggestion], nextStepNote: undefined }),
  ).toMatchObject({ title: "Event study", button: "Resume" });
  expect(
    pick({ due: [suggested, suggestion], tiles: [], nextStepNote: undefined }),
  ).toMatchObject({ rowId: "draft" });
});

it("never offers a suggested note, unless the researcher pinned it", () => {
  const only = { due: [suggested], documents: [{}] };
  expect(nextStep(model(only), true)).toMatchObject({
    title: "Plan what to do next.",
    button: "Ask",
  });
  expect(
    nextStep(
      model({
        ...only,
        preferences: { "note-1": { version: "1", pinned: true } },
      }),
      true,
    ),
  ).toMatchObject({ rowId: "note-1" });
});

it("doesn't suggest resuming the conversation already beside the page", () => {
  const tiles = [conversation, file];
  expect(nextStep(model({ tiles }), true, "s1")).toMatchObject({
    title: "event_study.do",
    button: "Continue",
  });
  expect(nextStep(model({ tiles }), true, "another")).toMatchObject({
    title: "Event study",
  });
});

it("falls back to what the project still lacks", () => {
  expect(nextStep(model({}), false)).toMatchObject({
    button: "Attach folder",
    run: { kind: "attach" },
  });
  expect(nextStep(model({}), true)).toMatchObject({
    button: "Add document",
  });
  expect(nextStep(model({ documents: [{}] }), true)).toMatchObject({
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
