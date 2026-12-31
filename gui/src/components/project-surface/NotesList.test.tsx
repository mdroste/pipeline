import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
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
import { projectClient } from "../../lib/projectClient";
import {
  defaultProjectEnvironment,
  ProjectEnvironment,
} from "../../lib/projectEnvironment";
import { unsavedText } from "../../lib/unsavedText";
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
  await showNotes("In context");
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
  // The compact list adds the notes in the project context, and nothing else.
  render(<NotesList {...api(data)} compact />);
  expect(await options()).toEqual([
    "In context",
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
    screen.getByRole("button", { name: /Note actions for Rerun Table 4/ }),
  );
  fireEvent.click(
    screen.getByRole("menuitem", { name: "Mark no longer current" }),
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

it("uses the same commands for a saved note from its button, keyboard and right-click", async () => {
  const user = userEvent.setup();
  const data = home();
  data.notes = [
    { ...data.notes[0], body: "Check the assumptions", state: "proposed" },
    { ...data.notes[2], body: "Keep estimates private", pinned: true },
  ];
  const surface = api(data);
  render(<NotesList {...surface} />);
  expect(screen.getByRole("heading", { name: "Saved" })).toBeVisible();
  expect(
    screen.getByRole("heading", { name: "Suggestions · 1" }),
  ).toBeVisible();
  expect(screen.getByText("· Hidden from assistant")).toBeVisible();
  expect(screen.getByText("· In project context")).toBeVisible();
  expect(screen.getByRole("button", { name: "Accept" })).toBeVisible();
  expect(screen.getByRole("button", { name: "Decline" })).toBeVisible();
  expect(screen.queryByRole("checkbox")).toBeNull();
  const trigger = screen.getByRole("button", {
    name: "Note actions for Keep estimates private",
  });
  const commands = () =>
    within(screen.getByRole("menu", { name: "Note actions" }))
      .getAllByRole("menuitem")
      .map((item) => item.textContent);
  await user.click(trigger);
  const expected = commands();
  expect(expected).toEqual([
    "Edit note",
    "Mark no longer current",
    "Copy note text",
    "Remove from project context",
    "Show to the assistant",
  ]);
  await user.keyboard("{Escape}");
  expect(trigger).toHaveFocus();
  await user.keyboard("{Shift>}{F10}{/Shift}");
  expect(commands()).toEqual(expected);
  await user.keyboard("{Escape}");
  fireEvent.contextMenu(screen.getByText("Keep estimates private"));
  expect(commands()).toEqual(expected);
  await user.click(screen.getByRole("menuitem", { name: "Edit note" }));
  const field = screen.getByRole("textbox", { name: "Edit note" });
  await user.type(field, " until Friday");
  await showNotes("Suggested");
  expect(field).not.toBeVisible();
  const search = screen.getByRole("searchbox");
  await user.type(search, "nonexistent");
  await user.click(screen.getByRole("button", { name: "Clear filters" }));
  expect(search).toHaveFocus();
  expect(field).toBeVisible();
  expect(field).toHaveValue("Keep estimates private until Friday");
  expect(surface.saveSettings).not.toHaveBeenCalled();
});

it("saves a new note as the researcher’s own, for the given document", async () => {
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

it("keeps a hidden note hidden when adding it to the project context", async () => {
  const user = userEvent.setup();
  const data = home();
  data.notes = [data.notes[2]];
  data.settings.body.briefNoteIds = [];
  const surface = api(data);
  vi.mocked(surface.run).mockImplementation(async (work) => {
    await work();
  });
  const save = vi.spyOn(projectClient, "mutate").mockResolvedValue({} as never);
  try {
    render(<NotesList {...surface} />);
    await user.click(screen.getByRole("button", { name: /Note actions for/ }));
    await user.click(
      screen.getByRole("menuitem", { name: "Add to project context" }),
    );
    expect(save).toHaveBeenCalledWith(
      "ws",
      expect.objectContaining({
        action: "saveHome",
        settings: expect.objectContaining({
          excludedNoteIds: ["note-2"],
          briefNoteIds: ["note-2"],
        }),
      }),
    );
    expect(surface.saveSettings).not.toHaveBeenCalled();
  } finally {
    save.mockRestore();
  }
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

it("shows a note’s newer text before an edit can replace it", async () => {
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

it("reports an edited note and a new one as unsaved until each is saved or cancelled", async () => {
  const updateNote = vi
    .spyOn(researchClient, "updateNote")
    .mockResolvedValue({} as ResearchNote);
  const data = home();
  data.notes = [data.notes[0]];
  const surface = api(data);
  vi.mocked(surface.run).mockImplementation(((task: () => unknown) =>
    task()) as never);
  render(<NotesList {...surface} />);
  const edit = (value: string) =>
    fireEvent.change(screen.getByRole("textbox", { name: "Edit note" }), {
      target: { value },
    });
  fireEvent.click(screen.getByRole("button", { name: "Edit note" }));
  expect(unsavedText()).toEqual([]);
  edit("Not kept");
  expect(unsavedText()).toEqual(["note"]);
  fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
  expect(unsavedText()).toEqual([]);

  fireEvent.click(screen.getByRole("button", { name: "Edit note" }));
  edit("Clearer wording");
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  fireEvent.change(screen.getByRole("textbox", { name: "New note" }), {
    target: { value: "Ask about the sample" },
  });
  expect(unsavedText()).toEqual(["note", "new note"]);
  fireEvent.click(screen.getByRole("button", { name: "Save changes" }));
  await waitFor(() => expect(unsavedText()).toEqual(["new note"]));
  updateNote.mockRestore();
});

it("leaves the sample project's notes out of unsaved text", () => {
  render(
    <ProjectEnvironment.Provider
      value={{ ...defaultProjectEnvironment, embeddedDialogs: true }}
    >
      <NotesList {...api()} />
    </ProjectEnvironment.Provider>,
  );
  fireEvent.click(screen.getByRole("button", { name: "Add note" }));
  fireEvent.change(screen.getByRole("textbox", { name: "New note" }), {
    target: { value: "Trying it out" },
  });
  expect(unsavedText()).toEqual([]);
});
