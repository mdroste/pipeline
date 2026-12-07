import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { DeskToolbarContext } from "../deskToolbar";
import ProjectSubnav from "./ProjectSubnav";

const labels = () =>
  screen.getAllByRole("button").map((button) => button.textContent);

it("shows every view in the section as a tab, with no menu", () => {
  const onSelect = vi.fn();
  render(<ProjectSubnav tab="edits" onSelect={onSelect} />);
  expect(labels()).toEqual(["Review edits", "Version control"]);
  expect(screen.getByRole("button", { name: "Review edits" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  fireEvent.click(screen.getByRole("button", { name: "Version control" }));
  expect(onSelect).toHaveBeenCalledWith("version-control");
});

it("lists Responses among the review views and keeps the open view's tab", () => {
  const { rerender } = render(
    <ProjectSubnav tab="reviews" onSelect={vi.fn()} />,
  );
  expect(labels()).toEqual([
    "Reviews & findings",
    "Responses",
    "Send for review",
  ]);
  rerender(<ProjectSubnav tab="responses" onSelect={vi.fn()} />);
  expect(screen.getByRole("button", { name: "Responses" })).toHaveAttribute(
    "aria-current",
    "page",
  );
});

it("groups project setup pages apart from the overview", () => {
  render(<ProjectSubnav tab="exchange" onSelect={vi.fn()} />);
  expect(labels()).toEqual([
    "Project settings",
    "Command settings",
    "Share project",
  ]);
});

it("sits in the desk's top bar when the desk offers a place", () => {
  const slot = document.createElement("div");
  document.body.append(slot);
  const { container, rerender } = render(
    <DeskToolbarContext.Provider value={{ slot, disabled: true }}>
      <ProjectSubnav tab="overview" onSelect={vi.fn()} />
    </DeskToolbarContext.Provider>,
  );
  expect(container).toBeEmptyDOMElement();
  const tabs = within(slot).getAllByRole("button");
  expect(tabs.map((tab) => tab.textContent)).toEqual([
    "Overview",
    "Checks",
    "Journal",
  ]);
  // The desk stops view changes while the project is busy.
  for (const tab of tabs) expect(tab).toBeDisabled();
  // A hidden project pane takes its tabs back.
  rerender(
    <DeskToolbarContext.Provider value={{ slot: null, disabled: false }}>
      <ProjectSubnav tab="overview" onSelect={vi.fn()} />
    </DeskToolbarContext.Provider>,
  );
  expect(slot).toBeEmptyDOMElement();
  expect(within(container).getAllByRole("button")).toHaveLength(3);
  slot.remove();
});
