import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { open } from "@tauri-apps/plugin-dialog";
import WorkspaceAttachmentsPanel from "./WorkspaceAttachmentsPanel";
import { appEvents } from "../lib/appEvents";
import type { ConversationSnapshot } from "../lib/workbench/sessionTypes";

const mocks = vi.hoisted(() => ({
  listPapers: vi.fn(),
  effectiveHarness: vi.fn(),
  importPaper: vi.fn(),
}));
vi.mock("../lib/workbench/harnessClient", () => ({ harnessClient: mocks }));
vi.mock("../lib/workbench/researchClient", () => ({ researchClient: mocks }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));

const snapshot = {
  session: { id: "conversation", workspaceId: "project", paperId: null },
  activeBinding: null,
} as unknown as ConversationSnapshot;
const paper = (title: string, status: string) => ({
  paper: { id: title, title },
  revision: {
    id: `rev-${title}`,
    contentHash: `hash-${title}`,
    extraction: { status },
  },
});
const added: unknown[] = [];
let stop: () => void;
beforeEach(() => {
  vi.clearAllMocks();
  added.length = 0;
  stop = appEvents.on("context-add", (detail) => added.push(detail));
  mocks.effectiveHarness.mockResolvedValue({
    enabledModules: ["paper_context"],
  });
  mocks.listPapers.mockResolvedValue([
    paper("Draft v8", "complete"),
    paper("Scanned appendix", "failed"),
  ]);
});
afterEach(() => stop());

it("lists project documents and attaches an exact version as a source", async () => {
  const close = vi.fn();
  render(
    <WorkspaceAttachmentsPanel
      mode="documents"
      snapshot={snapshot}
      onSnapshot={vi.fn()}
      onBusy={vi.fn()}
      onClose={close}
      onAddFiles={vi.fn()}
    />,
  );
  expect(
    screen.getByRole("status", { name: "Loading documents" }),
  ).toBeInTheDocument();
  await screen.findByText("Draft v8");
  expect(
    screen.queryByRole("button", { name: "Choose files…" }),
  ).not.toBeInTheDocument();
  const [readable, unreadable] = screen.getAllByRole("button", {
    name: /^Add Draft v8$|^Add Scanned appendix$/,
  });
  // A document whose text could not be read cannot be attached.
  expect(unreadable).toBeDisabled();
  fireEvent.click(readable);
  expect(added).toEqual([
    {
      workspaceId: "project",
      objects: [
        { kind: "paper", id: "rev-Draft v8", revision: "hash-Draft v8" },
      ],
    },
  ]);
  expect(close).toHaveBeenCalledOnce();
});

it("imports without first loading the whole document list", async () => {
  render(
    <WorkspaceAttachmentsPanel
      mode="import"
      snapshot={snapshot}
      onSnapshot={vi.fn()}
      onBusy={vi.fn()}
      onClose={vi.fn()}
      onAddFiles={vi.fn()}
    />,
  );
  expect(
    await screen.findByRole("button", { name: "Choose files…" }),
  ).toBeEnabled();
  expect(mocks.listPapers).not.toHaveBeenCalled();
});

it("retains dropped files after choosing a project and retries only failed imports", async () => {
  const consumed = vi.fn();
  mocks.importPaper.mockImplementation(async ({ path }: { path: string }) => {
    if (path === "/scan.pdf") throw new Error("File is busy");
    return paper("Draft", "complete");
  });
  render(
    <WorkspaceAttachmentsPanel
      mode="import"
      snapshot={snapshot}
      onSnapshot={vi.fn()}
      onBusy={vi.fn()}
      onClose={vi.fn()}
      onAddFiles={vi.fn()}
      pendingFiles={["/draft.pdf", "/scan.pdf"]}
      onPendingFilesConsumed={consumed}
    />,
  );
  expect(await screen.findByText(/File is busy/)).toBeVisible();
  expect(consumed).toHaveBeenCalledOnce();
  expect(mocks.importPaper).toHaveBeenCalledTimes(2);
  mocks.importPaper.mockResolvedValue(paper("Scan", "complete"));
  fireEvent.click(screen.getByRole("button", { name: "Retry failed files" }));
  await screen.findByText("Scan");
  expect(mocks.importPaper).toHaveBeenCalledTimes(3);
  expect(mocks.importPaper).toHaveBeenLastCalledWith(
    expect.objectContaining({ workspaceId: "project", path: "/scan.pdf" }),
  );
  await waitFor(() =>
    expect(
      screen.queryByRole("button", { name: "Retry failed files" }),
    ).not.toBeInTheDocument(),
  );
});

it("imports dropped files once an import that was already running finishes", async () => {
  let loadHarness!: (value: unknown) => void;
  mocks.effectiveHarness.mockReturnValue(
    new Promise((resolve) => (loadHarness = resolve)),
  );
  let choose!: (value: null) => void;
  vi.mocked(open).mockReturnValue(new Promise((resolve) => (choose = resolve)));
  mocks.importPaper.mockResolvedValue(paper("Draft", "complete"));
  const consumed = vi.fn();
  render(
    <WorkspaceAttachmentsPanel
      mode="import"
      snapshot={snapshot}
      onSnapshot={vi.fn()}
      onBusy={vi.fn()}
      onClose={vi.fn()}
      onAddFiles={vi.fn()}
      pendingFiles={["/draft.pdf"]}
      onPendingFilesConsumed={consumed}
    />,
  );
  // The file picker is open (busy) when the harness arrives.
  fireEvent.click(screen.getByRole("button", { name: "Choose files…" }));
  await act(async () => loadHarness({ enabledModules: ["paper_context"] }));
  expect(mocks.importPaper).not.toHaveBeenCalled();
  await act(async () => choose(null));
  await waitFor(() => expect(consumed).toHaveBeenCalledOnce());
  expect(mocks.importPaper).toHaveBeenCalledOnce();
  expect(mocks.importPaper).toHaveBeenCalledWith(
    expect.objectContaining({ workspaceId: "project", path: "/draft.pdf" }),
  );
});
