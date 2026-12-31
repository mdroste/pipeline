import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { projectClient } from "../../lib/projectClient";
import FileBrowser from "./FileBrowser";
import type {
  FileAdapter,
  FileListEntry,
  FileSearchResult,
} from "../../lib/fileWorkspaceClient";
import { writeFileDraft } from "../../lib/sharedFileDrafts";

const dialogs = vi.hoisted(() => ({
  confirmDialog: vi.fn(),
  promptDialog: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("../DialogService", () => dialogs);
vi.mock("../../lib/fileDrop", () => ({
  onFileDrop: async () => () => undefined,
}));

const entry = (
  path: string,
  kind: FileListEntry["kind"] = "file",
  ignored = false,
): FileListEntry => ({
  name: path.split("/").pop()!,
  path,
  kind,
  size: 10,
  modifiedMs: 0,
  ignored,
  executable: false,
});
function adapter(overrides: Partial<FileAdapter> = {}): FileAdapter {
  const tree: Record<string, FileListEntry[]> = {
    "": [
      entry("code", "folder"),
      entry("target", "folder", true),
      entry("escape", "link"),
      entry("a.txt"),
    ],
    code: [entry("code/run.do")],
  };
  return {
    id: "test",
    read: vi.fn(),
    list: vi.fn(async (directory) => ({
      directory,
      entries: tree[directory] ?? [],
      truncated: false,
    })),
    createFile: vi.fn(async () => undefined),
    createFolder: vi.fn(async () => undefined),
    move: vi.fn(async () => undefined),
    trash: vi.fn(async () => undefined),
    ...overrides,
  };
}
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
});
afterEach(() => vi.useRealTimers());
const stamped = (paths: string[]) =>
  paths.map((path) => ({
    path,
    kind: "folder" as const,
    stamp: "stamp",
    size: 0,
    modifiedMs: 0,
  }));
const intervals = (count: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(count * 2100);
  });
