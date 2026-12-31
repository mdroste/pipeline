import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import ProjectEdits from "./ProjectEdits";
import type { SurfaceApi } from "./shared";
import type { ProjectHome } from "../../lib/projectClient";
import { makeProjectHome } from "../../test/projectSurfaceFixtures";

vi.mock("../../lib/fileDiffClient", async () => {
  const { fileHunks } = await import("../../lib/fileDiff");
  return {
    startFileDiff: (before: string, after: string) => ({
      result: Promise.resolve(fileHunks(before, after)),
      cancel: vi.fn(),
    }),
  };
});

const mocks = vi.hoisted(() => ({
  preview: vi.fn(),
  mutate: vi.fn(),
  confirm: vi.fn(),
}));
vi.mock("../DialogService", async (original) => ({
  ...(await original<typeof import("../DialogService")>()),
  confirmDialog: mocks.confirm,
}));
vi.mock("../../lib/projectClient", async (original) => ({
  ...(await original<typeof import("../../lib/projectClient")>()),
  projectClient: { preview: mocks.preview, mutate: mocks.mutate },
}));

const texts: Record<string, string> = {
  before: "intro\nold line\noutro\n",
  after: "intro\nnew line\noutro\n",
  revised: "intro\nnewer line\noutro\n",
  two: "alpha\nmiddle\nomega\n",
  twoEdited: "ALPHA\nmiddle\nOMEGA\n",
  firstAccepted: "ALPHA\nmiddle\nomega\n",
};
const entry = (hash: string) => ({
  path: "paper.tex",
  hash,
  size: 20,
  status: "current",
  executable: false,
});
function home(
  proposed = "after",
  { base = "before", revision = 1, state = "review" } = {},
): ProjectHome {
  return {
    ...makeProjectHome(),
    changes: [
      {
        id: "edit",
        workspaceId: "workspace",
        kind: "checkpoint",
        revision,
        updatedAt: "now",
        body: {
          taskId: "task",
          backend: "copy",
          rootIdentity: "root",
          taskRoot: "/copy",
          taskRootIdentity: "copy",
          base: { "paper.tex": entry(base) },
          proposed: { "paper.tex": entry(proposed) },
          state,
          instruction: "Tighten the introduction",
          git: null,
          limitations: [],
          checkedExecutionIds: [],
          capturedAt: "now",
        },
      },
    ],
  };
}

beforeEach(() => {
  mocks.preview
    .mockReset()
    .mockImplementation(async (_workspace: string, hash: string) => ({
      text: texts[hash],
      imageUrl: null,
      hash,
      size: 20,
    }));
});

it("keeps the open diff and its hunk choices when the project refreshes", async () => {
  let finish!: () => void;
  const revisedReady = new Promise<void>((resolve) => {
    finish = resolve;
  });
  mocks.preview.mockImplementation(async (_workspace: string, hash: string) => {
    if (hash === "revised") await revisedReady;
    return { text: texts[hash], imageUrl: null, hash, size: 20 };
  });
  const api = {
    workspaceId: "workspace",
    workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
    act: vi.fn(),
    reportError: vi.fn(),
    setTab: vi.fn(),
    taskId: "",
    setTaskId: vi.fn(),
  } as unknown as SurfaceApi;
  const view = render(
    <ProjectEdits {...api} data={home()} onConversation={vi.fn()} />,
  );
  fireEvent.click(screen.getByRole("button", { name: "paper.tex" }));
  const hunk = await screen.findByRole("checkbox", {
    name: /Accept change at line/,
  });
  expect(hunk).not.toBeChecked();
  fireEvent.click(hunk);
  expect(hunk).toBeChecked();
  view.rerender(
    <ProjectEdits {...api} data={home()} onConversation={vi.fn()} />,
  );
  await act(async () => undefined);
  expect(mocks.preview).toHaveBeenCalledTimes(2);
  expect(screen.queryByText("Loading changes…")).toBeNull();
  expect(
    screen.getByRole("checkbox", { name: /Accept change at line/ }),
  ).toBeChecked();

  // A new proposal reloads the preview without blanking the current diff.
  view.rerender(
    <ProjectEdits {...api} data={home("revised")} onConversation={vi.fn()} />,
  );
  expect(mocks.preview).toHaveBeenCalledTimes(4);
  expect(screen.queryByText("Loading changes…")).toBeNull();
  expect(screen.getByText(/new line/)).toBeInTheDocument();
  await act(async () => finish());
  expect(await screen.findByText(/newer line/)).toBeInTheDocument();
  expect(
    screen.getByRole("checkbox", { name: /Accept change at line/ }),
  ).not.toBeChecked();
});

