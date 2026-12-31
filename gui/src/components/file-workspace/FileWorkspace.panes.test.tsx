// Opening a first file, moving between split panes, and trashing a folder.
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import FileWorkspace from "./FileWorkspace";
import type {
  FileAdapter,
  FileListEntry,
  FilePreview,
} from "../../lib/fileWorkspaceClient";

vi.mock("./SourceEditor", () => ({
  default: ({ value, label }: { value: string; label: string }) => (
    <textarea aria-label={label} value={value} readOnly />
  ),
}));
vi.mock("../ReportViewer", async () => {
  const { MarkdownImage } = await import("./FileNavigation");
  return {
    default: ({ markdown }: { markdown: string }) => (
      <div>
        <h2 id="setup">Setup</h2>
        <MarkdownImage src="figure.png" alt="Figure" />
        <p>{markdown}</p>
      </div>
    ),
  };
});
const dialogs = vi.hoisted(() => ({
  confirmDialog: vi.fn(),
  promptDialog: vi.fn(),
  notify: vi.fn(),
}));
vi.mock("../DialogService", () => dialogs);
vi.mock("../../lib/fileDrop", () => ({
  onFileDrop: async () => () => undefined,
}));

const file = (path: string, text = `Text of ${path}`): FilePreview => ({
  path,
  hash: `hash:${path}`,
  text: path.endsWith(".png") ? null : text,
  bytes: 10,
  base64: path.endsWith(".png") ? "QUJT" : null,
  mime: path.endsWith(".png") ? "image/png" : "text/plain",
  editable: !path.endsWith(".png"),
  truncated: false,
  externalPath: null,
});
const entry = (path: string, kind: FileListEntry["kind"] = "file") => ({
  name: path.split("/").pop()!,
  path,
  kind,
  size: 1,
  modifiedMs: 0,
  ignored: false,
  executable: false,
});
const split = (id: string, first: string, second: string) =>
  localStorage.setItem(
    `pipeline.files.layout.${id}`,
    JSON.stringify({
      groups: [
        { tabs: [first], active: { path: first } },
        { tabs: [second], active: { path: second } },
      ],
      focus: 0,
      direction: "horizontal",
    }),
  );
const pane = (index: number) =>
  document.querySelector<HTMLElement>(
    `.file-group-body[data-group="${index}"]`,
  )!;
const scrolled = vi.fn();
beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  Element.prototype.scrollIntoView = scrolled;
});
afterEach(() => {
  delete (Element.prototype as { scrollIntoView?: unknown }).scrollIntoView;
});

it("drops the tab of a first file that is missing, and offers no previous file for a first one", async () => {
  const read = vi.fn(async (path: string) => {
    if (path === "gone.md")
      throw { message: "Missing file: gone.md", code: "file_missing" };
    return file(path);
  });
  const { unmount } = render(
    <FileWorkspace
      adapter={{ id: "first", read }}
      paths={[]}
      initial={{ path: "gone.md" }}
    />,
  );
  expect(await screen.findByRole("alert")).toHaveTextContent(
    "Missing file: gone.md",
  );
  await waitFor(() => expect(screen.queryAllByRole("tab")).toEqual([]));
  expect(screen.queryByText(/Opening/)).toBeNull();
  expect(screen.getByText("No file open.")).toBeVisible();
  unmount();
  localStorage.clear();
  render(
    <FileWorkspace
      adapter={{ id: "first", read }}
      paths={[]}
      initial={{ path: "a.py" }}
    />,
  );
  await screen.findByLabelText("Source editor: a.py");
  fireEvent.contextMenu(screen.getByRole("tab", { name: "a.py" }));
  expect(screen.getByRole("menuitem", { name: "Close all" })).toBeVisible();
  expect(screen.queryByRole("menuitem", { name: /^Previous file/ })).toBeNull();
});

