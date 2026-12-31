// The manuscript editor when its file was moved or deleted outside Pipeline.
// Its draft can become a new file or be discarded, and nothing else loses it.
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import Manuscript from "./Manuscript";
import type { ProjectHome } from "../../lib/projectClient";
import {
  projectFileScope,
  readFileDraft,
  writeFileDraft,
} from "../../lib/sharedFileDrafts";

const mocks = vi.hoisted(() => ({
  records: vi.fn(async () => []),
  editor: vi.fn(),
  mutate: vi.fn(),
  confirmDialog: vi.fn(),
  promptDialog: vi.fn(),
}));
vi.mock("../../lib/studioClient", async (original) => ({
  ...(await original<typeof import("../../lib/studioClient")>()),
  studioClient: mocks,
}));
vi.mock("../../lib/workbench/executionClient", () => ({
  executionClient: {
    listExecutionProfiles: async () => [],
    detectToolchains: async () => ({ tools: [] }),
  },
}));
vi.mock("../../lib/projectClient", async (original) => ({
  ...(await original<typeof import("../../lib/projectClient")>()),
  projectClient: { mutate: async () => ({}) },
}));
vi.mock("../DialogService", () => ({
  confirmDialog: mocks.confirmDialog,
  promptDialog: mocks.promptDialog,
  notify: vi.fn(),
}));
vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), save: vi.fn() }));
vi.mock("../file-workspace/PdfReader", () => ({ default: () => null }));
vi.mock("../file-workspace/SourceEditor", async () => {
  const { forwardRef } = await import("react");
  return {
    default: forwardRef(function SourceEditor(
      props: {
        label: string;
        value: string;
        onChange?: (value: string) => void;
        onSave?: () => void;
      },
      _ref,
    ) {
      return (
        <textarea
          aria-label={props.label}
          value={props.value}
          onChange={(event) => props.onChange?.(event.target.value)}
          onKeyDown={(event) =>
            event.key === "s" && event.metaKey && props.onSave?.()
          }
        />
      );
    }),
  };
});

const data = {
  settings: { body: {} },
  papers: [],
  changes: [],
  tasks: [],
  applications: [],
  anchors: [],
  executions: [],
  inventory: {
    body: {
      files: [
        { path: "main.tex", hash: "1" },
        { path: "notes.tex", hash: "2" },
      ],
    },
  },
} as unknown as ProjectHome;
let disk: Map<string, string>;
const scope = projectFileScope("ws", "");
const draft = (path: string) => readFileDraft(scope, path)?.draft ?? null;
const status = () => screen.getByRole("status");
const source = () => screen.findByLabelText("Manuscript source editor");
const button = (name: string) => screen.getByRole("button", { name });
const manuscript = () =>
  render(
    <Manuscript
      workspaceId="ws"
      data={data}
      onRefresh={vi.fn()}
      onDocument={vi.fn()}
      active
    />,
  );
const text = (base64: string) =>
  new TextDecoder().decode(
    Uint8Array.from(atob(base64), (c) => c.charCodeAt(0)),
  );

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
  disk = new Map([
    ["main.tex", "Saved text"],
    ["notes.tex", "Notes"],
  ]);
  mocks.editor.mockImplementation(async (_ws, path, checkpointId) => {
    const content = disk.get(path);
    if (content === undefined)
      throw { code: "file_missing", message: `Missing file: ${path}` };
    return { path, content, hash: `hash of ${content}`, checkpointId };
  });
  mocks.mutate.mockImplementation(async (_ws, action) => {
    if (action.action === "saveText") {
      if (!disk.has(action.path))
        throw {
          code: "file_missing",
          message: `Missing file: ${action.path}`,
        };
      disk.set(action.path, action.content);
      return { hash: `hash of ${action.content}` };
    }
    if (disk.has(action.path))
      throw {
        code: "storage_conflict",
        message: `Already exists: ${action.path}`,
        recovery: "Refresh the Workbench record and retry your edit.",
      };
    const content = text(action.base64);
    disk.set(action.path, content);
    return { hash: `hash of ${content}` };
  });
});

/** Types a draft of main.tex, and removes the file behind it. */
async function strandedDraft() {
  const view = manuscript();
  const editor = await source();
  await waitFor(() => expect(editor).toHaveValue("Saved text"));
  fireEvent.change(editor, { target: { value: "Résumé of my draft" } });
  disk.delete("main.tex");
  return view;
}
async function offersOnlyWhatWorks() {
  await screen.findByRole("button", { name: "Save as a new file…" });
  expect(status()).toHaveTextContent(
    "This file was moved or deleted. Your draft is still open.",
  );
  expect(button("Discard draft…")).toBeVisible();
  expect(screen.getByRole("button", { name: /build$/i })).toBeDisabled();
  fireEvent.click(button("More manuscript actions"));
  for (const name of ["Reload file", "Compare with current file"])
    expect(screen.queryByRole("menuitem", { name })).toBeNull();
  fireEvent.click(button("More manuscript actions"));
}

it("notices a missing file on return and saves the draft at its old path", async () => {
  await strandedDraft();
  fireEvent(window, new Event("focus"));
  await offersOnlyWhatWorks();
  mocks.promptDialog.mockResolvedValue("main.tex");
  // Command+S does what the button does.
  fireEvent.keyDown(await source(), { key: "s", metaKey: true });
  await waitFor(() => expect(disk.get("main.tex")).toBe("Résumé of my draft"));
  await waitFor(() => expect(status()).toHaveTextContent("Saved as main.tex."));
  expect(draft("main.tex")).toBeNull();
  fireEvent.change(await source(), { target: { value: "More" } });
  fireEvent.click(await screen.findByRole("button", { name: /^Save working/ }));
  await waitFor(() => expect(disk.get("main.tex")).toBe("More"));
});

