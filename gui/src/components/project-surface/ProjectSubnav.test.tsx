import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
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
