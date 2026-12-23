import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import RetainedWorkspaceView from "./RetainedWorkspaceView";

let broken = true;
function Journal() {
  if (broken) throw new Error("The journal could not be read");
  return <p>Journal entries</p>;
}
const page = (tab: "notes" | "journal") => (
  <>
    <nav>Project tabs</nav>
    <RetainedWorkspaceView active={tab === "notes"}>
      <textarea aria-label="Note" />
    </RetainedWorkspaceView>
    <RetainedWorkspaceView active={tab === "journal"}>
      <Journal />
    </RetainedWorkspaceView>
  </>
);

beforeEach(() => {
  broken = true;
  // React reports each caught error.
  vi.spyOn(console, "error").mockImplementation(() => {});
});
afterEach(() => vi.restoreAllMocks());

it("keeps a view's failure to itself, with the tabs and other drafts intact", () => {
  const view = render(page("notes"));
  fireEvent.change(screen.getByLabelText("Note"), {
    target: { value: "Keep this" },
  });
  view.rerender(page("journal"));
  expect(screen.getByRole("alert")).toHaveTextContent(
    "This view stopped working",
  );
  expect(screen.getByText("Project tabs")).toBeVisible();
  view.rerender(page("notes"));
  expect(screen.getByLabelText("Note")).toBeVisible();
  expect(screen.getByLabelText("Note")).toHaveValue("Keep this");
  // Coming back tries the view again.
  broken = false;
  view.rerender(page("journal"));
  expect(screen.getByText("Journal entries")).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});
