import { fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import WorkspaceProjectNavigation from "./WorkspaceProjectNavigation";
import {
  loadWorkspacePins,
  workspaceSections,
} from "../lib/workspaceNavigation";
beforeEach(() => localStorage.clear());
it("exposes seven stable project areas and routes each to its default view", () => {
  const navigate = vi.fn();
  render(
    <WorkspaceProjectNavigation
      destination="responses"
      disabled={false}
      onNavigate={navigate}
    />,
  );
  const sections = within(
    screen.getByRole("navigation", { name: "Project sections" }),
  );
  expect(
    sections
      .getAllByRole("button")
      .map((button) => button.querySelector("span")?.textContent),
  ).toEqual([
    "Overview",
    "Documents",
    "Files",
    "Reviews",
    "Changes",
    "Notes",
    "Conversations",
  ]);
  expect(sections.getByRole("button", { name: /Reviews/ })).toHaveAttribute(
    "aria-current",
    "page",
  );
  fireEvent.click(sections.getByRole("button", { name: /Notes/ }));
  expect(navigate).toHaveBeenCalledWith("memory");
  fireEvent.click(sections.getByRole("button", { name: /Conversations/ }));
  expect(navigate).toHaveBeenCalledWith("conversations");
});
it("shows only the sections it is given and can mark none as current", () => {
  render(
    <WorkspaceProjectNavigation
      sections={workspaceSections.filter(({ id }) => id !== "conversations")}
      destination={null}
      disabled={false}
      onNavigate={vi.fn()}
    />,
  );
  const buttons = within(
    screen.getByRole("navigation", { name: "Project sections" }),
  ).getAllByRole("button");
  expect(buttons.map((button) => button.textContent)).toEqual([
    "Overview",
    "Documents",
    "Files",
    "Reviews",
    "Changes",
    "Notes",
  ]);
  for (const button of buttons)
    expect(button).not.toHaveAttribute("aria-current");
});
it("rejects corrupt destinations, duplicates, and unsupported preference versions", () => {
  localStorage.setItem(
    "pipeline.workspace.pins.one",
    JSON.stringify({
      version: 1,
      pins: ["files", "files", "__proto__", "removed", "results"],
    }),
  );
  // "results" names a retired view, so it is dropped like an unknown one.
  expect(loadWorkspacePins("one")).toEqual(["files"]);
  localStorage.setItem(
    "pipeline.workspace.pins.one",
    JSON.stringify({ version: 999, pins: ["evidence"] }),
  );
  expect(loadWorkspacePins("one")).toEqual(["files", "writing", "reviews"]);
});