it("retries a failed first root listing from Refresh", async () => {
  const files = adapter();
  vi.mocked(files.list!).mockRejectedValueOnce(new Error("Offline"));
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  expect(await screen.findByText(/Couldn’t list this folder/)).toBeVisible();
  fireEvent.contextMenu(screen.getByRole("region", { name: "Project folder" }));
  await userEvent.click(screen.getByRole("menuitem", { name: "Refresh" }));
  expect(await screen.findByRole("treeitem", { name: "a.txt" })).toBeVisible();
  expect(screen.queryByText(/Couldn’t list this folder/)).toBeNull();
});
it("recovers an initial root failure on its next poll", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const files = adapter({ stat: async (paths) => stamped(paths) });
  vi.mocked(files.list!).mockRejectedValueOnce(new Error("Offline"));
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  await screen.findByText(/Couldn’t list this folder/);
  await intervals(1);
  expect(screen.getByRole("treeitem", { name: "a.txt" })).toBeVisible();
  expect(screen.queryByText(/Couldn’t list this folder/)).toBeNull();
});
it("releases a removed folder’s listing until its files return", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  localStorage.setItem("pipeline.files.tree.test", JSON.stringify(["code"]));
  let missing = false;
  const files = adapter({
    stat: async (paths) =>
      stamped(paths).map((row) => ({
        ...row,
        stamp: missing && row.path === "code" ? null : row.stamp,
      })),
  });
  const list = files.list!;
  files.list = async (directory) => {
    if (missing && directory === "code") throw { code: "file_missing" };
    return list(directory);
  };
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  await screen.findByRole("treeitem", { name: "run.do" });
  missing = true;
  await intervals(1);
  expect(screen.queryByRole("treeitem", { name: "run.do" })).toBeNull();
  missing = false;
  await intervals(1);
  expect(screen.getByRole("treeitem", { name: "run.do" })).toBeVisible();
});
it("retains a listing through a transient error, then retries the new stamp", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const files = adapter({ stat: async (paths) => stamped(paths) });
  const list = vi.mocked(files.list!);
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  await screen.findByRole("treeitem", { name: "a.txt" });
  list.mockRejectedValueOnce(new Error("Offline")).mockResolvedValueOnce({
    directory: "",
    entries: [entry("b.txt")],
    truncated: false,
  });
  await intervals(1);
  expect(screen.getByRole("treeitem", { name: "a.txt" })).toBeVisible();
  await intervals(2);
  expect(screen.queryByRole("treeitem", { name: "a.txt" })).toBeNull();
  expect(screen.getByRole("treeitem", { name: "b.txt" })).toBeVisible();
  expect(list).toHaveBeenCalledTimes(3);
});
it("checks every expanded folder, including prototype names and folders after the first 64", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const folders = [
    "constructor",
    "__proto__",
    "toString",
    ...Array.from({ length: 63 }, (_, i) => "dir" + i),
  ];
  localStorage.setItem("pipeline.files.tree.test", JSON.stringify(folders));
  const stat = vi.fn(async (paths: string[]) => stamped(paths));
  let changes = false;
  const files = adapter({
    stat,
    list: async (directory) => ({
      directory,
      truncated: false,
      stamp: changes ? "stamp" : "old",
      entries: !directory
        ? folders.map((path) => entry(path, "folder"))
        : changes
          ? [entry(directory + "/patch.txt")]
          : [],
    }),
  });
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  await screen.findByRole("treeitem", { name: "dir62" });
  changes = true;
  await intervals(2);
  expect(stat).toHaveBeenCalledTimes(2);
  for (const [paths] of stat.mock.calls) {
    expect(paths.length).toBeLessThanOrEqual(64);
    expect(paths).toContain("");
  }
  expect(screen.getAllByText("patch.txt")).toHaveLength(folders.length);
});
it("lists folders once however often the parent renders", async () => {
  const files = adapter();
  const onOpen = vi.fn();
  const { rerender } = render(
    <FileBrowser adapter={files} paths={["a.txt"]} onOpen={onOpen} />,
  );
  await screen.findByRole("treeitem", { name: "a.txt" });
  expect(files.list).toHaveBeenCalledTimes(1);
  for (let i = 0; i < 5; i++)
    rerender(<FileBrowser adapter={files} paths={["a.txt"]} onOpen={onOpen} />);
  await act(async () => undefined);
  expect(files.list).toHaveBeenCalledTimes(1);
});
it("rebuilds a tree of fixed paths only when the paths change", async () => {
  const fixed: FileAdapter = { id: "fixed", read: vi.fn() };
  const onOpen = vi.fn();
  const { rerender } = render(
    <FileBrowser adapter={fixed} paths={["a.txt"]} onOpen={onOpen} />,
  );
  await screen.findByRole("treeitem", { name: "a.txt" });
  rerender(
    <FileBrowser adapter={fixed} paths={["a.txt", "b.txt"]} onOpen={onOpen} />,
  );
  expect(await screen.findByRole("treeitem", { name: "b.txt" })).toBeVisible();
});
it("waits for a slow folder check to finish before starting another", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  let finish = () => {};
  const files = adapter();
  const list = files.list!;
  const stat = vi.fn(async (paths: string[]) => stamped(paths));
  files.stat = stat;
  files.list = vi.fn(async (directory) => {
    const listing = await list(directory);
    if (vi.mocked(files.list!).mock.calls.length > 1)
      await new Promise<void>((done) => (finish = done));
    return listing;
  });
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  await screen.findByRole("treeitem", { name: "a.txt" });
  await intervals(3);
  expect(stat).toHaveBeenCalledTimes(1);
  expect(files.list).toHaveBeenCalledTimes(2);
  await act(async () => finish());
  await intervals(1);
  expect(stat).toHaveBeenCalledTimes(2);
});
it("checks no folders while hidden", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const stat = vi.fn(async (paths: string[]) => stamped(paths));
  const files = adapter({ stat });
  render(
    <div hidden>
      <FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />
    </div>,
  );
  await waitFor(() => expect(files.list).toHaveBeenCalled());
  await intervals(3);
  expect(stat).not.toHaveBeenCalled();
});
it("expands folders on demand and opens files", async () => {
  const onOpen = vi.fn();
  const files = adapter();
  render(<FileBrowser adapter={files} paths={[]} onOpen={onOpen} />);
  const folder = await screen.findByRole("treeitem", { name: "code" });
  expect(files.list).toHaveBeenCalledTimes(1);
  await userEvent.click(folder);
  await userEvent.click(
    await screen.findByRole("treeitem", { name: "run.do" }),
  );
  expect(files.list).toHaveBeenCalledWith("code");
  expect(onOpen).toHaveBeenCalledWith({ path: "code/run.do" });
});

it("never opens a link and dims ignored folders", async () => {
  const onOpen = vi.fn();
  render(<FileBrowser adapter={adapter()} paths={[]} onOpen={onOpen} />);
  await userEvent.click(
    await screen.findByRole("treeitem", { name: /escape/ }),
  );
  expect(onOpen).not.toHaveBeenCalled();
  expect(screen.getByRole("treeitem", { name: /target/ })).toHaveAttribute(
    "data-ignored",
    "true",
  );
});

