import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import {
  historyFixture,
  projectMapFixture,
} from "../../../../e2e/projectMapFixture";
import { catchUp } from "../../../lib/project-map/catchup";
import OverviewSince, { CatchUpPane } from "./OverviewSince";

const now = Date.now();
const since = new Date(now - 24 * 3_600_000).toISOString();
const result = catchUp({
  since,
  now,
  map: projectMapFixture().map,
  history: historyFixture(since).since,
});

it("says on the Overview who changed what, the waiting commits first", () => {
  const onAction = vi.fn();
  const onOpen = vi.fn();
  const onSeen = vi.fn();
  render(
    <OverviewSince
      catchUp={result}
      onAction={onAction}
      onOpen={onOpen}
      onSeen={onSeen}
    />,
  );
  const card = screen.getByRole("region", { name: "Since your last visit" });
  expect(card).toHaveTextContent("Since yesterday");
  const people = within(card).getAllByRole("listitem");
  expect(people[0]).toHaveTextContent("A. RiveraNot merged");
  expect(people[1]).toHaveTextContent(
    "Changed 5 Mechanisms, 1 other file and 05_event_study.R",
  );
  fireEvent.click(within(people[0]).getByRole("button", { name: "Compare" }));
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({ kind: "tab", tab: "version-control" }),
  );
  fireEvent.click(screen.getByRole("button", { name: "File by file →" }));
  expect(onOpen).toHaveBeenCalled();
  fireEvent.click(screen.getByRole("button", { name: "Mark as seen" }));
  expect(onSeen).toHaveBeenCalled();
});

it("lists each change with a way to it, and drafts a question on request", () => {
  const onAction = vi.fn();
  render(<CatchUpPane catchUp={result} onAction={onAction} onSeen={vi.fn()} />);
  const changed = screen.getByRole("region", { name: "What changed" });
  const rows = within(changed).getAllByRole("listitem");
  expect(rows[2]).toHaveTextContent("5 MechanismsA. Rivera · +34 −21 lines");
  fireEvent.click(within(rows[3]).getByRole("button", { name: "Open" }));
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({
      kind: "file",
      location: expect.objectContaining({ path: "code/05_event_study.R" }),
    }),
  );
  expect(
    screen.getByRole("region", { name: "Not merged yet" }),
  ).toHaveTextContent("1 commit by A. Rivera on origin/revision/r1");
  fireEvent.click(
    screen.getByRole("button", { name: "Summarize in a paragraph" }),
  );
  expect(onAction).toHaveBeenLastCalledWith(
    expect.objectContaining({
      kind: "ask",
      prompt: expect.stringContaining("Since yesterday, this changed"),
    }),
  );
});