it("scrolls to a linked heading once, not again when focus returns to its pane", async () => {
  split("headings", "README.md", "run.do");
  const read = vi.fn(async (path: string) => file(path));
  render(
    <FileWorkspace
      adapter={{ id: "headings", read }}
      paths={[]}
      initial={{ path: "README.md", fragment: "setup" }}
    />,
  );
  await screen.findByLabelText("Source editor: run.do");
  const heading = await waitFor(() => {
    const found = pane(0).querySelector<HTMLElement>("#setup");
    expect(found).not.toBeNull();
    return found!;
  });
  const onHeading = () =>
    scrolled.mock.contexts.filter((element) => element === heading).length;
  await waitFor(() => expect(onHeading()).toBe(1));
  fireEvent.pointerDown(pane(1));
  fireEvent.pointerDown(pane(0));
  fireEvent.pointerDown(pane(1));
  fireEvent.pointerDown(pane(0));
  await act(
    () => new Promise((done) => requestAnimationFrame(() => done(undefined))),
  );
  expect(onHeading()).toBe(1);
  expect(screen.queryByRole("alert")).toBeNull();
});

it("keeps Markdown images loaded while focus moves between panes", async () => {
  split("images", "report.md", "run.do");
  const read = vi.fn(async (path: string) => file(path));
  render(
    <FileWorkspace
      adapter={{ id: "images", read }}
      paths={[]}
      initial={{ path: "report.md", fragment: "setup" }}
    />,
  );
  expect(await screen.findByRole("img", { name: "Figure" })).toHaveAttribute(
    "src",
    "data:image/png;base64,QUJT",
  );
  const images = () => read.mock.calls.filter(([p]) => p === "figure.png");
  expect(images()).toHaveLength(1);
  fireEvent.pointerDown(pane(1));
  fireEvent.pointerDown(pane(0));
  await act(async () => undefined);
  expect(screen.getByRole("img", { name: "Figure" })).toBeVisible();
  expect(images()).toHaveLength(1);
});

it("keeps an unread tab whose draft is retained when its folder goes to the Trash", async () => {
  dialogs.confirmDialog.mockResolvedValue(true);
  localStorage.setItem(
    "pipeline.files.layout.drafts",
    JSON.stringify({
      tabs: ["notes/a.tex", "notes/b.tex", "main.tex"],
      active: { path: "main.tex" },
    }),
  );
  localStorage.setItem(
    "pipeline.files.draft.drafts.notes/a.tex",
    JSON.stringify({
      file: { path: "notes/a.tex", hash: "h", text: "Saved" },
      draft: "Unsaved words",
    }),
  );
  let trashed = false;
  const adapter: FileAdapter = {
    id: "drafts",
    read: vi.fn(async (path: string) => {
      if (trashed && path.startsWith("notes/"))
        throw { message: `Missing file: ${path}`, code: "file_missing" };
      return file(path);
    }),
    list: vi.fn(async (directory) => ({
      directory,
      truncated: false,
      entries: directory ? [] : [entry("notes", "folder"), entry("main.tex")],
    })),
    trash: vi.fn(async () => {
      trashed = true;
    }),
  };
  render(<FileWorkspace adapter={adapter} paths={[]} />);
  await screen.findByLabelText("Source editor: main.tex");
  fireEvent.contextMenu(await screen.findByRole("treeitem", { name: "notes" }));
  fireEvent.click(screen.getByRole("menuitem", { name: "Move to Trash…" }));
  await waitFor(() => expect(adapter.trash).toHaveBeenCalledWith("notes"));
  expect(dialogs.confirmDialog.mock.calls[0][0]).toContain(
    "notes/a.tex has unsaved changes.",
  );
  await waitFor(() =>
    expect(screen.queryByRole("tab", { name: "b.tex" })).toBeNull(),
  );
  fireEvent.click(screen.getByRole("tab", { name: "a.tex" }));
  expect(
    await screen.findByLabelText("Source editor: notes/a.tex"),
  ).toHaveValue("Unsaved words");
  expect(
    screen.getByText(
      "This file was moved or deleted. Your draft is still open.",
    ),
  ).toBeVisible();
});
