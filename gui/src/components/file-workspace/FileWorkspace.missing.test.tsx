// A draft whose file was moved or deleted outside Pipeline: what its tab
// offers, and that no way through loses the draft.
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import FileWorkspace from "./FileWorkspace";
// Loaded now, so the first test doesn't wait for the lazy pane.
import "./FilePane";
import type { FileAdapter } from "../../lib/fileWorkspaceClient";
import { readFileDraft, writeFileDraft } from "../../lib/sharedFileDrafts";

vi.mock("./SourceEditor", () => ({
  default: ({
    value,
    onChange,
    onSave,
    label,
  }: {
    value: string;
    onChange: (s: string) => void;
    onSave?: () => void;
    label: string;
  }) => (
    <textarea
      aria-label={label}
      value={value}
      onChange={(e) => onChange(e.target.value)}
      onKeyDown={(e) => e.key === "s" && e.metaKey && onSave?.()}
    />
  ),
}));
const dialogs = vi.hoisted(() => ({
  confirmDialog: vi.fn(),
  promptDialog: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("../DialogService", () => dialogs);
vi.mock("../../lib/fileDrop", () => ({
  onFileDrop: async () => () => undefined,
}));
vi.mock("@tauri-apps/api/core", () => ({
  convertFileSrc: (token: string) => `stream://${token}`,
  invoke: vi.fn(),
}));

const missing = (path: string) => ({
  code: "file_missing",
  message: `Missing file: ${path}`,
});
let projects = 0;
/** A project folder in memory, and the adapter that reads and writes it. */
function project() {
  const disk = new Map<string, string>();
  const id = `missing-${++projects}`;
  const adapter = {
    id,
    read: vi.fn(async (path: string) => {
      const text = disk.get(path);
      if (text === undefined) throw missing(path);
      return {
        path,
        hash: `hash of ${text}`,
        text,
        bytes: text.length,
        base64: null,
        mime: "text/plain",
        editable: true,
        truncated: false,
        externalPath: null,
        stamp: `stamp of ${text}`,
      };
    }),
    save: vi.fn(async (file: { path: string }, text: string) => {
      if (!disk.has(file.path)) throw missing(file.path);
      disk.set(file.path, text);
      return `hash of ${text}`;
    }),
    saveNew: vi.fn(async (path: string, text: string) => {
      if (disk.has(path))
        throw {
          code: "storage_conflict",
          message: `Already exists: ${path}`,
          recovery: "Refresh the Workbench record and retry your edit.",
        };
      disk.set(path, text);
      return `hash of ${text}`;
    }),
  } satisfies FileAdapter;
  const draft = (path: string) => readFileDraft(id, path)?.draft ?? null;
  return { disk, adapter, draft, id };
}
const editor = (path: string) =>
  screen.findByLabelText(`Source editor: ${path}`);
const button = (name: string) => screen.getByRole("button", { name });

/** Opens paper.tex, types a draft, and removes the file behind it. */
async function strandedDraft(p: ReturnType<typeof project>) {
  p.disk.set("paper.tex", "Saved text");
  const view = render(
    <FileWorkspace
      adapter={p.adapter}
      paths={["paper.tex"]}
      initial={{ path: "paper.tex" }}
    />,
  );
  fireEvent.change(await editor("paper.tex"), {
    target: { value: "My new paragraph" },
  });
  p.disk.delete("paper.tex");
  return view;
}
const offersOnlyWhatWorks = async () => {
  await screen.findByRole("button", { name: "Save as a new file…" });
  expect(
    screen.getByText(
      "This file was moved or deleted. Your draft is still open.",
    ),
  ).toBeVisible();
  expect(button("Discard draft…")).toBeVisible();
  for (const name of ["Save", "Compare with current file", "Reload"])
    expect(screen.queryByRole("button", { name })).toBeNull();
  fireEvent.click(button("More actions"));
  for (const name of ["Compare with current file", "Reload"])
    expect(screen.queryByRole("menuitem", { name })).toBeNull();
  fireEvent.click(button("More actions"));
};

beforeEach(() => {
  localStorage.clear();
  vi.clearAllMocks();
});

it("saves the draft at its old path once Save finds the file gone", async () => {
  const p = project();
  await strandedDraft(p);
  fireEvent.click(button("Save"));
  await offersOnlyWhatWorks();
  expect(screen.queryByRole("alert")).toBeNull();

  dialogs.promptDialog.mockResolvedValue("paper.tex");
  fireEvent.click(button("Save as a new file…"));
  await waitFor(() => expect(p.disk.get("paper.tex")).toBe("My new paragraph"));
  expect(dialogs.promptDialog).toHaveBeenCalledWith(
    expect.stringContaining("paper.tex was moved or deleted"),
    expect.objectContaining({ defaultValue: "paper.tex" }),
  );
  expect(await screen.findByText("Saved")).toBeVisible();
  expect(p.draft("paper.tex")).toBeNull();
  // An ordinary file again.
  fireEvent.change(await editor("paper.tex"), { target: { value: "More" } });
  fireEvent.click(button("Save"));
  await waitFor(() => expect(p.disk.get("paper.tex")).toBe("More"));
});

it.each(["Compare with current file", "Reload"])(
  "keeps the draft and changes what it offers when %s finds the file gone",
  async (action) => {
    const p = project();
    await strandedDraft(p);
    dialogs.confirmDialog.mockResolvedValue(true);
    fireEvent.click(button("More actions"));
    fireEvent.click(screen.getByRole("menuitem", { name: action }));
    await offersOnlyWhatWorks();
    expect(await editor("paper.tex")).toHaveValue("My new paragraph");
  },
);

it("moves the tab and what was typed meanwhile to the new name", async () => {
  const p = project();
  await strandedDraft(p);
  fireEvent.keyDown(await editor("paper.tex"), { key: "s", metaKey: true });
  await offersOnlyWhatWorks();

  dialogs.promptDialog.mockResolvedValue(" sections/Introducción 2.tex ");
  let finish = () => {};
  const create = p.adapter.saveNew.getMockImplementation()!;
  p.adapter.saveNew.mockImplementationOnce(async (path, text) => {
    await new Promise<void>((resolve) => (finish = resolve));
    return create(path, text);
  });
  // Command+S works as the button does.
  fireEvent.keyDown(await editor("paper.tex"), { key: "s", metaKey: true });
  await waitFor(() => expect(p.adapter.saveNew).toHaveBeenCalled());
  fireEvent.change(await editor("paper.tex"), {
    target: { value: "My new paragraph, and more" },
  });
  await act(async () => finish());

  const moved = await editor("sections/Introducción 2.tex");
  expect(moved).toHaveValue("My new paragraph, and more");
  expect(p.disk.get("sections/Introducción 2.tex")).toBe("My new paragraph");
  expect(screen.getAllByRole("tab")).toHaveLength(1);
  expect(
    screen.getByRole("tab", { name: "Introducción 2.tex •" }),
  ).toBeVisible();
  expect(p.draft("paper.tex")).toBeNull();
  fireEvent.click(button("Save"));
  await waitFor(() =>
    expect(p.disk.get("sections/Introducción 2.tex")).toBe(
      "My new paragraph, and more",
    ),
  );
});

it("refuses a name that is taken, or that has a draft of its own", async () => {
  const p = project();
  p.disk.set("notes.tex", "Someone’s notes");
  localStorage.setItem(
    `pipeline.files.draft.${p.id}.appendix.tex`,
    JSON.stringify({
      file: { path: "appendix.tex", hash: "h", text: "Old" },
      draft: "Another draft",
    }),
  );
  await strandedDraft(p);
  fireEvent.click(button("Save"));
  await offersOnlyWhatWorks();
  for (const [name, reason] of [
    ["notes.tex", "notes.tex already exists"],
    ["appendix.tex", "appendix.tex has an unsaved draft of its own"],
    ["../paper.tex", "Choose another name."],
    ["", "Enter a name."],
  ]) {
    dialogs.promptDialog.mockResolvedValueOnce(name);
    fireEvent.click(button("Save as a new file…"));
    expect(await screen.findByText(new RegExp(reason))).toBeVisible();
    expect(screen.queryByText(/Workbench record/)).toBeNull();
    expect(await editor("paper.tex")).toHaveValue("My new paragraph");
  }
  expect(p.disk).toEqual(new Map([["notes.tex", "Someone’s notes"]]));
  expect(p.draft("appendix.tex")).toBe("Another draft");
  // Cancelling changes nothing.
  dialogs.promptDialog.mockResolvedValueOnce(null);
  fireEvent.click(button("Save as a new file…"));
  await act(async () => {});
  expect(await editor("paper.tex")).toHaveValue("My new paragraph");
});

it("keeps the draft when the new file can’t be written", async () => {
  const p = project();
  const view = await strandedDraft(p);
  fireEvent.click(button("Save"));
  await offersOnlyWhatWorks();
  p.adapter.saveNew.mockRejectedValueOnce({
    code: "storage_failed",
    message: "The disk is full.",
  });
  dialogs.promptDialog.mockResolvedValue("paper-2.tex");
  fireEvent.click(button("Save as a new file…"));
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Couldn’t save paper-2.tex. The disk is full.",
  );
  expect(await editor("paper.tex")).toHaveValue("My new paragraph");
  // And again after the tab closes and opens, with the file still gone.
  view.unmount();
  await waitFor(() => expect(p.draft("paper.tex")).toBe("My new paragraph"));
  render(
    <FileWorkspace
      adapter={p.adapter}
      paths={["paper.tex"]}
      initial={{ path: "paper.tex" }}
    />,
  );
  expect(await editor("paper.tex")).toHaveValue("My new paragraph");
  await offersOnlyWhatWorks();
  fireEvent.click(button("Save as a new file…"));
  await waitFor(() =>
    expect(p.disk.get("paper-2.tex")).toBe("My new paragraph"),
  );
  await waitFor(() => expect(p.draft("paper.tex")).toBeNull());
});

it("goes back to the usual actions when the file has come back", async () => {
  const p = project();
  await strandedDraft(p);
  fireEvent.click(button("Save"));
  await offersOnlyWhatWorks();
  p.disk.set("paper.tex", "A coauthor’s version");
  dialogs.promptDialog.mockResolvedValue("paper.tex");
  fireEvent.click(button("Save as a new file…"));
  expect(
    await screen.findByRole("button", { name: "Compare with current file" }),
  ).toBeVisible();
  expect(p.disk.get("paper.tex")).toBe("A coauthor’s version");
  expect(await editor("paper.tex")).toHaveValue("My new paragraph");
  expect(button("Save")).toBeVisible();
});

it.each([
  ["as it was", "Saved text", "My new paragraph"],
  ["changed", "A coauthor’s version", "A coauthor’s version"],
])(
  "saves at the old name as usual when the file comes back %s during the dialog",
  async (_, back, expected) => {
    for (const noticed of [false, true]) {
      const p = project();
      const stat: NonNullable<FileAdapter["stat"]> = vi.fn(
        async (paths: string[]) =>
          paths.map((path) => ({
            path,
            kind: "file" as const,
            stamp: p.disk.has(path) ? `stamp of ${p.disk.get(path)}` : null,
            size: 1,
            modifiedMs: 1,
          })),
      );
      const adapter = noticed ? { ...p.adapter, stat } : p.adapter;
      const view = await strandedDraft({ ...p, adapter });
      fireEvent.click(button("Save"));
      await offersOnlyWhatWorks();
      dialogs.promptDialog.mockImplementationOnce(async () => {
        p.disk.set("paper.tex", back);
        if (noticed) {
          fireEvent(window, new Event("focus"));
          await waitFor(() =>
            expect(
              screen.queryByRole("button", { name: "Save as a new file…" }),
            ).toBeNull(),
          );
        }
        return "paper.tex";
      });
      fireEvent.click(button("Save as a new file…"));
      if (back === "Saved text") await screen.findByText("Saved");
      else
        await screen.findByRole("button", {
          name: "Compare with current file",
        });
      expect(screen.queryByText(/already exists/)).toBeNull();
      expect(p.disk.get("paper.tex")).toBe(expected);
      expect(await editor("paper.tex")).toHaveValue("My new paragraph");
      view.unmount();
    }
  },
);

it("notices when the file of a draft kept through a restart comes back", async () => {
  const p = project();
  localStorage.setItem(
    `pipeline.files.draft.${p.id}.paper.tex`,
    JSON.stringify({
      file: { path: "paper.tex", hash: "h", text: "Old" },
      draft: "My new paragraph",
    }),
  );
  const adapter: FileAdapter = {
    ...p.adapter,
    stat: async (paths) =>
      paths.map((path) => ({
        path,
        kind: "file",
        stamp: p.disk.has(path) ? "back" : null,
        size: 1,
        modifiedMs: 1,
      })),
  };
  render(
    <FileWorkspace
      adapter={adapter}
      paths={["paper.tex"]}
      initial={{ path: "paper.tex" }}
    />,
  );
  await offersOnlyWhatWorks();
  p.disk.set("paper.tex", "A coauthor’s version");
  fireEvent(window, new Event("focus"));
  expect(
    await screen.findByRole("button", { name: "Compare with current file" }),
  ).toBeVisible();
  expect(await editor("paper.tex")).toHaveValue("My new paragraph");
});

it("discards the draft only after asking", async () => {
  const p = project();
  await strandedDraft(p);
  fireEvent.click(button("Save"));
  await offersOnlyWhatWorks();
  dialogs.confirmDialog.mockResolvedValueOnce(false);
  fireEvent.click(button("Discard draft…"));
  await waitFor(() =>
    expect(dialogs.confirmDialog).toHaveBeenCalledWith(
      expect.stringContaining("can’t be brought back"),
      expect.anything(),
    ),
  );
  expect(await editor("paper.tex")).toHaveValue("My new paragraph");
  dialogs.confirmDialog.mockResolvedValueOnce(true);
  fireEvent.click(button("Discard draft…"));
  await waitFor(() => expect(p.draft("paper.tex")).toBeNull());
  expect(screen.getByText("This file was moved or deleted.")).toBeVisible();
  expect(p.disk.size).toBe(0);
});

it("offers to copy the draft where no new file can be made", async () => {
  const p = project();
  const { saveNew: _, ...adapter } = p.adapter;
  await strandedDraft({ ...p, adapter: adapter as typeof p.adapter });
  fireEvent.click(button("Save"));
  const writeText = vi.fn(async () => {});
  Object.defineProperty(navigator, "clipboard", {
    configurable: true,
    value: { writeText },
  });
  fireEvent.click(await screen.findByRole("button", { name: "Copy draft" }));
  await waitFor(() =>
    expect(writeText).toHaveBeenCalledWith("My new paragraph"),
  );
  expect(button("Discard draft…")).toBeVisible();
});

it("gives a draft whose tab was closed a tab again when its file goes to the Trash", async () => {
  const p = project();
  for (const name of ["open.tex", "code/a.do", "code/b.do", "code/c.do"])
    p.disk.set(name, "Saved text");
  const entry = (path: string, kind: "file" | "folder") => ({
    name: path,
    path,
    kind,
    size: 1,
    modifiedMs: 0,
    ignored: false,
    executable: false,
  });
  const adapter: FileAdapter = {
    ...p.adapter,
    list: async (directory) => ({
      directory,
      truncated: false,
      entries: directory
        ? []
        : [entry("code", "folder"), entry("open.tex", "file")],
    }),
    trash: async (path) => {
      for (const name of [...p.disk.keys()])
        if (name.startsWith(`${path}/`)) p.disk.delete(name);
    },
  };
  // One draft was typed in a tab closed since, the other before a restart.
  writeFileDraft(p.id, {
    file: { path: "code/b.do", hash: "hash of Saved text", text: "Saved text" },
    draft: "Before the restart",
  });
  render(
    <FileWorkspace
      adapter={adapter}
      paths={[]}
      initial={{ path: "code/a.do" }}
    />,
  );
  fireEvent.change(await editor("code/a.do"), {
    target: { value: "Typed just now" },
  });
  fireEvent.click(button("Close code/a.do"));
  fireEvent.click(await screen.findByRole("treeitem", { name: "open.tex" }));
  await editor("open.tex");
  expect(screen.getAllByRole("tab")).toHaveLength(1);

  dialogs.confirmDialog.mockResolvedValue(true);
  fireEvent.contextMenu(screen.getByRole("treeitem", { name: "code" }));
  fireEvent.click(screen.getByRole("menuitem", { name: /^Move to Trash/ }));
  await screen.findByRole("tab", { name: "a.do •" });
  await screen.findByRole("tab", { name: "b.do •" });
  // The file being worked on stays in front.
  expect(await editor("open.tex")).toBeVisible();
  expect(screen.getAllByRole("tab")).toHaveLength(3);
  fireEvent.click(screen.getByRole("tab", { name: "b.do •" }));
  expect(await editor("code/b.do")).toHaveValue("Before the restart");
  await offersOnlyWhatWorks();
  fireEvent.click(screen.getByRole("tab", { name: "a.do •" }));
  expect(await editor("code/a.do")).toHaveValue("Typed just now");
});
