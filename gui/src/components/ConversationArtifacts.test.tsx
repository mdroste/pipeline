import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { beforeEach, expect, it, vi } from "vitest";
import type {
  ConversationSnapshot,
  TranscriptItem,
} from "../lib/workbench/sessionTypes";
import ConversationArtifacts from "./ConversationArtifacts";
import WorkspaceArtifactsPane from "./WorkspaceArtifactsPane";
import { appEvents } from "../lib/appEvents";

const mocks = vi.hoisted(() => ({
  listConversationFiles: vi.fn(),
  previewConversationFile: vi.fn(),
  statConversationFiles: vi.fn(),
  saveConversationFile: vi.fn(),
  runArtifact: vi.fn(),
  artifactRunStatus: vi.fn(),
  confirmDialog: vi.fn(),
  openConversationFile: vi.fn(),
  openConversationFileWith: vi.fn(),
  transcriptPage: vi.fn(),
}));
vi.mock("../lib/workbench/conversationClient", () => ({
  conversationClient: mocks,
}));
vi.mock("./DialogService", async (importOriginal) => ({
  ...(await importOriginal<typeof import("./DialogService")>()),
  confirmDialog: mocks.confirmDialog,
}));

function message(
  id: string,
  text: string,
  itemKind = "agentMessage",
): TranscriptItem {
  return {
    id,
    turnId: null,
    providerItemId: id,
    itemKind,
    payload: { text },
    isFinal: true,
    createdAt: "now",
    updatedAt: "now",
  };
}

const snapshot: ConversationSnapshot = {
  workspace: null,
  session: {
    id: "conversation",
    title: "Policy discussion",
    workspaceId: null,
    paperId: null,
    presetId: null,
    overrides: {},
    draft: "",
    revision: 1,
    archivedAt: null,
    createdAt: "now",
    updatedAt: "now",
  },
  sequence: 1,
  activeBinding: null,
  turns: [],
  items: [],
};

beforeEach(() => {
  vi.resetAllMocks();
  mocks.artifactRunStatus.mockResolvedValue(null);
  mocks.statConversationFiles.mockResolvedValue([]);
  localStorage.clear();
  Element.prototype.scrollIntoView = vi.fn();
  Range.prototype.getClientRects = () => [] as unknown as DOMRectList;
  Range.prototype.getBoundingClientRect = () => new DOMRect(0, 0, 10, 10);
});