it("navigates by keyboard following the tree pattern", async () => {
  const onOpen = vi.fn();
  render(<FileBrowser adapter={adapter()} paths={[]} onOpen={onOpen} />);
  const first = await screen.findByRole("treeitem", { name: "code" });
  fireEvent.keyDown(first, { key: "ArrowRight" });
  const child = await screen.findByRole("treeitem", { name: "run.do" });
  fireEvent.keyDown(first, { key: "ArrowDown" });
  await waitFor(() => expect(child).toHaveAttribute("aria-selected", "true"));
  fireEvent.keyDown(child, { key: "Enter" });
  expect(onOpen).toHaveBeenCalledWith({ path: "code/run.do" });
});

it("renames through the adapter, reports the move and offers undo", async () => {
  dialogs.promptDialog.mockResolvedValue("b.txt");
  const onMoved = vi.fn();
  const files = adapter();
  render(
    <FileBrowser
      adapter={files}
      paths={[]}
      onOpen={vi.fn()}
      onMoved={onMoved}
    />,
  );
  fireEvent.contextMenu(await screen.findByRole("treeitem", { name: "a.txt" }));
  await userEvent.click(screen.getByRole("menuitem", { name: "Rename…" }));
  await waitFor(() =>
    expect(files.move).toHaveBeenCalledWith("a.txt", "b.txt"),
  );
  await waitFor(() => expect(onMoved).toHaveBeenCalledWith("a.txt", "b.txt"));
  const undo = dialogs.notify.mock.calls[0][2];
  expect(undo.label).toBe("Undo");
  undo.run();
  await waitFor(() =>
    expect(files.move).toHaveBeenCalledWith("b.txt", "a.txt"),
  );
});

it("asks before the Trash and does nothing when declined", async () => {
  dialogs.confirmDialog
    .mockResolvedValueOnce(false)
    .mockResolvedValueOnce(true);
  const files = adapter();
  const onTrashed = vi.fn();
  render(
    <FileBrowser
      adapter={files}
      paths={[]}
      onOpen={vi.fn()}
      onTrashed={onTrashed}
    />,
  );
  const row = await screen.findByRole("treeitem", { name: "a.txt" });
  fireEvent.contextMenu(row);
  await userEvent.click(
    screen.getByRole("menuitem", { name: "Move to Trash…" }),
  );
  await waitFor(() => expect(dialogs.confirmDialog).toHaveBeenCalled());
  expect(files.trash).not.toHaveBeenCalled();
  fireEvent.contextMenu(row);
  await userEvent.click(
    screen.getByRole("menuitem", { name: "Move to Trash…" }),
  );
  await waitFor(() => expect(files.trash).toHaveBeenCalledWith("a.txt"));
  await waitFor(() => expect(onTrashed).toHaveBeenCalledWith("a.txt"));
});

it("keeps a menu opened while the last one is handing focus back", async () => {
  dialogs.confirmDialog.mockResolvedValue(false);
  const frames = new Map<number, FrameRequestCallback>();
  let lastFrame = 0;
  const nextFrame = () =>
    act(async () => {
      const due = [...frames.values()];
      frames.clear();
      due.forEach((frame) => frame(0));
    });
  render(<FileBrowser adapter={adapter()} paths={[]} onOpen={vi.fn()} />);
  const row = await screen.findByRole("treeitem", { name: "a.txt" });
  vi.stubGlobal("requestAnimationFrame", (frame: FrameRequestCallback) => {
    frames.set(++lastFrame, frame);
    return lastFrame;
  });
  vi.stubGlobal("cancelAnimationFrame", (id: number) => frames.delete(id));
  fireEvent.contextMenu(row);
  fireEvent.click(screen.getByRole("menuitem", { name: "Move to Trash…" }));
  await waitFor(() => expect(dialogs.confirmDialog).toHaveBeenCalled());
  await nextFrame();
  fireEvent.contextMenu(row);
  await nextFrame();
  await nextFrame();
  expect(screen.getByRole("menuitem", { name: "Move to Trash…" })).toBeTruthy();
  vi.unstubAllGlobals();
});

it("creates inside the selected folder and shows why a change failed", async () => {
  dialogs.promptDialog.mockResolvedValue("notes.md");
  const files = adapter({
    createFile: vi.fn(async () => {
      throw { message: "Stop the active research turn before changing files" };
    }),
  });
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  await userEvent.click(await screen.findByRole("treeitem", { name: "code" }));
  await userEvent.click(
    screen.getByRole("button", { name: "New or add files" }),
  );
  await userEvent.click(screen.getByRole("menuitem", { name: "New file…" }));
  await waitFor(() =>
    expect(files.createFile).toHaveBeenCalledWith("code/notes.md"),
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Stop the active research turn",
  );
});