it("turns a save that finds no file into a new file under another name", async () => {
  await strandedDraft();
  fireEvent.click(button("Save working copy"));
  await offersOnlyWhatWorks();
  expect(screen.queryByRole("alert")).toBeNull();
  for (const [name, reason] of [
    ["notes.tex", "notes.tex already exists"],
    ["a//b.tex", "Enter a name."],
  ]) {
    mocks.promptDialog.mockResolvedValueOnce(name);
    fireEvent.click(button("Save as a new file…"));
    await waitFor(() =>
      expect(screen.getByRole("alert")).toHaveTextContent(reason),
    );
    expect(await source()).toHaveValue("Résumé of my draft");
  }
  expect(disk.get("notes.tex")).toBe("Notes");

  mocks.promptDialog.mockResolvedValueOnce("drafts/main 2.tex");
  fireEvent.click(button("Save as a new file…"));
  await waitFor(() =>
    expect(disk.get("drafts/main 2.tex")).toBe("Résumé of my draft"),
  );
  expect(await source()).toHaveValue("Résumé of my draft");
  await waitFor(() => expect(draft("main.tex")).toBeNull());
  fireEvent.change(await source(), { target: { value: "More" } });
  fireEvent.click(await screen.findByRole("button", { name: /^Save working/ }));
  await waitFor(() => expect(disk.get("drafts/main 2.tex")).toBe("More"));
});

it("keeps the draft when the new file can’t be written, and through a restart", async () => {
  const view = await strandedDraft();
  fireEvent.click(button("Save working copy"));
  await offersOnlyWhatWorks();
  mocks.mutate.mockRejectedValueOnce({ message: "The disk is full." });
  mocks.promptDialog.mockResolvedValueOnce("other.tex");
  fireEvent.click(button("Save as a new file…"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t save other.tex. The disk is full.",
  );
  expect(await source()).toHaveValue("Résumé of my draft");
  view.unmount();
  await waitFor(() => expect(draft("main.tex")).toBe("Résumé of my draft"));

  manuscript();
  expect(await source()).toHaveValue("Résumé of my draft");
  await offersOnlyWhatWorks();
  // Another file, then back to the draft, though the file itself is gone.
  fireEvent.click(screen.getByRole("combobox", { name: "File" }));
  fireEvent.click(screen.getByRole("option", { name: "notes.tex" }));
  await waitFor(async () => expect(await source()).toHaveValue("Notes"));
  fireEvent.click(screen.getByRole("combobox", { name: "File" }));
  fireEvent.click(screen.getByRole("option", { name: "main.tex" }));
  await waitFor(async () =>
    expect(await source()).toHaveValue("Résumé of my draft"),
  );
});

it("saves at the old name as usual when the file comes back during the dialog", async () => {
  for (const back of ["Saved text", "A coauthor’s version"]) {
    disk.set("main.tex", "Saved text");
    const view = await strandedDraft();
    fireEvent.click(button("Save working copy"));
    await offersOnlyWhatWorks();
    mocks.promptDialog.mockImplementationOnce(async () => {
      disk.set("main.tex", back);
      return "main.tex";
    });
    fireEvent.click(button("Save as a new file…"));
    if (back === "Saved text")
      await waitFor(() =>
        expect(disk.get("main.tex")).toBe("Résumé of my draft"),
      );
    else {
      await screen.findByRole("button", { name: "Compare with current file" });
      expect(disk.get("main.tex")).toBe(back);
      expect(await source()).toHaveValue("Résumé of my draft");
    }
    expect(screen.queryByRole("alert")).toBeNull();
    view.unmount();
    localStorage.clear();
  }
});

it("discards the draft only after asking, with no file to go back to", async () => {
  await strandedDraft();
  fireEvent.click(button("Save working copy"));
  await offersOnlyWhatWorks();
  mocks.confirmDialog.mockResolvedValueOnce(false);
  fireEvent.click(button("Discard draft…"));
  await waitFor(() =>
    expect(mocks.confirmDialog).toHaveBeenCalledWith(
      expect.stringContaining("can’t be brought back"),
      expect.anything(),
    ),
  );
  expect(await source()).toHaveValue("Résumé of my draft");
  mocks.confirmDialog.mockResolvedValueOnce(true);
  fireEvent.click(button("Discard draft…"));
  expect(await screen.findByText("No manuscript file open.")).toBeVisible();
  expect(status()).toHaveTextContent("Draft discarded");
  expect(draft("main.tex")).toBeNull();
});

it("goes back to the usual actions when Files or a coauthor restores the file", async () => {
  await strandedDraft();
  fireEvent(window, new Event("focus"));
  await offersOnlyWhatWorks();
  disk.set("main.tex", "A coauthor’s version");
  fireEvent(window, new Event("focus"));
  expect(
    await screen.findByRole("button", { name: "Compare with current file" }),
  ).toBeVisible();
  expect(await source()).toHaveValue("Résumé of my draft");

  // Files saved the draft as a new file at the same path.
  disk.delete("main.tex");
  fireEvent(window, new Event("focus"));
  await offersOnlyWhatWorks();
  writeFileDraft(
    scope,
    {
      file: { path: "main.tex", hash: "new", text: "Résumé of my draft" },
      draft: "Résumé of my draft",
    },
    {},
  );
  await waitFor(() =>
    expect(screen.queryByRole("button", { name: /^Save/ })).toBeNull(),
  );
  fireEvent.change(await source(), { target: { value: "More" } });
  expect(
    await screen.findByRole("button", { name: /^Save working/ }),
  ).toBeVisible();
});
