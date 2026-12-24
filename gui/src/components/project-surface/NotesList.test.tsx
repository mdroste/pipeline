import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, expect, it, vi } from "vitest";
import NotesList, { NotesPage } from "./NotesList";
import {
  chooseOption,
  selectOptionLabels,
  selectValue,
} from "../../test/selectHelpers";
import { router } from "../../lib/router";
import { researchClient } from "../../lib/workbench/researchClient";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";
import type { ResearchNote } from "../../lib/workbench/researchTypes";
import type { SurfaceApi } from "./shared";
afterEach(cleanup);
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
const filter = () => screen.getByRole("combobox", { name: "Notes filter" });
const showNotes = (label: string) =>
  chooseOption(userEvent.setup(), filter(), label);
const options = () => selectOptionLabels(userEvent.setup(), filter());

it("searches 100 compact notes, shows exclusion and retains a new draft across filters", async () => {
  render(<NotesList {...api()} compact />);
  await showNotes("All");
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
  expect(screen.getByText("· Declined")).toBeVisible();
  await showNotes("Current");
  expect(screen.getByText("No matches.")).toBeVisible();
  expect(screen.getByLabelText("New note")).toHaveValue("Unsaved new note");
});

it("retains an edited note when search temporarily hides the row", async () => {
  render(<NotesList {...api()} compact />);
  await showNotes("All");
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

it("shows the same note again when it is asked for a second time", async () => {
  const props = { ...api(), compact: true };
  const view = render(
    <NotesList {...props} selectedNoteId="note-5" selectedNoteRequest={1} />,
  );
  expect(selectValue(filter())).toBe("all");
  await showNotes("In brief");
  expect(selectValue(filter())).toBe("brief");
  view.rerender(
    <NotesList {...props} selectedNoteId="note-5" selectedNoteRequest={2} />,
  );
  expect(selectValue(filter())).toBe("all");
});

it("uses the same filters, add button and state words in both places", async () => {
  const data = makeProjectHome();
  const note = (id: string, state: ResearchNote["state"]) => ({
    id,
    workspaceId: "ws",
    paperId: null,
    kind: "next_step" as const,
    state,
    origin: "assistant",
    pinned: false,
    revision: 1,
    createdAt: "now",
    updatedAt: "now",
    body: `Note ${id}`,
  });
  data.notes = [
    note("a", "proposed"),
    note("b", "accepted"),
    note("c", "rejected"),
    note("d", "retired"),
  ];
  const view = render(<NotesList {...api(data)} />);
  expect(await options()).toEqual([
    "Current",
    "Suggested",
    "All",
    "No longer current",
  ]);
  expect(screen.getByRole("button", { name: "Add note" })).toHaveClass(
    "ui-button",
  );
  await showNotes("All");
  for (const word of ["Suggested", "Saved", "Declined", "No longer current"])
    expect(screen.getByText(`· ${word}`)).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Decline" })).toBeInTheDocument();
  expect(document.body.textContent).not.toMatch(
    /proposed|retired|rejected|next_step|reviewed note/,
  );
  view.unmount();
  // The compact list adds the brief, and nothing else.
  render(<NotesList {...api(data)} compact />);
  expect(await options()).toEqual([
    "In brief",
    "Current",
    "Suggested",
    "All",
    "No longer current",
  ]);
});

it("sets a finished next step aside and can bring it back", async () => {
  const updateNote = vi
    .spyOn(researchClient, "updateNote")
    .mockResolvedValue({} as ResearchNote);
  const data = home();
  data.notes = [
    { ...data.notes[0], id: "step", kind: "next_step", body: "Rerun Table 4" },
    { ...data.notes[0], id: "old", state: "retired", body: "Rerun Table 3" },
  ];
  const surface = api(data);
  vi.mocked(surface.run).mockImplementation(((task: () => unknown) =>
    task()) as never);
  render(<NotesList {...surface} />);
  fireEvent.click(
    screen.getByRole("button", { name: "Mark no longer current" }),
  );
  expect(updateNote).toHaveBeenLastCalledWith(
    expect.objectContaining({ noteId: "step", state: "retired" }),
  );
  await showNotes("No longer current");
  fireEvent.click(screen.getByRole("button", { name: "Make current again" }));
  expect(updateNote).toHaveBeenLastCalledWith(
    expect.objectContaining({ noteId: "old", state: "accepted" }),
  );
  updateNote.mockRestore();
});

it("saves a new note as the researcher's own, for the given document", async () => {
  const createNote = vi.fn(async () => undefined);
  const props = api(makeProjectHome());
  (props.run as ReturnType<typeof vi.fn>).mockImplementation(
    async (operation: () => Promise<unknown>) => operation(),
  );
  const spy = vi
    .spyOn(researchClient, "createNote")
    .mockImplementation(createNote as never);
  render(<NotesList {...props} paperId="paper-1" />);
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  fireEvent.change(screen.getByLabelText("New note"), {
    target: { value: "Check the bandwidth" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Save note" }));
  await waitFor(() =>
    expect(createNote).toHaveBeenCalledWith(
      expect.objectContaining({
        workspaceId: "ws",
        paperId: "paper-1",
        body: "Check the bandwidth",
        state: "accepted",
        origin: "user",
      }),
    ),
  );
  spy.mockRestore();
});

it("focuses a note linked from elsewhere when it arrives after navigation", async () => {
  router.init({
    page: "workspace",
    projectId: "ws",
    destination: "memory",
    noteId: "n",
  });
  const empty = makeProjectHome();
  empty.notes = [];
  const view = render(<NotesPage {...api(empty)} />);
  expect(
    screen
      .getByText(/The linked note isn’t in this project’s notes/)
      .closest('[role="status"]'),
  ).not.toBeNull();
  const data = makeProjectHome();
  data.notes = [
    {
      id: "n",
      workspaceId: "ws",
      paperId: null,
      kind: "question",
      state: "accepted",
      origin: "user",
      pinned: false,
      revision: 1,
      createdAt: "now",
      updatedAt: "now",
      body: "Linked assumption",
    },
  ];
  view.rerender(<NotesPage {...api(data)} />);
  await waitFor(() =>
    expect(document.querySelector('[data-note-id="n"]')).toHaveFocus(),
  );
  expect(document.querySelector('[data-note-id="n"]')).toHaveAttribute(
    "aria-current",
    "location",
  );
  router.init({ page: "home" });
});

it("shows a note's newer text before an edit can replace it", async () => {
  const update = vi
    .spyOn(researchClient, "updateNote")
    .mockResolvedValue({} as ResearchNote);
  const data = home();
  data.notes = [{ ...data.notes[0], body: "First wording" }];
  data.noteHistory = [
    {
      noteId: "note-0",
      createdAt: "now",
      details: { previous: { ...data.notes[0], body: "Zeroth wording" } },
    },
  ] as never;
  const surface = (body: string, revision: number) => ({
    ...api({ ...data, notes: [{ ...data.notes[0], body, revision }] }),
    run: vi.fn(async (work: () => Promise<unknown>) => void (await work())),
  });
  const view = render(
    <NotesList {...(surface("First wording", 1) as never as SurfaceApi)} />,
  );
  expect(screen.getByText("Zeroth wording")).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "Edit note" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Edit note" }), {
    target: { value: "My wording" },
  });
  view.rerender(
    <NotesList {...(surface("Their wording", 2) as never as SurfaceApi)} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("Their wording");
  expect(update).not.toHaveBeenCalled();
  expect(screen.getByRole("textbox", { name: "Edit note" })).toHaveValue(
    "My wording",
  );
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() =>
    expect(update).toHaveBeenCalledWith(
      expect.objectContaining({ expectedRevision: 2, body: "My wording" }),
    ),
  );
  update.mockRestore();
});