it("offers no changes to a read-only adapter and builds its tree from paths", async () => {
  render(
    <FileBrowser
      adapter={{ id: "run", read: vi.fn() }}
      paths={["report.md", "artifacts/a.png"]}
      onOpen={vi.fn()}
    />,
  );
  await screen.findByRole("treeitem", { name: "report.md" });
  expect(screen.queryByRole("button", { name: "New or add files" })).toBeNull();
  fireEvent.contextMenu(screen.getByRole("treeitem", { name: "report.md" }));
  // Only copying is left: nothing that changes, reveals or opens elsewhere.
  expect(
    within(screen.getByRole("menu"))
      .getAllByRole("menuitem")
      .map((item) => item.textContent),
  ).toEqual(["Open", "Copy path", "Copy name"]);
});

it("filters by name and searches inside files on request", async () => {
  const search = vi.fn(async () => ({
    matches: [{ path: "code/run.do", line: 3, text: "regress wage" }],
    searchedFiles: 4,
    skippedFiles: 1,
    onlineOnlyFiles: 0,
    truncated: false,
  }));
  const onOpen = vi.fn();
  render(
    <FileBrowser
      adapter={adapter({ search })}
      paths={["code/run.do", "other.txt"]}
      onOpen={onOpen}
    />,
  );
  await screen.findByRole("treeitem", { name: "a.txt" });
  await userEvent.type(screen.getByLabelText("Find a file"), "wage");
  expect(screen.getByText("No matches.")).toBeVisible();
  await userEvent.click(
    screen.getByRole("button", { name: "Search inside files" }),
  );
  expect(search).toHaveBeenCalledWith("wage");
  await userEvent.click(
    await screen.findByRole("button", { name: /run\.do:3/ }),
  );
  expect(onOpen).toHaveBeenCalledWith({ path: "code/run.do", line: 3 });
});

it("opens the first name match on Enter and returns to the tree", async () => {
  const onOpen = vi.fn();
  render(
    <FileBrowser adapter={adapter()} paths={["code/run.do"]} onOpen={onOpen} />,
  );
  await screen.findByRole("treeitem", { name: "a.txt" });
  await userEvent.type(screen.getByLabelText("Find a file"), "run{Enter}");
  expect(onOpen).toHaveBeenCalledWith({ path: "code/run.do" });
  expect(screen.getByLabelText("Find a file")).toHaveValue("");
  expect(
    await screen.findByRole("treeitem", { name: "run.do" }),
  ).toBeInTheDocument();
});

it("opens a row’s menu from the keyboard and offers file actions", async () => {
  const onAskFile = vi.fn();
  render(
    <FileBrowser
      adapter={adapter()}
      paths={[]}
      onOpen={vi.fn()}
      onAskFile={onAskFile}
    />,
  );
  const file = await screen.findByRole("treeitem", { name: "a.txt" });
  fireEvent.keyDown(file, { key: "ContextMenu" });
  await userEvent.click(screen.getByRole("menuitem", { name: "Ask" }));
  expect(onAskFile).toHaveBeenCalledWith("a.txt");
  fireEvent.contextMenu(screen.getByRole("treeitem", { name: "code" }));
  expect(screen.queryByRole("menuitem", { name: "Ask" })).toBeNull();
  expect(screen.getByRole("menuitem", { name: "Rename…" })).toBeInTheDocument();
});

it("says when a folder lists only part of what it holds", async () => {
  const listing = (directory: string, truncated: boolean) => ({
    directory,
    entries:
      directory === "" ? [entry("big", "folder")] : [entry("big/first.csv")],
    truncated,
  });
  const list = vi.fn(async (directory: string) =>
    listing(directory, directory === "big"),
  );
  render(
    <FileBrowser adapter={adapter({ list })} paths={[]} onOpen={vi.fn()} />,
  );
  expect(screen.queryByText("First 5,000 items")).toBeNull();
  await userEvent.click(await screen.findByText("big"));
  expect(await screen.findByText("First 5,000 items")).toBeInTheDocument();
  expect(screen.queryByText(/Use the filter/)).toBeNull();
});

it("drags a file row out with its name following the pointer", async () => {
  class TestPointerEvent extends MouseEvent {
    pointerId = 1;
    isPrimary = true;
  }
  vi.stubGlobal("PointerEvent", TestPointerEvent);
  const onOpen = vi.fn();
  const onFileDrag = vi.fn();
  render(
    <FileBrowser
      adapter={adapter()}
      paths={[]}
      onOpen={onOpen}
      onFileDrag={onFileDrag}
    />,
  );
  const row = await screen.findByRole("treeitem", { name: /a\.txt/ });
  fireEvent.pointerDown(row, { clientX: 10, clientY: 10 });
  fireEvent.pointerMove(document, { clientX: 400, clientY: 200 });
  expect(document.querySelector(".file-drag-label")).toHaveTextContent("a.txt");
  fireEvent.pointerUp(document, { clientX: 400, clientY: 200 });
  fireEvent.click(row);
  expect(onFileDrag.mock.calls.map(([drag]) => drag)).toEqual([
    { paths: ["a.txt"], phase: "move", x: 400, y: 200 },
    { paths: ["a.txt"], phase: "drop", x: 400, y: 200 },
  ]);
  expect(document.querySelector(".file-drag-label")).toBeNull();
  expect(onOpen).not.toHaveBeenCalled();
  // Folders stay put.
  await act(async () => new Promise((resolve) => setTimeout(resolve)));
  fireEvent.pointerDown(screen.getByRole("treeitem", { name: /code/ }), {
    clientX: 10,
    clientY: 10,
  });
  fireEvent.pointerMove(document, { clientX: 400, clientY: 200 });
  fireEvent.pointerUp(document, { clientX: 400, clientY: 200 });
  expect(onFileDrag).toHaveBeenCalledTimes(2);
  vi.unstubAllGlobals();
});

