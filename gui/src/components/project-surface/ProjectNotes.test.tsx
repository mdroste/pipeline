import { fireEvent, render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import ProjectNotes from "./ProjectNotes";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";
import type { SurfaceApi } from "./shared";
const home = () => {
  const data = makeProjectHome();
  data.notes = Array.from({ length: 100 }, (_, i) => ({
    id: `note-${i}`,
    workspaceId: "ws",
    paperId: null,
    kind: "question" as const,
    state: i === 99 ? ("rejected" as const) : ("accepted" as const),
    origin: "user",
    pinned: false,
    revision: 1,
    createdAt: "now",
    updatedAt: "now",
    body: `Research note ${i}: question about mechanism ${i}`,
  }));
  data.settings.body.excludedNoteIds = ["note-2"];
  return data;
};
const api = (data = home()) =>
  ({
    data,
    workspaceId: "ws",
    run: vi.fn(),
    saveSettings: vi.fn(),
  }) as unknown as SurfaceApi;
it("searches 100 compact notes, shows exclusion and retains a new draft across filters", () => {
  render(<ProjectNotes {...api()} compact context />);
  fireEvent.change(screen.getByRole("combobox", { name: "Notes filter" }), {
    target: { value: "all" },
  });
  expect(screen.getAllByRole("button", { name: "Open note" })).toHaveLength(
    100,
  );
  expect(screen.queryByRole("button", { name: "Edit note" })).toBeNull();
  expect(screen.getByText("· Hidden from assistant")).toBeVisible();
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  fireEvent.change(screen.getByLabelText("New note"), {
    target: { value: "Unsaved new note" },
  });
  fireEvent.change(screen.getByRole("searchbox", { name: "Search notes" }), {
    target: { value: "mechanism 99" },
  });
  expect(screen.getAllByRole("button", { name: "Open note" })).toHaveLength(1);
  expect(screen.getByText("· Rejected")).toBeVisible();
  fireEvent.change(screen.getByRole("combobox", { name: "Notes filter" }), {
    target: { value: "current" },
  });
  expect(screen.getByText("No matching notes.")).toBeVisible();
  expect(screen.getByLabelText("New note")).toHaveValue("Unsaved new note");
});
it("retains an edited note when search temporarily hides the row", () => {
  render(<ProjectNotes {...api()} compact context />);
  fireEvent.change(screen.getByRole("combobox", { name: "Notes filter" }), {
    target: { value: "all" },
  });
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "mechanism 42" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Open note" }));
  fireEvent.click(screen.getByRole("button", { name: "Edit note" }));
  expect(
    screen.queryByRole("button", { name: "Edit note" }),
  ).not.toBeInTheDocument();
  fireEvent.change(screen.getByRole("textbox", { name: "Edit note" }), {
    target: { value: "Unsaved edit" },
  });
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "mechanism 43" },
  });
  expect(screen.queryByRole("textbox", { name: "Edit note" })).toBeNull();
  fireEvent.change(screen.getByRole("searchbox"), {
    target: { value: "mechanism 42" },
  });
  expect(screen.getByRole("textbox", { name: "Edit note" })).toHaveValue(
    "Unsaved edit",
  );
});
it("shows the same note again when it is asked for a second time", () => {
  const props = { ...api(), compact: true, context: true };
  const filter = () => screen.getByRole("combobox", { name: "Notes filter" });
  const view = render(
    <ProjectNotes {...props} selectedNoteId="note-5" selectedNoteRequest={1} />,
  );
  expect(filter()).toHaveValue("all");
  fireEvent.change(filter(), { target: { value: "brief" } });
  view.rerender(
    <ProjectNotes {...props} selectedNoteId="note-5" selectedNoteRequest={2} />,
  );
  expect(filter()).toHaveValue("all");
});
