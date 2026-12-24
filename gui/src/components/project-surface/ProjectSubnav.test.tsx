import { fireEvent, render, screen, within } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { DeskToolbarContext } from "../deskToolbar";
import ProjectSubnav from "./ProjectSubnav";

const labels = () =>
  screen.getAllByRole("button").map((button) => button.textContent);

it("shows every view in the section as a tab, with no menu", () => {
  const onSelect = vi.fn();
  render(<ProjectSubnav tab="memory" onSelect={onSelect} />);
  expect(screen.getByRole("navigation", { name: "Notes views" })).toBeVisible();
  expect(labels()).toEqual(["Notes", "Action items"]);
  expect(screen.getByRole("button", { name: "Notes" })).toHaveAttribute(
    "aria-current",
    "page",
  );
  fireEvent.click(screen.getByRole("button", { name: "Action items" }));
  expect(onSelect).toHaveBeenCalledWith("tasks");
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

it("groups project settings apart from the overview, as one page's tabs", () => {
  render(<ProjectSubnav tab="exchange" onSelect={vi.fn()} />);
  expect(labels()).toEqual(["General", "Commands", "Sharing"]);
  expect(
    screen.getByRole("navigation", { name: "Project settings views" }),
  ).toBeVisible();
});

it("draws views that are not destinations, as Changes does", () => {
  const show = vi.fn();
  render(
    <ProjectSubnav
      tab="version-control"
      onSelect={vi.fn()}
      views={[
        { id: "a", label: "Assistant edits", current: false, onSelect: show },
        { id: "b", label: "Your changes (3)", current: true, onSelect: show },
      ]}
    />,
  );
  expect(
    screen.getByRole("navigation", { name: "Changes views" }),
  ).toBeVisible();
  expect(
    screen.getByRole("button", { name: "Your changes (3)" }),
  ).toHaveAttribute("aria-current", "page");
  fireEvent.click(screen.getByRole("button", { name: "Assistant edits" }));
  expect(show).toHaveBeenCalledTimes(1);
});

it("sits in the desk's top bar without repeating the section's name", () => {
  const slot = document.createElement("div");
  document.body.append(slot);
  const { container, rerender } = render(
    <DeskToolbarContext.Provider value={{ slot, disabled: true }}>
      <ProjectSubnav tab="overview" onSelect={vi.fn()} />
    </DeskToolbarContext.Provider>,
  );
  expect(container).toBeEmptyDOMElement();
  // The sidebar and title bar name the section; screen readers hear it too.
  expect(slot).not.toHaveTextContent("Overview");
  expect(
    within(slot).getByRole("navigation", { name: "Overview views" }),
  ).toBeInTheDocument();
  const tabs = within(slot).getAllByRole("button");
  expect(tabs.map((tab) => tab.textContent)).toEqual([
    "Summary",
    "Checks",
    "Journal",
  ]);
  // The desk stops view changes while the project is busy.
  for (const tab of tabs) expect(tab).toBeDisabled();
  // A section with one view shows only its name.
  rerender(
    <DeskToolbarContext.Provider value={{ slot, disabled: false }}>
      <ProjectSubnav tab="files" onSelect={vi.fn()} />
    </DeskToolbarContext.Provider>,
  );
  expect(slot).toHaveTextContent(/^Files$/);
  expect(within(slot).queryByRole("navigation")).toBeNull();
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