it("checks only the folders on screen, so one opened later is refreshed", async () => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  const stat = vi.fn(async (paths: string[]) => stamped(paths));
  render(
    <FileBrowser adapter={adapter({ stat })} paths={[]} onOpen={vi.fn()} />,
  );
  const folder = await screen.findByRole("treeitem", { name: "code" });
  fireEvent.click(folder);
  await screen.findByRole("treeitem", { name: "run.do" });
  await intervals(1);
  expect(stat).toHaveBeenLastCalledWith(["", "code"]);
  fireEvent.click(folder);
  await intervals(1);
  expect(stat).toHaveBeenLastCalledWith([""]);
});

it("shows only the newest content search, and Enter does not start a second", async () => {
  const pending: Array<(value: FileSearchResult) => void> = [];
  const search = vi.fn(
    () => new Promise<FileSearchResult>((done) => pending.push(done)),
  );
  render(
    <FileBrowser adapter={adapter({ search })} paths={[]} onOpen={vi.fn()} />,
  );
  await screen.findByRole("treeitem", { name: "a.txt" });
  const box = screen.getByLabelText("Find a file");
  fireEvent.change(box, { target: { value: "beta" } });
  fireEvent.keyDown(box, { key: "Enter" });
  fireEvent.keyDown(box, { key: "Enter" });
  expect(search).toHaveBeenCalledTimes(1);
  fireEvent.change(box, { target: { value: "gamma" } });
  await act(async () =>
    pending[0]({
      matches: [{ path: "notes.md", line: 2, text: "beta value" }],
      searchedFiles: 3,
      skippedFiles: 0,
      onlineOnlyFiles: 0,
      truncated: false,
    }),
  );
  expect(screen.queryByRole("button", { name: /notes\.md:2/ })).toBeNull();
  expect(screen.queryByText(/matches in 3 files/)).toBeNull();
  expect(
    screen.getByRole("button", { name: "Search inside files" }),
  ).toBeEnabled();
});

it("says plainly when online-only files were not searched", async () => {
  const search = vi.fn(async () => ({
    matches: [],
    searchedFiles: 6,
    skippedFiles: 4,
    onlineOnlyFiles: 3,
    truncated: false,
  }));
  render(
    <FileBrowser adapter={adapter({ search })} paths={[]} onOpen={vi.fn()} />,
  );
  await screen.findByRole("treeitem", { name: "a.txt" });
  fireEvent.change(screen.getByLabelText("Find a file"), {
    target: { value: "wage" },
  });
  fireEvent.click(screen.getByRole("button", { name: "Search inside files" }));
  expect(
    await screen.findByText(
      "3 online-only files were not searched. Make them available offline to include them.",
    ),
  ).toBeVisible();
  expect(
    screen.getByText("No matches in 6 files · 1 file skipped"),
  ).toBeVisible();
});