it("opens a script from the private folder even when the assistant never linked it", async () => {
  mocks.listConversationFiles.mockResolvedValue({
    scopeRoot: "/private/conversation",
    listing: {
      directory: "",
      entries: [{ name: "estimate.do", path: "estimate.do", kind: "file" }],
      truncated: false,
    },
  });
  mocks.previewConversationFile.mockResolvedValue({
    path: "estimate.do",
    text: "summarize outcome",
    mime: "text/plain",
    scopeRoot: "/private/conversation",
    hash: "original",
    editable: true,
  });
  mocks.saveConversationFile.mockResolvedValue("saved");
  render(
    <ConversationArtifacts
      snapshot={snapshot}
      active={false}
      initial={null}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(await screen.findByRole("treeitem", { name: "estimate.do" }));
  await screen.findByLabelText("Source editor: estimate.do");
  fireEvent.click(screen.getByRole("button", { name: "More actions" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Language" }));
  expect(
    screen.getByRole("menuitemradio", { name: "Stata", checked: true }),
  ).toBeVisible();
  expect(mocks.previewConversationFile).toHaveBeenCalledWith(
    "conversation",
    "estimate.do",
  );
  fireEvent.click(screen.getByRole("menuitem", { name: "Open a copy with…" }));
  expect(mocks.openConversationFileWith).toHaveBeenCalledWith(
    "conversation",
    "estimate.do",
  );
  expect(mocks.openConversationFile).not.toHaveBeenCalled();
  const editor = EditorView.findFromDOM(
    screen.getByRole("textbox", { name: "Source editor: estimate.do" }),
  )!;
  expect(editor.state.readOnly).toBe(true);
  fireEvent.click(screen.getByRole("button", { name: "Edit" }));
  expect(editor.state.readOnly).toBe(false);
  act(() => {
    editor.dispatch({ changes: { from: 0, to: 9, insert: "describe" } });
  });
  expect(screen.getByRole("button", { name: "Run" })).toBeDisabled();
  fireEvent.click(screen.getByRole("button", { name: "Save" }));
  expect(await screen.findByText("Saved")).toBeVisible();
  expect(mocks.saveConversationFile).toHaveBeenCalledWith({
    sessionId: "conversation",
    path: "estimate.do",
    scopeRoot: "/private/conversation",
    expectedHash: "original",
    content: "describe outcome",
  });
  fireEvent.click(screen.getByRole("button", { name: "Done editing" }));
  expect(editor.state.readOnly).toBe(true);
  const completed = {
    id: "run-1",
    state: "completed",
    stdout: "Stata batch output",
    stderr: "",
    exitStatus: 0,
    truncated: false,
  };
  mocks.confirmDialog.mockResolvedValue(true);
  mocks.runArtifact.mockResolvedValue({
    ...completed,
    state: "running",
    stdout: "",
  });
  mocks.artifactRunStatus.mockResolvedValue(completed);
  fireEvent.click(screen.getByRole("button", { name: "Run" }));
  expect(await screen.findByText("Stata batch output")).toBeVisible();
  expect(mocks.runArtifact).toHaveBeenCalledWith(
    {
      sessionId: "conversation",
      scopeRoot: "/private/conversation",
      path: "estimate.do",
    },
    "saved",
  );
});

it("finds assistant-linked files in the working copy and pages through earlier messages", async () => {
  const root = "/project/.pipeline-tasks/task";
  const before = { id: "recent", createdAt: "now" };
  mocks.listConversationFiles.mockResolvedValue({
    scopeRoot: root,
    listing: null,
  });
  mocks.transcriptPage
    .mockResolvedValueOnce({
      items: [message("earlier", "[Old script](older.py)")],
      nextCursor: { id: "earlier", createdAt: "then" },
    })
    .mockResolvedValueOnce({
      items: [message("oldest", "[Oldest script](oldest.py)")],
      nextCursor: null,
    });
  mocks.previewConversationFile.mockResolvedValue({
    path: "results.md",
    text: "# Results",
    mime: "text/plain",
    editable: false,
  });
  render(
    <ConversationArtifacts
      snapshot={{
        ...snapshot,
        olderCursor: before,
        items: [
          message(
            "recent",
            `[Report][r]\n\n[r]: ${root}/results.md\n\n[Other](/elsewhere/outside.md)`,
          ),
          message("prompt", "[Input](input.txt)", "userMessage"),
        ],
      }}
      active={false}
      initial={null}
      onClose={vi.fn()}
    />,
  );
  const tree = await screen.findByRole("tree", { name: "Files" });
  fireEvent.click(
    await within(tree).findByRole("treeitem", { name: "results.md" }),
  );
  expect(await screen.findByRole("heading", { name: "Results" })).toBeVisible();
  expect(within(tree).getAllByRole("treeitem")).toHaveLength(1);
  fireEvent.click(
    screen.getByRole("button", { name: "Find files in earlier messages" }),
  );
  expect(
    await within(tree).findByRole("treeitem", { name: "older.py" }),
  ).toBeVisible();
  expect(mocks.transcriptPage).toHaveBeenCalledWith("conversation", before);
  expect(
    await within(tree).findByRole("treeitem", { name: "oldest.py" }),
  ).toBeVisible();
  expect(mocks.transcriptPage).toHaveBeenCalledTimes(2);
  // Nothing is left to search.
  expect(
    screen.queryByRole("button", { name: "Find files in earlier messages" }),
  ).toBeNull();
});

it("stops an earlier-file search and ignores the in-flight page", async () => {
  mocks.listConversationFiles.mockResolvedValue({
    scopeRoot: "/project",
    listing: null,
  });
  let resolve!: (value: unknown) => void;
  mocks.transcriptPage.mockReturnValue(
    new Promise((done) => {
      resolve = done;
    }),
  );
  render(
    <ConversationArtifacts
      snapshot={{
        ...snapshot,
        olderCursor: { id: "before", createdAt: "then" },
      }}
      active={false}
      initial={null}
      onClose={vi.fn()}
    />,
  );
  fireEvent.click(
    await screen.findByRole("button", {
      name: "Find files in earlier messages",
    }),
  );
  fireEvent.click(screen.getByRole("button", { name: "Stop searching" }));
  await act(async () =>
    resolve({
      items: [message("old", "[File](ignored.py)")],
      nextCursor: { id: "older", createdAt: "then" },
    }),
  );
  expect(screen.queryByRole("treeitem", { name: "ignored.py" })).toBeNull();
  expect(mocks.transcriptPage).toHaveBeenCalledTimes(1);
  expect(
    screen.getByRole("button", { name: "Find files in earlier messages" }),
  ).toBeEnabled();
});

it("preserves the opened file when moving from conversation files to project files", async () => {
  const onClose = vi.fn();
  const emit = vi.spyOn(appEvents, "emit");
  mocks.listConversationFiles.mockResolvedValue({
    scopeRoot: "/project",
    listing: null,
  });
  mocks.previewConversationFile.mockResolvedValue({
    path: "results.md",
    text: "# Results",
    mime: "text/plain",
    editable: false,
  });
  render(
    <WorkspaceArtifactsPane id="files" deskWidth={null} onCollapse={vi.fn()}>
      <ConversationArtifacts
        snapshot={{
          ...snapshot,
          session: { ...snapshot.session, workspaceId: "project" },
          workspace: {
            id: "project",
            root: "/project",
          } as ConversationSnapshot["workspace"],
          items: [message("link", "[Results](results.md)")],
        }}
        active={false}
        initial={null}
        onClose={onClose}
      />
    </WorkspaceArtifactsPane>,
  );
  fireEvent.click(await screen.findByRole("treeitem", { name: "results.md" }));
  await screen.findByRole("heading", { name: "Results" });
  expect(screen.queryByText("Working folder")).toBeNull();
  fireEvent.click(screen.getByRole("button", { name: "Open project files" }));
  await waitFor(() =>
    expect(emit).toHaveBeenCalledWith("open-file", {
      workspaceId: "project",
      location: expect.objectContaining({ path: "results.md" }),
    }),
  );
  expect(
    JSON.parse(sessionStorage.getItem("pipeline.openFile.project")!),
  ).toMatchObject({ path: "results.md" });
  expect(onClose).toHaveBeenCalledOnce();
  emit.mockRestore();
});

it("clears a failed file-list load once a later load succeeds", async () => {
  mocks.listConversationFiles
    .mockRejectedValueOnce(new Error("The working folder is unavailable."))
    .mockResolvedValue({
      scopeRoot: "/private/conversation",
      listing: {
        directory: "",
        entries: [{ name: "estimate.do", path: "estimate.do", kind: "file" }],
        truncated: false,
      },
    });
  const view = render(
    <ConversationArtifacts
      snapshot={snapshot}
      active
      initial={null}
      onClose={vi.fn()}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "The working folder is unavailable.",
  );
  // The turn ends, and the panel reloads its files.
  view.rerender(
    <ConversationArtifacts
      snapshot={snapshot}
      active={false}
      initial={null}
      onClose={vi.fn()}
    />,
  );
  expect(
    await screen.findByRole("treeitem", { name: "estimate.do" }),
  ).toBeVisible();
  expect(screen.queryByRole("alert")).toBeNull();
});

it("shows the new version of an open file once the assistant rewrites it", async () => {
  let version = 1;
  const text = () => `color = "version ${version}"`;
  mocks.listConversationFiles.mockImplementation(async () => ({
    scopeRoot: "/private/conversation",
    listing: {
      directory: "",
      stamp: `folder-${version}`,
      entries: ["plot.py", ...(version > 1 ? ["table.csv"] : [])].map(
        (name) => ({ name, path: name, kind: "file" }),
      ),
      truncated: false,
    },
  }));
  mocks.previewConversationFile.mockImplementation(
    async (_session: string, path: string) => ({
      path,
      text: text(),
      mime: "text/plain",
      scopeRoot: "/private/conversation",
      hash: `hash-${version}`,
      stamp: `file-${version}`,
      editable: true,
    }),
  );
  mocks.statConversationFiles.mockImplementation(
    async (_session: string, paths: string[]) =>
      paths.map((path) => ({
        path,
        kind: path ? "file" : "folder",
        stamp: path ? `file-${version}` : `folder-${version}`,
        size: 1,
        modifiedMs: version,
        unavailable: null,
      })),
  );
  render(
    <ConversationArtifacts
      snapshot={snapshot}
      active={false}
      initial={{ path: "plot.py" }}
      onClose={vi.fn()}
    />,
  );
  const shown = () =>
    EditorView.findFromDOM(
      screen.getByRole("textbox", { name: "Source editor: plot.py" }),
    )!.state.doc.toString();
  await waitFor(() => expect(shown()).toBe('color = "version 1"'));
  version = 2;
  fireEvent.focus(window);
  await waitFor(() => expect(shown()).toBe('color = "version 2"'));
});