describe("accepting selected changes", () => {
  const twoHunks = () => home("twoEdited", { base: "two" });
  const surface = (data: ProjectHome, refresh: () => void = vi.fn()) =>
    ({
      workspaceId: "workspace",
      workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      act: refresh,
      run: async (operation: () => Promise<unknown>) => {
        await operation();
      },
      reportError: vi.fn(),
      setTab: vi.fn(),
      taskId: "",
      setTaskId: vi.fn(),
      data,
      onConversation: vi.fn(),
    }) as unknown as SurfaceApi & {
      onConversation: () => Promise<void>;
    };
  const hunks = () =>
    screen.queryAllByRole("checkbox", { name: /Accept change at line/ });
  beforeEach(() => {
    mocks.mutate.mockReset();
    mocks.mutate.mockResolvedValue({ id: "apply", revision: 1, body: {} });
  });

  const twoFiles = (revision = 1) => {
    const data = home("after", { revision });
    const edit = data.changes[0].body;
    edit.base["tables.tex"] = { ...entry("two"), path: "tables.tex" };
    edit.proposed["tables.tex"] = { ...entry("twoEdited"), path: "tables.tex" };
    return data;
  };

  it("retries the inspected snapshot after a failed read without changing the checked files", async () => {
    const api = surface(twoFiles());
    render(<ProjectEdits {...api} />);
    await screen.findByText("1 change");
    fireEvent.click(screen.getByLabelText("Accept paper.tex"));
    mocks.preview.mockRejectedValueOnce(new Error("Snapshot unavailable"));
    fireEvent.click(screen.getByRole("button", { name: "tables.tex" }));
    const retry = await screen.findByRole("button", { name: "Retry" });
    expect(api.reportError).toHaveBeenCalled();
    expect(screen.queryByText("Loading changes…")).toBeNull();
    fireEvent.click(retry);
    expect(
      await screen.findByRole("heading", { name: "tables.tex" }),
    ).toBeVisible();
    expect(screen.getByLabelText("Accept paper.tex")).toBeChecked();
    expect(screen.getByLabelText("Accept tables.tex")).not.toBeChecked();
  });

  it("leads with pending work and opens the newly created copy after starting from the setup form", async () => {
    const data = home();
    data.changes.unshift({
      ...home("after", { state: "accepted" }).changes[0],
      id: "done",
    });
    const api = surface(data);
    api.taskId = "task";
    const view = render(<ProjectEdits {...api} />);
    expect(screen.getByRole("combobox", { name: "Edit" })).toHaveAttribute(
      "data-value",
      "edit",
    );
    fireEvent.click(screen.getByRole("button", { name: "Start an edit" }));
    fireEvent.click(screen.getByRole("button", { name: "Select shown files" }));
    const created = {
      ...home("after", { state: "isolated" }).changes[0],
      id: "new",
    };
    mocks.mutate.mockResolvedValueOnce(created);
    fireEvent.click(screen.getByRole("button", { name: "Start" }));
    await waitFor(() =>
      expect(
        screen.queryByRole("heading", { name: "Start an edit" }),
      ).toBeNull(),
    );
    view.rerender(
      <ProjectEdits
        {...api}
        data={{ ...data, changes: [created, ...data.changes] }}
      />,
    );
    expect(screen.getByRole("combobox", { name: "Edit" })).toHaveAttribute(
      "data-value",
      "new",
    );
    expect(
      screen.getByRole("button", { name: "Open conversation" }),
    ).toBeVisible();
  });

  it("opens a diff without checking a file, and accepts just the checked file when inspecting another", async () => {
    const data = twoFiles();
    data.changes[0].body.limitations = ["The working copy omits local data."];
    const api = surface(data);
    api.workspace = {
      ...api.workspace!,
      id: "appendix",
      parentId: "workspace",
      root: "/research/appendix",
    };
    api.workspaceId = "appendix";
    data.changes[0].workspaceId = "appendix";
    render(<ProjectEdits {...api} />);
    expect(
      await screen.findByRole("heading", { name: "paper.tex" }),
    ).toBeVisible();
    expect(
      screen.getByText("The working copy omits local data."),
    ).toBeVisible();
    expect(screen.queryByRole("button", { name: "Start an edit" })).toBeNull();
    expect(
      screen.queryByRole("button", { name: /Accept \d+ files?/ }),
    ).toBeNull();
    const paper = screen.getByRole("checkbox", { name: "Accept paper.tex" });
    expect(paper).not.toBeChecked();
    fireEvent.click(paper);
    expect(
      screen.getByLabelText("Select all files to accept"),
    ).toBePartiallyChecked();
    const other = screen.getByRole("button", { name: "tables.tex" });
    fireEvent.click(other);
    expect(
      await screen.findByRole("heading", { name: "tables.tex" }),
    ).toBeVisible();
    expect(other).toHaveAttribute("aria-current", "true");
    expect(paper).toBeChecked();
    expect(screen.getByLabelText("Accept tables.tex")).not.toBeChecked();
    await screen.findByText("2 changes");
    expect(hunks()[0]).not.toBeChecked();
    expect(hunks()[1]).not.toBeChecked();
    expect(
      screen.queryByRole("button", { name: /selected change/ }),
    ).toBeNull();
    fireEvent.click(hunks()[0]);
    expect(
      screen.getByRole("button", { name: "Accept 1 selected change" }),
    ).toBeEnabled();
    expect(paper).toBeChecked();
    expect(screen.getByLabelText("Accept tables.tex")).not.toBeChecked();
    fireEvent.click(hunks()[0]);
    expect(
      screen.queryByRole("button", { name: /selected change/ }),
    ).toBeNull();
    const accept = screen.getByRole("button", { name: "Accept 1 file" });
    expect(accept).toHaveAccessibleDescription("To /research/appendix");
    fireEvent.click(accept);
    expect(mocks.mutate).toHaveBeenCalledWith("appendix", {
      action: "apply",
      checkpointId: "edit",
      paths: ["paper.tex"],
      expectedRevision: 1,
    });
  });

  it("preserves the inspected file but clears inclusion on recapture", async () => {
    const view = render(<ProjectEdits {...surface(twoFiles())} />);
    fireEvent.click(screen.getByRole("button", { name: "tables.tex" }));
    const all = screen.getByLabelText("Select all files to accept");
    fireEvent.click(all);
    expect(
      screen.getByRole("button", { name: "Accept 2 files" }),
    ).toBeVisible();
    fireEvent.click(all);
    expect(screen.queryByRole("button", { name: "Accept 2 files" })).toBeNull();
    fireEvent.click(screen.getByLabelText("Accept paper.tex"));
    view.rerender(<ProjectEdits {...surface(twoFiles(2))} />);
    expect(
      await screen.findByRole("heading", { name: "tables.tex" }),
    ).toBeVisible();
    expect(screen.getByLabelText("Accept paper.tex")).not.toBeChecked();
    expect(screen.queryByRole("button", { name: "Accept 1 file" })).toBeNull();
  });

  it.each(["platform", "detached", "missing", "different folder"])(
    "keeps inspection available without offering writes to an unavailable destination (%s)",
    async (reason) => {
      const api = surface(home());
      if (reason === "platform") api.data.fileAcceptance = false;
      if (reason === "detached") api.workspace = null;
      if (reason === "missing") api.workspace!.missingRootAt = "yesterday";
      if (reason === "different folder")
        api.workspace!.rootIdentity = "another";
      render(<ProjectEdits {...api} />);
      expect(await screen.findByText("1 change")).toBeVisible();
      expect(screen.queryByRole("checkbox", { name: /Accept/ })).toBeNull();
      expect(screen.queryByRole("button", { name: /^Accept / })).toBeNull();
      fireEvent.contextMenu(screen.getByRole("button", { name: "paper.tex" }));
      expect(screen.getByText("Show changes")).toBeVisible();
      expect(screen.queryByText("Select to accept")).toBeNull();
    },
  );

  it("records them on the edit, shrinks the diff, and confirms beside the button", async () => {
    const refresh = vi.fn(async () => undefined);
    const view = render(<ProjectEdits {...surface(twoHunks(), refresh)} />);
    const refreshed = (data: ProjectHome) =>
      view.rerender(<ProjectEdits {...surface(data, refresh)} />);
    fireEvent.click(screen.getByRole("button", { name: "paper.tex" }));
    await screen.findByText("2 changes");

    expect(hunks()[1]).not.toBeChecked();
    fireEvent.click(hunks()[0]);
    fireEvent.click(
      screen.getByRole("button", { name: "Accept 1 selected change" }),
    );

    await waitFor(() =>
      expect(mocks.mutate).toHaveBeenCalledWith("workspace", {
        action: "acceptChanges",
        checkpointId: "edit",
        path: "paper.tex",
        content: texts.firstAccepted,
        expectedRevision: 1,
      }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent(
      "Accepted 1 change.",
    );
    // A quick check, not a full re-hash of the project folder.
    expect(refresh).toHaveBeenCalledWith({ action: "checkForChanges" });
    expect(refresh).not.toHaveBeenCalledWith({ action: "refresh" });

    // The refreshed edit has a new base, so only the other change is left, and
    // the next acceptance names the new revision.
    refreshed(home("twoEdited", { base: "firstAccepted", revision: 2 }));
    await screen.findByText("1 change");
    expect(screen.getByRole("status")).toHaveTextContent("Accepted 1 change.");
    await waitFor(() => expect(hunks()).toHaveLength(1));
    expect(hunks()[0]).not.toBeChecked();
    fireEvent.click(hunks()[0]);
    fireEvent.click(
      await screen.findByRole("button", { name: "Accept 1 selected change" }),
    );
    await waitFor(() =>
      expect(mocks.mutate).toHaveBeenLastCalledWith(
        "workspace",
        expect.objectContaining({
          content: texts.twoEdited,
          expectedRevision: 2,
        }),
      ),
    );

    // Nothing differs now, so the file leaves the list and its diff closes.
    refreshed(
      home("twoEdited", {
        base: "twoEdited",
        revision: 3,
        state: "accepted",
      }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent(
      "No changes remain in paper.tex.",
    );
    expect(screen.getByText("No files changed.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "paper.tex" })).toBeNull();
  });

  it("shows the reason in words when the file changed outside Pipeline", async () => {
    mocks.mutate.mockRejectedValue({
      code: "conflict",
      message: "External change detected in paper.tex; no changes applied",
    });
    const refresh = vi.fn();
    render(<ProjectEdits {...surface(twoHunks(), refresh)} />);
    fireEvent.click(screen.getByRole("button", { name: "paper.tex" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Select all changes" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Accept 2 selected changes" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "External change detected in paper.tex; no changes applied",
    );
    expect(screen.queryByText(/object Object/)).toBeNull();
    expect(screen.queryByRole("status")).toBeNull();
    expect(refresh).not.toHaveBeenCalled();
  });

  it("discards an edit only after the researcher confirms", async () => {
    const api = surface(twoHunks());
    render(<ProjectEdits {...api} />);
    mocks.confirm.mockResolvedValueOnce(false);
    fireEvent.click(screen.getByRole("button", { name: "Edit actions" }));
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Discard this edit…" }),
    );
    await waitFor(() => expect(mocks.confirm).toHaveBeenCalledOnce());
    await act(async () => {});
    expect(mocks.confirm.mock.calls[0][0]).toContain("stays on your computer");
    expect(api.act).not.toHaveBeenCalled();

    mocks.confirm.mockResolvedValueOnce(true);
    fireEvent.click(screen.getByRole("button", { name: "Edit actions" }));
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Discard this edit…" }),
    );
    await waitFor(() =>
      expect(api.act).toHaveBeenCalledWith({
        action: "reject",
        checkpointId: "edit",
      }),
    );
  });

  it.each([
    ["Recover the edit’s copy…", "recoverCopy", "review"],
    ["Delete the edit’s copy…", "discardCopy", "rejected"],
    ["Delete the edit’s copy…", "discardCopy", "partially_accepted"],
  ])(
    "confirms %s and binds it to the displayed edit revision",
    async (label, action, state) => {
      const api = surface(home("after", { state, revision: 3 }));
      render(<ProjectEdits {...api} />);
      mocks.confirm.mockResolvedValueOnce(false);
      fireEvent.click(screen.getByRole("button", { name: "Edit actions" }));
      fireEvent.click(screen.getByRole("menuitem", { name: label }));
      await waitFor(() => expect(mocks.confirm).toHaveBeenCalled());
      expect(api.act).not.toHaveBeenCalled();
      mocks.confirm.mockResolvedValueOnce(true);
      fireEvent.click(screen.getByRole("button", { name: "Edit actions" }));
      fireEvent.click(screen.getByRole("menuitem", { name: label }));
      await waitFor(() =>
        expect(api.act).toHaveBeenCalledWith({
          action,
          checkpointId: "edit",
          expectedRevision: 3,
        }),
      );
    },
  );

  it("does not offer removal of an unreviewed private copy", () => {
    render(<ProjectEdits {...surface(home())} />);
    expect(
      screen.queryByRole("button", { name: "Delete the edit’s copy…" }),
    ).toBeNull();
  });

  it("offers no change selection once the edit is no longer under review", async () => {
    render(
      <ProjectEdits
        {...surface(
          home("twoEdited", { base: "two", state: "partially_accepted" }),
        )}
      />,
    );
    fireEvent.click(screen.getByRole("button", { name: "paper.tex" }));
    await screen.findByText("2 changes");
    expect(hunks()).toHaveLength(0);
    expect(
      screen.queryByRole("button", { name: /selected change/ }),
    ).toBeNull();
  });

  it("selects exactly 200 shown files separately from all 250 matches", () => {
    const data = {
      ...home(),
      changes: [],
      inventory: {
        body: {
          files: Array.from({ length: 250 }, (_, i) => ({
            ...entry("hash"),
            path: `file-${i}.txt`,
          })),
        },
      },
    } as unknown as ProjectHome;
    const api = {
      ...surface(data),
      workspace: { root: "/project" },
      taskId: "task",
      run: vi.fn(),
    } as unknown as SurfaceApi;
    render(<ProjectEdits {...api} onConversation={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Select shown files" }));
    expect(screen.getByText("200 selected")).toBeVisible();
    expect(screen.getByRole("button", { name: "Start" })).toBeEnabled();
    fireEvent.click(
      screen.getByRole("button", { name: "Select all 250 matches" }),
    );
    expect(screen.getByText("250 selected")).toBeVisible();
    fireEvent.change(screen.getByLabelText("Filter files"), {
      target: { value: "file-249" },
    });
    expect(screen.getByText("250 selected")).toBeVisible();
    fireEvent.click(screen.getByRole("button", { name: "Select shown files" }));
    expect(screen.getByText("1 selected")).toBeVisible();
  });
  it("opens an existing proposal before the creation form", () => {
    render(<ProjectEdits {...surface(home())} />);
    expect(screen.getByRole("button", { name: "paper.tex" })).toBeVisible();
    expect(screen.queryByRole("heading", { name: "Start an edit" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Start an edit" }));
    expect(
      screen.getByRole("button", { name: "Close new edit" }),
    ).toHaveAttribute("aria-expanded", "true");
  });
});

it("puts interrupted-copy recovery before the proposal and creation controls", () => {
  const data = home();
  data.applications = [
    {
      id: "interrupted",
      workspaceId: "workspace",
      kind: "application",
      revision: 1,
      updatedAt: "now",
      body: {
        state: "recovery_required",
        checkpointId: "edit",
        rootIdentity: "root",
        direction: "accept_changes",
        checksValid: false,
        files: [],
        error: "Copy interrupted",
      },
    },
  ];
  const action = vi.fn();
  render(
    <ProjectEdits
      {...({
        data,
        workspaceId: "workspace",
        act: action,
        run: vi.fn(),
        taskId: "task",
        reportError: vi.fn(),
        onConversation: vi.fn(),
        workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      } as unknown as Parameters<typeof ProjectEdits>[0])}
    />,
  );
  const recovery = screen.getByRole("heading", {
    name: "Recover interrupted changes",
  });
  expect(
    screen.queryByRole("checkbox", { name: "Accept paper.tex" }),
  ).toBeNull();
  const start = screen.getByRole("button", { name: "Start an edit" });
  expect(
    recovery.compareDocumentPosition(start) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  const edit = screen.getByRole("combobox", { name: "Edit" });
  expect(
    recovery.compareDocumentPosition(edit) & Node.DOCUMENT_POSITION_FOLLOWING,
  ).toBeTruthy();
  fireEvent.click(
    screen.getByRole("button", { name: "Restore original files" }),
  );
  expect(action).toHaveBeenCalledWith({
    action: "recover",
    applicationId: "interrupted",
  });
});

it("selects the same edit again when it is opened a second time", () => {
  const data = home();
  data.changes = [
    data.changes[0],
    {
      ...data.changes[0],
      id: "other",
      body: { ...data.changes[0].body, instruction: "Shorten the abstract" },
    },
  ];
  const props = {
    data,
    workspaceId: "workspace",
    workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
    act: vi.fn(),
    run: vi.fn(),
    reportError: vi.fn(),
    setTab: vi.fn(),
    taskId: "",
    setTaskId: vi.fn(),
    onConversation: vi.fn(),
  } as unknown as Parameters<typeof ProjectEdits>[0];
  const edit = () => screen.getByRole("combobox", { name: "Edit" });
  const view = render(
    <ProjectEdits
      {...props}
      selectedCheckpointId="edit"
      selectedCheckpointRequest={1}
    />,
  );
  expect(edit()).toHaveAttribute("data-value", "edit");
  fireEvent.click(edit());
  fireEvent.click(screen.getByRole("option", { name: /Shorten the abstract/ }));
  expect(edit()).toHaveAttribute("data-value", "other");
  view.rerender(
    <ProjectEdits
      {...props}
      selectedCheckpointId="edit"
      selectedCheckpointRequest={2}
    />,
  );
  expect(edit()).toHaveAttribute("data-value", "edit");
});

describe("bringing an edit up to date after the folder changed", () => {
  const refusal = {
    code: "storage_conflict",
    message: "External change detected in paper.tex; no changes applied",
  };
  const surface = (data: ProjectHome) =>
    ({
      workspaceId: "workspace",
      workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      act: vi.fn(),
      // Like the surface's own `run`, which shows an error rather than rejecting.
      run: vi.fn(async (operation: () => Promise<unknown>) => {
        await operation().catch(() => undefined);
      }),
      reportError: vi.fn(),
      setTab: vi.fn(),
      taskId: "",
      setTaskId: vi.fn(),
      data,
      onConversation: vi.fn(),
    }) as unknown as SurfaceApi & { onConversation: () => Promise<void> };
  const offer = () =>
    screen.queryByRole("button", { name: "Bring this edit up to date" });
  beforeEach(() => {
    mocks.mutate.mockReset();
  });

  it("is offered where changes were refused, and shows overlaps without changing anything", async () => {
    mocks.mutate.mockRejectedValueOnce(refusal).mockResolvedValueOnce({
      ...home().changes[0],
      conflicts: [
        {
          path: "paper.tex",
          conflicts: [{ folder: "Introduction\n", edit: "INTRO\n" }],
        },
      ],
    });
    const api = surface(home());
    render(<ProjectEdits {...api} />);
    fireEvent.click(screen.getByRole("button", { name: "paper.tex" }));
    expect(offer()).toBeNull();
    fireEvent.click(
      await screen.findByRole("checkbox", { name: /Accept change at line/ }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Accept 1 selected change" }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Bring this edit up to date" }),
    );

    await waitFor(() =>
      expect(mocks.mutate).toHaveBeenLastCalledWith("workspace", {
        action: "bringUpToDate",
        checkpointId: "edit",
        expectedRevision: 1,
      }),
    );
    const overlaps = await screen.findByRole("region", {
      name: "Overlapping changes",
    });
    expect(overlaps).toHaveTextContent(
      "One change in this edit overlaps changes in your folder, so nothing was changed.",
    );
    expect(overlaps).toHaveTextContent("paper.tex · overlap 1 of 1");
    expect(overlaps).toHaveTextContent("In your folderIntroduction");
    expect(overlaps).toHaveTextContent("In this editINTRO");
    expect(api.act).not.toHaveBeenCalled();
  });

  it("turns a clean merge into a new proposal to review before accepting", async () => {
    const merged = home("revised", { base: "after", revision: 2 });
    mocks.mutate
      .mockRejectedValueOnce(refusal)
      .mockResolvedValueOnce({ ...merged.changes[0], conflicts: [] });
    const view = render(<ProjectEdits {...surface(home())} />);
    fireEvent.click(screen.getByRole("checkbox", { name: "Accept paper.tex" }));
    fireEvent.click(screen.getByRole("button", { name: "Accept 1 file" }));
    await waitFor(() =>
      expect(mocks.mutate).toHaveBeenCalledWith("workspace", {
        action: "apply",
        checkpointId: "edit",
        paths: ["paper.tex"],
        expectedRevision: 1,
      }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "Bring this edit up to date" }),
    );
    await waitFor(() => expect(mocks.mutate).toHaveBeenCalledTimes(2));

    // The surface reloads after the merge: the edit's new revision replaces
    // the offer with what to do next.
    view.rerender(<ProjectEdits {...surface(merged)} />);
    expect(await screen.findByRole("status")).toHaveTextContent(
      "This edit now includes the changes in your folder.",
    );
    expect(offer()).toBeNull();
  });
});

it("says in plain words what happened to each accepted file", () => {
  const data = home();
  const file = (path: string, state: string) => ({
    path,
    before: null,
    after: null,
    beforeExecutable: false,
    afterExecutable: false,
    claim: "",
    state,
  });
  data.applications = [
    {
      id: "accepted",
      workspaceId: "workspace",
      kind: "application",
      revision: 1,
      updatedAt: "now",
      body: {
        state: "applied",
        checkpointId: "edit",
        rootIdentity: "root",
        direction: "accept",
        checksValid: true,
        files: [file("paper.tex", "applied"), file("notes.md", "pending")],
        error: null,
      },
    },
  ];
  render(
    <ProjectEdits
      {...({
        data,
        workspaceId: "workspace",
        act: vi.fn(),
        run: vi.fn(),
        taskId: "task",
        reportError: vi.fn(),
        onConversation: vi.fn(),
        workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      } as unknown as Parameters<typeof ProjectEdits>[0])}
    />,
  );
  expect(
    screen.getByText("paper.tex: Copied to your folder"),
  ).toBeInTheDocument();
  expect(screen.getByText("notes.md: Not copied")).toBeInTheDocument();
  expect(screen.queryByText(/: applied$/)).toBeNull();
});

it("shows what an accepted edit changed, and which files its copy lacks", async () => {
  mocks.preview.mockImplementation(
    async (_workspace: string, hash: string) => ({
      text: texts[hash],
      imageUrl: null,
      hash,
      size: 20,
    }),
  );
  // Accepting moves the edit's base to what was accepted.
  const data = home("twoEdited", { base: "twoEdited", state: "accepted" });
  data.changes[0].body.leftOut = [
    { path: "data", reason: "link" },
    // Recorded by a newer Pipeline, which had another reason.
    { path: "scan.pdf", reason: "later" as "link" },
  ];
  data.changes[0].body.newerInFolder = ["refs.bib"];
  const accepted = (id: string, before: string, after: string) => ({
    id,
    workspaceId: "workspace",
    kind: "application",
    revision: 1,
    updatedAt: "now",
    body: {
      state: "applied",
      checkpointId: "edit",
      rootIdentity: "root",
      direction: "accept_files",
      checksValid: true,
      files: [
        {
          path: "paper.tex",
          before,
          after,
          beforeExecutable: false,
          afterExecutable: false,
          claim: "",
          state: "applied",
        },
      ],
      error: null,
    },
  });
  // Newest first, as the project lists them.
  data.applications = [
    accepted("second", "firstAccepted", "twoEdited"),
    accepted("first", "two", "firstAccepted"),
  ];
  render(
    <ProjectEdits
      {...({
        data,
        workspaceId: "workspace",
        act: vi.fn(),
        run: vi.fn(),
        taskId: "task",
        reportError: vi.fn(),
        onConversation: vi.fn(),
        workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      } as unknown as Parameters<typeof ProjectEdits>[0])}
    />,
  );
  expect(screen.getByText("1 changed file")).toBeInTheDocument();
  expect(
    screen.getByText("Not in this copy: data (a link), scan.pdf."),
  ).toBeVisible();
  expect(
    screen.getByText("Also changed in your folder since: refs.bib."),
  ).toBeInTheDocument();
  fireEvent.click(screen.getByRole("button", { name: "paper.tex" }));
  expect(await screen.findByText("2 changes")).toBeInTheDocument();
  expect(screen.getAllByText(/^Accepted · 1 file$/)).toHaveLength(2);
});

it("keeps the researcher’s own saves apart from accepted edits, with their Undo", async () => {
  const data = home();
  const saved = (
    id: string,
    origin: "researcher" | "assistant" | "unknown",
  ) => ({
    id,
    workspaceId: "workspace",
    kind: "application",
    revision: 1,
    updatedAt: "2026-12-01T09:00:00",
    body: {
      origin,
      state: "applied",
      checkpointId: id,
      rootIdentity: "root",
      direction: "accept",
      checksValid: false,
      files: [
        {
          path: `${id}.tex`,
          before: null,
          after: null,
          beforeExecutable: false,
          afterExecutable: false,
          claim: "",
          state: "applied",
        },
      ],
      error: null,
    },
  });
  data.applications = [
    saved("mine", "researcher"),
    saved("earlier", "unknown"),
    saved("proposal", "assistant"),
  ];
  const act = vi.fn();
  render(
    <ProjectEdits
      {...({
        data,
        workspaceId: "workspace",
        act,
        run: vi.fn(),
        taskId: "task",
        reportError: vi.fn(),
        onConversation: vi.fn(),
        workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      } as unknown as Parameters<typeof ProjectEdits>[0])}
    />,
  );
  const accepted = screen
    .getByRole("heading", { name: "Accepted edits" })
    .closest("section")!;
  expect(accepted).toHaveTextContent("proposal.tex");
  expect(accepted).not.toHaveTextContent("mine.tex");
  const own = screen.getByText("Your saves").closest("details")!;
  expect(own).toHaveTextContent("earlier.texSaved by you or an assistant");
  expect(own).not.toHaveTextContent("proposal.tex");
  fireEvent.click(
    screen.getByRole("button", { name: "Undo the save of mine.tex" }),
  );
  expect(act).toHaveBeenCalledWith({ action: "undo", applicationId: "mine" });
});

it("requires a folder preview and confirmation before offering Undo on a restored edit", () => {
  const data = home();
  data.applications = [
    {
      id: "restored",
      workspaceId: "workspace",
      kind: "application",
      revision: 3,
      updatedAt: "now",
      body: {
        state: "applied",
        checkpointId: "edit",
        rootIdentity: "original",
        revalidateIn: { path: "/cloned project", identity: "new" },
        direction: "accept_changes",
        checksValid: false,
        files: [
          {
            path: "draft.tex",
            before: "old",
            after: "new",
            beforeExecutable: false,
            afterExecutable: false,
            claim: "file",
            state: "applied",
          },
        ],
        error: null,
      },
    },
  ];
  const action = vi.fn();
  render(
    <ProjectEdits
      {...({
        data,
        workspaceId: "workspace",
        act: action,
        run: vi.fn(),
        taskId: "task",
        reportError: vi.fn(),
        onConversation: vi.fn(),
        workspace: { id: "workspace", root: "/project", rootIdentity: "root" },
      } as unknown as Parameters<typeof ProjectEdits>[0])}
    />,
  );
  expect(screen.queryByRole("button", { name: "Undo" })).toBeNull();
  fireEvent.click(screen.getByText("Verify the new folder"));
  expect(screen.getByText(/cloned project/)).toBeVisible();
  expect(screen.getByText(/Would return to the earlier version/)).toBeVisible();
  fireEvent.click(
    screen.getByRole("button", { name: "Confirm and verify folder" }),
  );
  expect(action).toHaveBeenCalledWith({
    action: "revalidateApplication",
    applicationId: "restored",
    expectedRevision: 3,
    expectedRoot: "/cloned project",
    expectedIdentity: "new",
  });
});