it("names unsaved drafts inside a folder before it goes to the Trash", async () => {
  dialogs.confirmDialog.mockResolvedValue(false);
  writeFileDraft("test", {
    file: { path: "code/run.do", hash: "h", text: "reg y x" },
    draft: "reg y x z",
  });
  render(<FileBrowser adapter={adapter()} paths={[]} onOpen={vi.fn()} />);
  fireEvent.contextMenu(await screen.findByRole("treeitem", { name: "code" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Move to Trash…" }));
  await waitFor(() => expect(dialogs.confirmDialog).toHaveBeenCalled());
  expect(dialogs.confirmDialog.mock.calls[0][0]).toBe(
    "Move code to the Trash? Everything inside it goes too. code/run.do has unsaved changes. Its draft stays open, but the file goes to the Trash.",
  );
});

const menuItems = () =>
  within(screen.getByRole("menu"))
    .getAllByRole("menuitem")
    // The item's name, without its key hint.
    .map((item) =>
      [...item.querySelectorAll("span")]
        .filter((part) => !part.querySelector("span"))
        .map((part) => part.textContent)
        .join(""),
    );

it("gives a file the same menu in the tree and in search results", async () => {
  const writeText = vi.fn(async () => undefined);
  Object.assign(navigator, { clipboard: { writeText } });
  const reveal = vi.fn(async () => undefined);
  const external = vi.fn(async () => undefined);
  const search = vi.fn(async () => ({
    matches: [{ path: "a.txt", line: 2, text: "wage" }],
    searchedFiles: 1,
    skippedFiles: 0,
    onlineOnlyFiles: 0,
    truncated: false,
  }));
  const files = adapter({
    reveal,
    external,
    search,
    absolutePath: (path) => `/home/me/project/${path}`,
  });
  render(<FileBrowser adapter={files} paths={["a.txt"]} onOpen={vi.fn()} />);
  fireEvent.contextMenu(await screen.findByRole("treeitem", { name: "a.txt" }));
  const tree = menuItems();
  expect(tree).toEqual([
    "Open",
    "Open externally",
    "Show in folder",
    "Copy path",
    "Copy full path",
    "Copy name",
    "Rename…",
    "Move…",
    "Move to Trash…",
  ]);
  await userEvent.click(
    screen.getByRole("menuitem", { name: "Copy full path" }),
  );
  expect(writeText).toHaveBeenCalledWith("/home/me/project/a.txt");
  expect(dialogs.notify).toHaveBeenCalledWith("Copied full path.", "success");

  await userEvent.type(screen.getByLabelText("Find a file"), "a.t");
  fireEvent.contextMenu(screen.getByRole("button", { name: "a.txt" }));
  expect(menuItems()).toEqual(tree);
  await userEvent.click(
    screen.getByRole("menuitem", { name: "Show in folder" }),
  );
  expect(reveal).toHaveBeenCalledWith("a.txt");

  await userEvent.click(
    screen.getByRole("button", { name: "Search inside files" }),
  );
  fireEvent.contextMenu(
    await screen.findByRole("button", { name: /a\.txt:2/ }),
  );
  expect(menuItems()).toEqual(tree);
});

it("offers folder actions on folders and the top folder on empty space", async () => {
  dialogs.promptDialog.mockResolvedValue("notes.md");
  const files = adapter({ importFiles: vi.fn(async () => undefined) });
  render(<FileBrowser adapter={files} paths={[]} onOpen={vi.fn()} />);
  fireEvent.contextMenu(await screen.findByRole("treeitem", { name: "code" }));
  expect(menuItems()).toEqual([
    "New file…",
    "New folder…",
    "Add files…",
    "Copy path",
    "Copy name",
    "Rename…",
    "Move…",
    "Move to Trash…",
  ]);
  await userEvent.click(screen.getByRole("menuitem", { name: "New file…" }));
  await waitFor(() =>
    expect(files.createFile).toHaveBeenCalledWith("code/notes.md"),
  );

  fireEvent.contextMenu(screen.getByRole("treeitem", { name: "escape" }));
  expect(menuItems()).toEqual(["Copy path", "Copy name"]);
  fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });

  fireEvent.contextMenu(screen.getByRole("region", { name: "Project folder" }));
  expect(menuItems()).toEqual([
    "New file…",
    "New folder…",
    "Add files…",
    "Refresh",
    "Collapse all",
  ]);
  await userEvent.click(screen.getByRole("menuitem", { name: "New file…" }));
  await waitFor(() =>
    expect(files.createFile).toHaveBeenCalledWith("notes.md"),
  );
});

it("leaves the search box its own cut, copy and paste menu", async () => {
  render(<FileBrowser adapter={adapter()} paths={[]} onOpen={vi.fn()} />);
  await screen.findByRole("treeitem", { name: "a.txt" });
  const search = screen.getByLabelText("Find a file");
  expect(fireEvent.contextMenu(search)).toBe(true);
  expect(screen.queryByRole("menu")).toBeNull();
});

it("locks a working folder from its row menu and shows the lock on its children", async () => {
  const read = vi.spyOn(projectClient, "agentLocks").mockResolvedValue([]);
  const write = vi
    .spyOn(projectClient, "setAgentLock")
    .mockResolvedValue(["code"]);
  try {
    render(
      <FileBrowser
        adapter={adapter({ reviewScope: { workspaceId: "trade" } })}
        paths={[]}
        onOpen={vi.fn()}
      />,
    );
    const row = await screen.findByRole("treeitem", { name: "code" });
    fireEvent.contextMenu(row);
    await userEvent.click(
      await screen.findByRole("menuitem", { name: "Lock for assistants" }),
    );
    expect(write).toHaveBeenCalledWith("trade", "code", true);
    fireEvent.click(row);
    const file = await screen.findByText("run.do");
    fireEvent.contextMenu(file);
    expect(
      screen.getByRole("menuitem", { name: "Locked by folder code" }),
    ).toBeDisabled();
    expect(within(row).getByRole("img", { name: "Locked" })).toBeVisible();
    expect(
      screen.getByRole("img", {
        name: "Locked by folder code",
      }),
    ).toBeVisible();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    fireEvent.contextMenu(row);
    write.mockResolvedValueOnce([]);
    await userEvent.click(
      screen.getByRole("menuitem", { name: "Unlock for assistants" }),
    );
    expect(write).toHaveBeenLastCalledWith("trade", "code", false);
    await waitFor(() =>
      expect(
        screen.queryByRole("img", { name: "Locked by folder code" }),
      ).toBeNull(),
    );
  } finally {
    read.mockRestore();
    write.mockRestore();
  }
});

it("offers to unlock a folder locked inside a locked folder", async () => {
  const read = vi
    .spyOn(projectClient, "agentLocks")
    .mockResolvedValue(["code", "code/raw"]);
  try {
    render(
      <FileBrowser
        adapter={adapter({
          reviewScope: { workspaceId: "trade" },
          list: vi.fn(async (directory: string) => ({
            directory,
            entries:
              directory === ""
                ? [entry("code", "folder")]
                : [entry("code/raw", "folder")],
            truncated: false,
          })),
        })}
        paths={[]}
        onOpen={vi.fn()}
      />,
    );
    fireEvent.click(await screen.findByText("code"));
    fireEvent.contextMenu(await screen.findByText("raw"));
    expect(
      await screen.findByRole("menuitem", { name: /Unlock this folder/ }),
    ).toBeVisible();
  } finally {
    read.mockRestore();
  }
});

it("keeps file and folder locks distinct in filename and content search", async () => {
  const read = vi
    .spyOn(projectClient, "agentLocks")
    .mockResolvedValue(["code", "code/run.do"]);
  const write = vi
    .spyOn(projectClient, "setAgentLock")
    .mockResolvedValue(["code"]);
  const search = vi.fn(async () => ({
    matches: [{ path: "code/run.do", line: 1, text: "run regression" }],
    searchedFiles: 1,
    skippedFiles: 0,
    onlineOnlyFiles: 0,
    truncated: false,
  }));
  try {
    render(
      <FileBrowser
        adapter={adapter({ reviewScope: { workspaceId: "trade" }, search })}
        paths={["code/run.do"]}
        onOpen={vi.fn()}
      />,
    );
    await userEvent.type(screen.getByLabelText("Find a file"), "run");
    const file = await screen.findByRole("button", { name: "code/run.do" });
    expect(file).toHaveAccessibleDescription("Locked by folder code");
    fireEvent.contextMenu(file);
    await userEvent.click(
      screen.getByRole("menuitem", { name: /Unlock this file/ }),
    );
    expect(write).toHaveBeenCalledWith("trade", "code/run.do", false);
    await userEvent.click(
      screen.getByRole("button", { name: "Search inside files" }),
    );
    const result = await screen.findByRole("button", {
      name: /code\/run\.do:1/,
    });
    expect(
      within(result).getByRole("img", { name: "Locked by folder code" }),
    ).toBeVisible();
    fireEvent.contextMenu(result);
    expect(
      screen.getByRole("menuitem", { name: "Locked by folder code" }),
    ).toBeDisabled();
    expect(write).toHaveBeenCalledTimes(1);
  } finally {
    read.mockRestore();
    write.mockRestore();
  }
});

it("toggles working files and folders, preserves the right-click selection and removes only direct rules", async () => {
  const read = vi
    .spyOn(projectClient, "agentLocks")
    .mockResolvedValue(["code", "a.txt"]);
  const write = vi
    .spyOn(projectClient, "setSelectedLocks")
    .mockResolvedValueOnce(["code", "a.txt", "target"])
    .mockResolvedValueOnce(["code"]);
  const open = vi.fn();
  try {
    render(
      <FileBrowser
        adapter={adapter({
          reviewScope: { workspaceId: "ws" },
          absolutePath: (path) => "/project/" + path,
        })}
        paths={[]}
        onOpen={open}
      />,
    );
    const folder = await screen.findByRole("treeitem", { name: /^code/ });
    fireEvent.click(folder);
    const child = await screen.findByRole("treeitem", { name: /run.do/ });
    // Start on the inherited child without opening its editor.
    fireEvent.click(folder, { ctrlKey: true });
    fireEvent.click(child, { ctrlKey: true });
    const target = screen.getByRole("treeitem", { name: "target" });
    const file = screen.getByRole("treeitem", { name: /a.txt/ });
    fireEvent.click(target, { ctrlKey: true });
    fireEvent.click(file, { metaKey: true });
    expect(screen.getAllByRole("treeitem", { selected: true })).toHaveLength(3);
    expect(open).not.toHaveBeenCalled();
    fireEvent.contextMenu(target);
    expect(
      screen.queryByRole("menuitem", { name: "Move to Trash…" }),
    ).toBeNull();
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock selected for assistants" }),
    );
    await waitFor(() =>
      expect(write).toHaveBeenCalledWith("ws", "/project/", ["target"], true),
    );
    fireEvent.contextMenu(child);
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Unlock selected for assistants" }),
    );
    await waitFor(() =>
      expect(write).toHaveBeenLastCalledWith(
        "ws",
        "/project/",
        ["target", "a.txt"],
        false,
      ),
    );
    expect(
      within(child).getByRole("img", { name: "Locked by folder code" }),
    ).toBeVisible();
    fireEvent.contextMenu(folder);
    expect(screen.getAllByRole("treeitem", { selected: true })).toEqual([
      folder,
    ]);
    expect(
      screen.getByRole("menuitem", { name: "Unlock for assistants" }),
    ).toBeVisible();
  } finally {
    read.mockRestore();
    write.mockRestore();
  }
});

it("selects visible ranges with Shift, omits links and preserves the range after a failed batch", async () => {
  const read = vi.spyOn(projectClient, "agentLocks").mockResolvedValue([]);
  const write = vi
    .spyOn(projectClient, "setSelectedLocks")
    .mockRejectedValueOnce(new Error("Folder changed"))
    .mockResolvedValue(["code", "target", "a.txt"]);
  try {
    render(
      <FileBrowser
        adapter={adapter({
          reviewScope: { workspaceId: "ws" },
          absolutePath: () => "/project",
        })}
        paths={[]}
        onOpen={vi.fn()}
      />,
    );
    const start = await screen.findByRole("treeitem", { name: "code" });
    const end = screen.getByRole("treeitem", { name: "a.txt" });
    fireEvent.click(start, { ctrlKey: true });
    fireEvent.click(end, { shiftKey: true });
    expect(screen.getAllByRole("treeitem", { selected: true })).toHaveLength(3);
    expect(screen.getByRole("treeitem", { name: "escape" })).toHaveAttribute(
      "aria-selected",
      "false",
    );
    fireEvent.keyDown(end, { key: "F10", shiftKey: true });
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock selected for assistants" }),
    );
    await screen.findByText(/Folder changed/);
    expect(write).toHaveBeenCalledWith(
      "ws",
      "/project",
      ["code", "target", "a.txt"],
      true,
    );
    fireEvent.contextMenu(start);
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock selected for assistants" }),
    );
    await waitFor(() => expect(write).toHaveBeenCalledTimes(2));
  } finally {
    read.mockRestore();
    write.mockRestore();
  }
});

it("limits select-all in search to visible files and keeps inherited locks on repeated matches", async () => {
  const read = vi
    .spyOn(projectClient, "agentLocks")
    .mockResolvedValue(["code"]);
  const write = vi
    .spyOn(projectClient, "setSelectedLocks")
    .mockResolvedValue(["code", "run.txt"]);
  const search = vi.fn(async () => ({
    matches: [
      { path: "code/run.do", line: 1, text: "run A" },
      { path: "code/run.do", line: 2, text: "run B" },
    ],
    searchedFiles: 2,
    skippedFiles: 0,
    onlineOnlyFiles: 0,
    truncated: false,
  }));
  const onOpen = vi.fn();
  try {
    render(
      <FileBrowser
        adapter={adapter({
          reviewScope: { workspaceId: "ws" },
          absolutePath: () => "/project",
          search,
        })}
        paths={["code/run.do", "run.txt", "paper.tex"]}
        onOpen={onOpen}
      />,
    );
    await userEvent.type(screen.getByLabelText("Find a file"), "run");
    await userEvent.click(
      screen.getByRole("button", { name: "Search inside files" }),
    );
    const result = await screen.findByRole("button", { name: /run B/ });
    fireEvent.keyDown(result, { key: "a", ctrlKey: true });
    expect(screen.getByText("2 selected")).toBeVisible();
    fireEvent.contextMenu(result);
    expect(
      screen.getByRole("menuitem", { name: "Unlock selected for assistants" }),
    ).toBeDisabled();
    fireEvent.click(
      screen.getByRole("menuitem", { name: "Lock selected for assistants" }),
    );
    expect(write).toHaveBeenCalledWith("ws", "/project", ["run.txt"], true);
    expect(onOpen).not.toHaveBeenCalled();
  } finally {
    read.mockRestore();
    write.mockRestore();
  }
});
